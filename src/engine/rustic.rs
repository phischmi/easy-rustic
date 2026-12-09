//! `BackupEngine` on top of rustic_core, in-process. rustic_core is
//! synchronous, so every call runs on a blocking thread.
//!
//! rustic offers no way to cancel a running command: after a timeout the
//! call is reported as failed and its thread ends on its own (network calls
//! are bounded by the backend timeouts below). Interrupted backups leave
//! only unreferenced data, which a later prune removes.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Result;
use async_trait::async_trait;
use rustic_backend::BackendOptions;
use rustic_core::{
    BackupOptions, ConfigOptions, Credentials, KeyOptions, NoProgressBars, PathList,
    Progress as RusticProgressHandle, ProgressBars, ProgressType, Repository, RepositoryOptions,
    RusticError, RusticProgress, SnapshotOptions,
};

use super::{
    BackupEngine, BackupSource, BackupSummary, EngineError, ErrorKind, Progress, ProgressTx,
    RepoState, RepoStats, Snapshot,
};
use crate::config::RusticConfig;

/// The repository check gives up sooner than rustic's retries so the UI can
/// say what is wrong.
const STATUS_TIMEOUT: Duration = Duration::from_secs(2 * 60);
const QUICK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// At most this many unreadable files are listed in the details.
const MAX_REPORTED_ERRORS: usize = 50;

pub struct RusticEngine {
    cfg: RusticConfig,
}

type Res<T> = std::result::Result<T, EngineError>;

fn rustic_err(e: Box<RusticError>) -> EngineError {
    EngineError::from_rustic(&e)
}

impl RusticEngine {
    pub fn new(cfg: RusticConfig) -> Self {
        Self { cfg }
    }

    async fn blocking<T: Send + 'static>(
        &self,
        what: &str,
        limit: Option<Duration>,
        f: impl FnOnce(RusticConfig) -> Res<T> + Send + 'static,
    ) -> Res<T> {
        let cfg = self.cfg.clone();
        let task = tokio::task::spawn_blocking(move || f(cfg));
        let joined = match limit {
            Some(limit) => tokio::time::timeout(limit, task)
                .await
                .map_err(|_| EngineError::timed_out(what, limit))?,
            None => task.await,
        };
        joined.map_err(|e| EngineError::new(ErrorKind::Other, format!("{what}: {e}")))?
    }
}

fn credentials(cfg: &RusticConfig) -> Credentials {
    Credentials::Password(cfg.password.0.clone())
}

fn repository<P: ProgressBars>(cfg: &RusticConfig, pb: P) -> Res<Repository<()>> {
    let backends = backend_options(cfg)?
        .to_backends()
        .map_err(|e| EngineError {
            kind: ErrorKind::BadConfig,
            ..rustic_err(e)
        })?;
    let opts = RepositoryOptions::default().cache_dir(cfg.cache_dir.clone());
    Repository::new_with_progress(&opts, &backends, pb).map_err(rustic_err)
}

/// Accepts restic's `s3:https://host/bucket/path` and passes everything
/// else (local path, `rest:`, `opendal:`) to rustic unchanged.
fn backend_options(cfg: &RusticConfig) -> Res<BackendOptions> {
    let repo = cfg.repository.0.as_str();
    let mut options = BTreeMap::new();
    let mut set = |k: &str, v: &str| {
        options.insert(k.to_string(), v.to_string());
    };
    let repository = if let Some(rest) = repo.strip_prefix("s3:") {
        let url = if rest.contains("://") {
            rest.to_string()
        } else {
            format!("https://{rest}")
        };
        let (scheme, after) = url.split_once("://").unwrap_or(("https", &url));
        let (host, path) = after.split_once('/').unwrap_or((after, ""));
        let (bucket, root) = path.split_once('/').unwrap_or((path, ""));
        if host.is_empty() || bucket.is_empty() {
            return Err(EngineError::new(
                ErrorKind::BadConfig,
                "RUSTIC_REPOSITORY: host or bucket missing",
            ));
        }
        set("endpoint", &format!("{scheme}://{host}"));
        set("bucket", bucket);
        set("root", &format!("/{}", root.trim_matches('/')));
        set("region", cfg.s3.region.as_deref().unwrap_or("us-east-1"));
        set("disable_config_load", "true");
        let s3 = &cfg.s3;
        for (k, v) in [
            ("access_key_id", &s3.access_key_id),
            ("secret_access_key", &s3.secret_access_key),
            ("session_token", &s3.session_token),
        ] {
            if let Some(v) = v {
                set(k, &v.0);
            }
        }
        "opendal:s3".to_string()
    } else {
        repo.to_string()
    };
    if repository.contains(':') && !repository.starts_with('/') {
        // A stalled connection fails instead of hanging the job.
        set("http-connect-timeout", "30s");
        set("http-read-timeout", "2m");
    }
    Ok(BackendOptions::default()
        .repository(repository)
        .options(options))
}

#[async_trait]
impl BackupEngine for RusticEngine {
    async fn status(&self) -> RepoState {
        let r = self
            .blocking("status", Some(STATUS_TIMEOUT), |cfg| {
                let repo = repository(&cfg, NoProgressBars)?;
                if repo.config_id().map_err(rustic_err)?.is_none() {
                    return Ok(false);
                }
                repo.open(&credentials(&cfg)).map_err(rustic_err)?;
                Ok(true)
            })
            .await;
        match r {
            Ok(true) => RepoState::Ready,
            Ok(false) => RepoState::Missing,
            Err(e) => RepoState::Error(e),
        }
    }

    async fn init(&self) -> Result<()> {
        self.blocking("init", Some(QUICK_TIMEOUT), |cfg| {
            repository(&cfg, NoProgressBars)?
                .init(
                    &credentials(&cfg),
                    &KeyOptions::default(),
                    &ConfigOptions::default(),
                )
                .map_err(rustic_err)?;
            Ok(())
        })
        .await?;
        Ok(())
    }

    async fn backup(&self, src: &BackupSource, progress: &ProgressTx) -> Result<BackupSummary> {
        if !src.path.exists() {
            return Err(EngineError::new(
                ErrorKind::SourceMissing,
                format!("{} does not exist", src.path.display()),
            )
            .into());
        }
        let src = src.clone();
        let bars = LiveBars {
            tx: progress.clone(),
            errors: Arc::default(),
        };
        let summary = self
            .blocking("backup", None, move |cfg| {
                let errors = bars.errors.clone();
                let repo = repository(&cfg, bars)?
                    .open(&credentials(&cfg))
                    .map_err(rustic_err)?
                    .to_indexed_ids()
                    .map_err(rustic_err)?;
                let mut opts = BackupOptions::default();
                opts.as_path = src.as_path.clone();
                opts.excludes.globs = src
                    .excludes
                    .iter()
                    .map(|e| {
                        if e.starts_with('!') {
                            e.clone()
                        } else {
                            format!("!{e}")
                        }
                    })
                    .collect();
                let source = PathList::from_iter([src.path.clone()])
                    .sanitize()
                    .map_err(|e| EngineError::new(ErrorKind::SourceMissing, e.to_string()))?;
                let snap = SnapshotOptions::default()
                    .host(cfg.host.clone())
                    .to_snapshot()
                    .map_err(rustic_err)?;
                let snap = repo.backup(&opts, &source, snap).map_err(rustic_err)?;
                let s = snap.summary.unwrap_or_default();
                let errors = errors.lock().unwrap();
                if !errors.is_empty() || s.error_count > 0 {
                    return Err(EngineError {
                        kind: ErrorKind::Incomplete,
                        message: format!(
                            "{} files or folders could not be read",
                            s.error_count.max(errors.len() as u64)
                        ),
                        details: errors.join("\n"),
                    });
                }
                Ok(BackupSummary {
                    snapshot_id: snap.id.to_hex().as_str().to_string(),
                    files_new: s.files_new,
                    files_changed: s.files_changed,
                    total_files_processed: s.total_files_processed,
                    total_bytes_processed: s.total_bytes_processed,
                    data_added: s.data_added,
                    error_count: s.error_count,
                })
            })
            .await?;
        Ok(summary)
    }

    async fn snapshots(&self) -> Result<Vec<Snapshot>> {
        let snaps = self
            .blocking("snapshots", Some(QUICK_TIMEOUT), |cfg| {
                let repo = repository(&cfg, NoProgressBars)?
                    .open(&credentials(&cfg))
                    .map_err(rustic_err)?;
                let snaps = repo.get_all_snapshots().map_err(rustic_err)?;
                Ok(snaps
                    .into_iter()
                    .map(|s| Snapshot {
                        id: s.id.to_hex().as_str().to_string(),
                        time: s.time.timestamp().as_second(),
                        hostname: s.hostname,
                        paths: s.paths.iter().cloned().collect(),
                        total_bytes_processed: s.summary.map(|s| s.total_bytes_processed),
                    })
                    .collect())
            })
            .await?;
        Ok(snaps)
    }

    async fn stats(&self) -> Result<RepoStats> {
        let stats = self
            .blocking("stats", Some(QUICK_TIMEOUT), |cfg| {
                let infos = repository(&cfg, NoProgressBars)?
                    .infos_files()
                    .map_err(rustic_err)?;
                Ok(RepoStats {
                    stored_bytes: infos.repo.iter().map(|i| i.size).sum(),
                })
            })
            .await?;
        Ok(stats)
    }
}

/// Forwards the byte progress of a backup and collects unreadable files.
#[derive(Debug, Clone)]
struct LiveBars {
    tx: ProgressTx,
    errors: Arc<Mutex<Vec<String>>>,
}

impl ProgressBars for LiveBars {
    fn progress(&self, tpe: ProgressType, prefix: &str) -> RusticProgressHandle {
        let live = matches!(tpe, ProgressType::Bytes) && prefix.starts_with("backing up");
        RusticProgressHandle::new(LiveProgress {
            tx: live.then(|| self.tx.clone()),
            errors: self.errors.clone(),
            total: AtomicU64::new(0),
            done: AtomicU64::new(0),
            last_sent: Mutex::new(None),
        })
    }
}

#[derive(Debug)]
struct LiveProgress {
    tx: Option<ProgressTx>,
    errors: Arc<Mutex<Vec<String>>>,
    total: AtomicU64,
    done: AtomicU64,
    last_sent: Mutex<Option<Instant>>,
}

impl LiveProgress {
    fn send(&self, force: bool) {
        let Some(tx) = &self.tx else { return };
        let mut last = self.last_sent.lock().unwrap();
        if !force && last.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return;
        }
        *last = Some(Instant::now());
        tx.send_replace(Some(Progress {
            total_bytes: self.total.load(Ordering::Relaxed),
            bytes_done: self.done.load(Ordering::Relaxed),
        }));
    }
}

impl RusticProgress for LiveProgress {
    fn is_hidden(&self) -> bool {
        self.tx.is_none()
    }
    fn set_length(&self, len: u64) {
        self.total.store(len, Ordering::Relaxed);
        self.send(true);
    }
    fn set_title(&self, _title: &str) {}
    fn inc(&self, inc: u64) {
        self.done.fetch_add(inc, Ordering::Relaxed);
        self.send(false);
    }
    fn finish(&self) {
        self.send(true);
    }
    fn error(&self, item: Option<&str>, during: &str, message: &str) {
        tracing::warn!(item, during, message, "backup item failed");
        let mut errors = self.errors.lock().unwrap();
        if errors.len() < MAX_REPORTED_ERRORS {
            errors.push(match item {
                Some(item) => format!("{item}: {message}"),
                None => format!("{during}: {message}"),
            });
        }
    }
}
