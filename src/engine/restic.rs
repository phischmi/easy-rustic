//! `BackupEngine` on top of the restic command line.
//!
//! Credentials reach restic only through its environment, never as
//! arguments. Every call uses `--json` and a fixed cache directory.

use std::{process::Stdio, time::Duration};

use anyhow::{Context, Result};
use async_trait::async_trait;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
};

use super::{
    BackupEngine, BackupSource, EngineError, ErrorKind, ProgressTx, RepoState,
    json::{BackupLine, BackupSummary, RepoStats, Snapshot},
};
use crate::config::ResticConfig;

/// Read-only calls should never take this long.
const QUICK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// restic retries an unreachable backend for many minutes; the repository
/// check gives up sooner so the UI can say what is wrong.
const STATUS_TIMEOUT: Duration = Duration::from_secs(2 * 60);

pub struct ResticCli {
    cfg: ResticConfig,
}

impl ResticCli {
    pub fn new(cfg: ResticConfig) -> Self {
        Self { cfg }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(&self.cfg.binary);
        c.args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &self.cfg.cache_dir)
            .env("RESTIC_CACHE_DIR", &self.cfg.cache_dir)
            // Without a terminal restic reports progress only once a minute.
            .env("RESTIC_PROGRESS_FPS", "1")
            .envs(self.cfg.env.iter().map(|(k, v)| (k, &v.0)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(tz) = std::env::var_os("TZ") {
            c.env("TZ", tz);
        }
        c
    }

    /// Run to completion and return stdout; a non-zero exit is an `EngineError`.
    async fn output(&self, args: &[&str], limit: Duration) -> Result<Vec<u8>> {
        let fut = self.command(args).output();
        let out = match tokio::time::timeout(limit, fut).await {
            Err(_) => return Err(EngineError::timed_out(args[0], limit).into()),
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(EngineError::not_installed(&e).into());
            }
            Ok(r) => r.with_context(|| format!("starting restic {}", args[0]))?,
        };
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(EngineError::from_exit(out.status.code(), &stderr).into());
        }
        Ok(out.stdout)
    }
}

#[async_trait]
impl BackupEngine for ResticCli {
    async fn status(&self) -> RepoState {
        match self
            .output(&["cat", "config", "--json"], STATUS_TIMEOUT)
            .await
        {
            Ok(_) => RepoState::Ready,
            Err(e) => match e.downcast::<EngineError>() {
                Ok(e) if e.kind == ErrorKind::RepoMissing => RepoState::Missing,
                Ok(e) => RepoState::Error(e),
                Err(e) => RepoState::Error(EngineError {
                    kind: ErrorKind::Other,
                    exit_code: None,
                    message: format!("{e:#}"),
                    stderr: String::new(),
                }),
            },
        }
    }

    async fn init(&self) -> Result<()> {
        self.output(&["init", "--json"], QUICK_TIMEOUT).await?;
        Ok(())
    }

    async fn backup(&self, src: &BackupSource, progress: &ProgressTx) -> Result<BackupSummary> {
        let path = src.path.to_string_lossy();
        let mut args = vec!["backup", "--json", "--host", &self.cfg.host];
        for e in &src.excludes {
            args.extend(["--exclude", e]);
        }
        args.push(&path);

        let mut child = match self.command(&args).spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(EngineError::not_installed(&e).into());
            }
            r => r.context("starting restic backup")?,
        };
        let stdout = child.stdout.take().context("restic stdout")?;
        let mut stderr = child.stderr.take().context("restic stderr")?;
        let stderr_task = tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf).await;
            String::from_utf8_lossy(&buf).into_owned()
        });

        let mut summary = None;
        let mut lines = BufReader::new(stdout).lines();
        while let Some(line) = lines.next_line().await? {
            match serde_json::from_str::<BackupLine>(&line) {
                Ok(BackupLine::Status(p)) => {
                    progress.send_replace(Some(p));
                }
                Ok(BackupLine::Summary(s)) => summary = Some(s),
                Ok(BackupLine::Other) => {}
                Err(e) => tracing::debug!(error = %e, "unparsed restic output"),
            }
        }
        let status = child.wait().await?;
        let stderr = stderr_task.await.unwrap_or_default();
        if !status.success() {
            return Err(EngineError::from_exit(status.code(), &stderr).into());
        }
        summary.ok_or_else(|| {
            EngineError::from_exit(None, &format!("restic gave no summary\n{stderr}")).into()
        })
    }

    async fn snapshots(&self) -> Result<Vec<Snapshot>> {
        let out = self.output(&["snapshots", "--json"], QUICK_TIMEOUT).await?;
        serde_json::from_slice(&out).context("parsing restic snapshots")
    }

    async fn stats(&self) -> Result<RepoStats> {
        let out = self
            .output(&["stats", "--json", "--mode", "raw-data"], QUICK_TIMEOUT)
            .await?;
        serde_json::from_slice(&out).context("parsing restic stats")
    }
}
