//! `BackupEngine` on top of rustic_core, in-process. rustic_core is
//! synchronous, so every call runs on a blocking thread.
//!
//! rustic offers no way to cancel a running command: after a timeout the
//! call is reported as failed and its thread ends on its own (network calls
//! are bounded by the backend timeouts below). Interrupted backups leave
//! only unreferenced data, which a later prune removes.

use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Result;
use async_trait::async_trait;
use rustic_backend::BackendOptions;
use rustic_core::{
    BackupOptions, CheckOptions, ConfigOptions, Credentials, KeepOptions, KeyOptions, LimitOption,
    LocalDestination, LsOptions, NoProgressBars, PathList, Progress as RusticProgressHandle,
    ProgressBars, ProgressType, PruneOptions, ReadSubsetOption, Repository, RepositoryOptions,
    RestoreOptions, RusticError, RusticProgress, SnapshotOptions,
    repofile::{Node, SnapshotFile},
};

use super::{
    BackupEngine, BackupSource, BackupSummary, EngineError, Entry, ErrorKind, Progress, ProgressTx,
    RepoState, RepoStats, RestoreSummary, Retention, Snapshot, s3,
};
use crate::config::RusticConfig;

/// The repository check gives up sooner than rustic's retries so the UI can
/// say what is wrong.
const STATUS_TIMEOUT: Duration = Duration::from_secs(2 * 60);
const QUICK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// At most this many unreadable files are listed in the details.
const MAX_REPORTED_ERRORS: usize = 50;

pub struct RusticEngine {
    /// `None` until a storage target is set up; replaced when it changes.
    cfg: std::sync::RwLock<Option<RusticConfig>>,
    /// Prune deletes pack files at once; it waits for browsing and
    /// downloads, which run outside the job queue.
    reads: Arc<RwLock<()>>,
}

type Res<T> = std::result::Result<T, EngineError>;

fn rustic_err(e: Box<RusticError>) -> EngineError {
    EngineError::from_rustic(&e)
}

impl RusticEngine {
    pub fn new(cfg: Option<RusticConfig>) -> Self {
        Self {
            cfg: std::sync::RwLock::new(cfg),
            reads: Arc::default(),
        }
    }

    pub fn configure(&self, cfg: Option<RusticConfig>) {
        *self.cfg.write().unwrap() = cfg;
    }

    fn cfg(&self) -> Res<RusticConfig> {
        self.cfg
            .read()
            .unwrap()
            .clone()
            .ok_or_else(|| EngineError::new(ErrorKind::NotConfigured, "no storage target set up"))
    }

    async fn blocking<T: Send + 'static>(
        &self,
        what: &str,
        limit: Option<Duration>,
        f: impl FnOnce(RusticConfig) -> Res<T> + Send + 'static,
    ) -> Res<T> {
        let cfg = self.cfg()?;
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

fn opened<P: ProgressBars>(cfg: &RusticConfig, pb: P) -> Res<Repository<rustic_core::OpenStatus>> {
    repository(cfg, pb)?
        .open(&credentials(cfg))
        .map_err(rustic_err)
}

fn find_snapshot<S: rustic_core::Open>(repo: &Repository<S>, id: &str) -> Res<SnapshotFile> {
    repo.get_snapshot_from_str(id, |_| true).map_err(rustic_err)
}

fn ls_opts(recursive: bool) -> LsOptions {
    let mut o = LsOptions::default();
    o.recursive = recursive;
    o
}

fn entry(path: String, n: &Node) -> Entry {
    Entry {
        path,
        is_dir: n.is_dir(),
        size: n.meta.size,
        mtime: n.meta.mtime.map(|t| t.as_second()),
    }
}

fn join(base: &str, rel: &Path) -> String {
    let rel = rel.to_string_lossy();
    match (base.trim_end_matches('/'), rel.as_ref()) {
        (b, "") => {
            if b.is_empty() {
                "/".into()
            } else {
                b.to_string()
            }
        }
        (b, r) => format!("{b}/{r}"),
    }
}

/// Prune options for both the estimate and the real run. easy-rustic is the
/// only writer, so unused packs are deleted right away instead of a day later.
fn prune_opts(ignore: Vec<rustic_core::repofile::SnapshotId>) -> PruneOptions {
    let mut o = PruneOptions::default();
    o.instant_delete = true;
    o.max_repack = LimitOption::Unlimited;
    o.ignore_snaps = ignore;
    o
}

fn freed(plan: &rustic_core::PrunePlan) -> u64 {
    let s = plan.stats.size_sum();
    s.remove + s.repackrm
}

/// The opendal throttle for a limit in Mbit/s. Every single transfer (a
/// whole pack file) must fit into the burst; packs stay far below 256 MiB.
fn throttle(mbit: u32) -> Option<String> {
    (mbit > 0).then(|| format!("{}kB,256MiB", u64::from(mbit) * 125))
}

/// `webdav:https://user:pw@host/path` → endpoint, root, user and password
/// for opendal; the login percent-decoded.
fn webdav_parts(repo: &str) -> Option<(String, String, Option<String>, Option<String>)> {
    let url = repo.strip_prefix("webdav:")?;
    let (scheme, rest) = url.split_once("://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (login, host) = match authority.rsplit_once('@') {
        Some((l, h)) => (Some(l), h),
        None => (None, authority),
    };
    let (user, password) = match login {
        Some(l) => {
            let (u, p) = l.split_once(':').unwrap_or((l, ""));
            (Some(url_decode(u)), Some(url_decode(p)))
        }
        None => (None, None),
    };
    Some((
        format!("{scheme}://{host}"),
        format!("/{}", path.trim_matches('/')),
        user,
        password,
    ))
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `sftp://user@host[:port]/path` → endpoint, user and root for opendal.
fn sftp_parts(repo: &str) -> Option<(String, String, String)> {
    let rest = repo.strip_prefix("sftp://")?;
    let (login, rest) = rest.split_once('@')?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    Some((
        format!("ssh://{host}"),
        url_decode(login),
        format!("/{}", path.trim_matches('/')),
    ))
}

/// Accepts restic's `s3:https://host/bucket/path`, easy-rustic's
/// `webdav:https://user:pw@host/path` and passes everything else (local
/// path, `rest:`, `opendal:`) to rustic unchanged.
fn backend_options(cfg: &RusticConfig) -> Res<BackendOptions> {
    let repo = cfg.repository.0.as_str();
    let mut options = BTreeMap::new();
    let mut set = |k: &str, v: &str| {
        options.insert(k.to_string(), v.to_string());
    };
    let repository = if let Some(parts) = s3::parts(repo) {
        let (endpoint, bucket, root) = parts?;
        set("endpoint", &endpoint);
        set("bucket", &bucket);
        set("root", &format!("/{root}"));
        set("region", s3::region(cfg));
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
    } else if let Some((endpoint, root, user, password)) = webdav_parts(repo) {
        set("endpoint", &endpoint);
        set("root", &root);
        if let Some(u) = user {
            set("username", &u);
        }
        if let Some(p) = password {
            set("password", &p);
        }
        "opendal:webdav".to_string()
    } else if let Some((endpoint, user, root)) = sftp_parts(repo) {
        set("endpoint", &endpoint);
        set("user", &user);
        set("root", &root);
        set("key", &cfg.ssh_key.display().to_string());
        // Trust on first use; the host key is kept in known_hosts.
        set("known_hosts_strategy", "add");
        "opendal:sftp".to_string()
    } else {
        repo.to_string()
    };
    if repository.contains(':') && !repository.starts_with('/') {
        // A stalled connection fails instead of hanging the job.
        set("http-connect-timeout", "30s");
        set("http-read-timeout", "2m");
    }
    if let Some(t) = throttle(cfg.bandwidth_mbit.load(Ordering::Relaxed))
        && repository.starts_with("opendal:")
    {
        set("throttle", &t);
    }
    Ok(BackendOptions::default()
        .repository(repository)
        .options(options))
}

#[async_trait]
impl BackupEngine for RusticEngine {
    async fn status(&self) -> RepoState {
        if self.cfg.read().unwrap().is_none() {
            return RepoState::NotConfigured;
        }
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
        let init = || {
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
        };
        match init().await {
            Err(e) if e.kind == ErrorKind::RepoMissing => {
                s3::create_bucket(&self.cfg()?).await?;
                init().await?;
            }
            r => r?,
        }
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
            prefix: "backing up",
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

    async fn list(&self, snapshot: &str, path: &str) -> Result<Vec<Entry>> {
        let (id, path) = (snapshot.to_string(), path.to_string());
        let reads = self.reads.clone();
        let out = self
            .blocking("list", Some(QUICK_TIMEOUT), move |cfg| {
                let _read = reads.read().unwrap_or_else(|e| e.into_inner());
                let repo = opened(&cfg, NoProgressBars)?
                    .to_indexed()
                    .map_err(rustic_err)?;
                let snap = find_snapshot(&repo, &id)?;
                let node = repo
                    .node_from_snapshot_and_path(&snap, &path)
                    .map_err(rustic_err)?;
                let mut out = Vec::new();
                for item in repo.ls(&node, &ls_opts(false)).map_err(rustic_err)? {
                    let (rel, n) = item.map_err(rustic_err)?;
                    out.push(entry(join(&path, &rel), &n));
                }
                Ok(out)
            })
            .await?;
        Ok(out)
    }

    async fn walk(&self, snapshot: &str) -> Result<Vec<Entry>> {
        let id = snapshot.to_string();
        let reads = self.reads.clone();
        let out = self
            .blocking("walk", None, move |cfg| {
                let _read = reads.read().unwrap_or_else(|e| e.into_inner());
                let repo = opened(&cfg, NoProgressBars)?
                    .to_indexed()
                    .map_err(rustic_err)?;
                let snap = find_snapshot(&repo, &id)?;
                let node = repo
                    .node_from_snapshot_and_path(&snap, "/")
                    .map_err(rustic_err)?;
                let mut out = Vec::new();
                for item in repo.ls(&node, &ls_opts(true)).map_err(rustic_err)? {
                    let (rel, n) = item.map_err(rustic_err)?;
                    out.push(entry(join("/", &rel), &n));
                }
                Ok(out)
            })
            .await?;
        Ok(out)
    }

    async fn restore(
        &self,
        snapshot: &str,
        paths: &[String],
        dest: &Path,
        progress: &ProgressTx,
    ) -> Result<RestoreSummary> {
        let (id, paths, dest) = (snapshot.to_string(), paths.to_vec(), dest.to_path_buf());
        let bars = LiveBars {
            tx: progress.clone(),
            errors: Arc::default(),
            prefix: "restoring",
        };
        let out = self
            .blocking("restore", None, move |cfg| {
                let repo = opened(&cfg, bars)?.to_indexed().map_err(rustic_err)?;
                let snap = find_snapshot(&repo, &id)?;
                let opts = RestoreOptions::default();
                let mut sum = RestoreSummary::default();
                for path in &paths {
                    let node = repo
                        .node_from_snapshot_and_path(&snap, path)
                        .map_err(rustic_err)?;
                    let target: PathBuf = dest.join(path.trim_start_matches('/'));
                    let target = target.to_string_lossy();
                    let dest =
                        LocalDestination::new(&target, true, !node.is_dir()).map_err(rustic_err)?;
                    let recursive = ls_opts(true);
                    let ls = || repo.ls(&node, &recursive).map_err(rustic_err);
                    let plan = repo
                        .prepare_restore(&opts, ls()?, &dest, false)
                        .map_err(rustic_err)?;
                    sum.files += plan.stats.files.restore;
                    sum.bytes += plan.restore_size;
                    repo.restore(plan, &opts, ls()?, &dest)
                        .map_err(rustic_err)?;
                }
                Ok(sum)
            })
            .await?;
        Ok(out)
    }

    fn download(
        &self,
        snapshot: &str,
        path: &str,
        zip: bool,
        mut w: Box<dyn Write + Send>,
    ) -> Result<()> {
        let _read = self.reads.read().unwrap_or_else(|e| e.into_inner());
        let repo = opened(&self.cfg()?, NoProgressBars)?
            .to_indexed()
            .map_err(rustic_err)?;
        let snap = find_snapshot(&repo, snapshot)?;
        let node = repo
            .node_from_snapshot_and_path(&snap, path)
            .map_err(rustic_err)?;
        if !zip {
            repo.dump(&node, &mut w).map_err(rustic_err)?;
            return Ok(());
        }
        let root = node.name().to_string_lossy().into_owned();
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(true);
        let mut z = zip::ZipWriter::new_stream(w);
        for item in repo.ls(&node, &ls_opts(true)).map_err(rustic_err)? {
            let (rel, n) = item.map_err(rustic_err)?;
            let name = format!("{root}/{}", rel.to_string_lossy());
            if n.is_dir() {
                z.add_directory(name, opts)?;
            } else if n.is_file() {
                z.start_file(name, opts)?;
                repo.dump(&n, &mut z).map_err(rustic_err)?;
            }
        }
        z.finish()?;
        Ok(())
    }

    async fn forget_plan(&self, keep: Retention) -> Result<Vec<String>> {
        if keep == Retention::default() {
            return Ok(vec![]);
        }
        let ids = self
            .blocking("forget", Some(QUICK_TIMEOUT), move |cfg| {
                let repo = opened(&cfg, NoProgressBars)?;
                let mut groups: BTreeMap<(String, Vec<String>), Vec<SnapshotFile>> =
                    BTreeMap::new();
                for s in repo.get_all_snapshots().map_err(rustic_err)? {
                    let key = (s.hostname.clone(), s.paths.iter().cloned().collect());
                    groups.entry(key).or_default().push(s);
                }
                let n = |v: u32| (v > 0).then_some(v as i32);
                let mut k = KeepOptions::default();
                k.keep_daily = n(keep.daily);
                k.keep_weekly = n(keep.weekly);
                k.keep_monthly = n(keep.monthly);
                k.keep_yearly = n(keep.yearly);
                let now = rustic_core::jiff::Zoned::now();
                let mut out = Vec::new();
                for snaps in groups.into_values() {
                    for f in k.apply(snaps, &now).map_err(rustic_err)? {
                        if !f.keep {
                            out.push(f.snapshot.id.to_hex().as_str().to_string());
                        }
                    }
                }
                Ok(out)
            })
            .await?;
        Ok(ids)
    }

    async fn delete_snapshots(&self, ids: &[String]) -> Result<()> {
        let ids = ids.to_vec();
        self.blocking("forget", Some(QUICK_TIMEOUT), move |cfg| {
            let repo = opened(&cfg, NoProgressBars)?;
            let snaps = repo.get_snapshots(&ids).map_err(rustic_err)?;
            let ids: Vec<_> = snaps.into_iter().map(|s| s.id).collect();
            repo.delete_snapshots(&ids).map_err(rustic_err)
        })
        .await?;
        Ok(())
    }

    async fn prune_estimate(&self, without: &[String]) -> Result<u64> {
        let without = without.to_vec();
        let bytes = self
            .blocking("prune", None, move |cfg| {
                let repo = opened(&cfg, NoProgressBars)?;
                let ignore = repo
                    .get_snapshots(&without)
                    .map_err(rustic_err)?
                    .into_iter()
                    .map(|s| s.id)
                    .collect();
                let plan = repo.prune_plan(&prune_opts(ignore)).map_err(rustic_err)?;
                Ok(freed(&plan))
            })
            .await?;
        Ok(bytes)
    }

    async fn prune(&self) -> Result<u64> {
        let reads = self.reads.clone();
        let bytes = self
            .blocking("prune", None, move |cfg| {
                let _write = reads.write().unwrap_or_else(|e| e.into_inner());
                let repo = opened(&cfg, NoProgressBars)?;
                let opts = prune_opts(vec![]);
                let plan = repo.prune_plan(&opts).map_err(rustic_err)?;
                let bytes = freed(&plan);
                repo.prune(&opts, plan).map_err(rustic_err)?;
                Ok(bytes)
            })
            .await?;
        Ok(bytes)
    }

    async fn check(&self) -> Result<()> {
        self.blocking("check", None, move |cfg| {
            let repo = opened(&cfg, NoProgressBars)?;
            let results = repo.check(CheckOptions::default()).map_err(rustic_err)?;
            results.is_ok().map_err(|e| EngineError {
                kind: ErrorKind::Damaged,
                ..rustic_err(e)
            })
        })
        .await?;
        Ok(())
    }

    async fn check_data(&self, percent: f64) -> Result<()> {
        self.blocking("check", None, move |cfg| {
            let repo = opened(&cfg, NoProgressBars)?;
            let opts = CheckOptions::default()
                .read_data(true)
                .read_data_subset(ReadSubsetOption::Percentage(percent));
            let results = repo.check(opts).map_err(rustic_err)?;
            results.is_ok().map_err(|e| EngineError {
                kind: ErrorKind::Damaged,
                ..rustic_err(e)
            })
        })
        .await?;
        Ok(())
    }

    async fn verify_restore(&self, snapshot: &str, paths: &[String], dest: &Path) -> Result<usize> {
        let (id, paths, dest) = (snapshot.to_string(), paths.to_vec(), dest.to_path_buf());
        let differ = self
            .blocking("restore", None, move |cfg| {
                let repo = opened(&cfg, NoProgressBars)?
                    .to_indexed()
                    .map_err(rustic_err)?;
                let snap = find_snapshot(&repo, &id)?;
                let restore = RestoreOptions::default();
                let verify = RestoreOptions::default().verify_existing(true);
                let mut differ = 0;
                for path in &paths {
                    let node = repo
                        .node_from_snapshot_and_path(&snap, path)
                        .map_err(rustic_err)?;
                    let target = dest.join(path.trim_start_matches('/'));
                    let target = target.to_string_lossy();
                    let dest = LocalDestination::new(&target, true, true).map_err(rustic_err)?;
                    let recursive = ls_opts(true);
                    let ls = || repo.ls(&node, &recursive).map_err(rustic_err);
                    let plan = repo
                        .prepare_restore(&restore, ls()?, &dest, false)
                        .map_err(rustic_err)?;
                    repo.restore(plan, &restore, ls()?, &dest)
                        .map_err(rustic_err)?;
                    // Read the restored file again and compare it with the
                    // blobs in the repository (restic's `restore --verify`).
                    let check = repo
                        .prepare_restore(&verify, ls()?, &dest, true)
                        .map_err(rustic_err)?;
                    differ += (check.stats.files.modify + check.stats.files.restore) as usize;
                }
                Ok(differ)
            })
            .await?;
        Ok(differ)
    }
}

/// Forwards the byte progress of a backup and collects unreadable files.
#[derive(Debug, Clone)]
struct LiveBars {
    tx: ProgressTx,
    errors: Arc<Mutex<Vec<String>>>,
    /// Only the byte progress whose prefix starts with this is forwarded.
    prefix: &'static str,
}

impl ProgressBars for LiveBars {
    fn progress(&self, tpe: ProgressType, prefix: &str) -> RusticProgressHandle {
        let live = matches!(tpe, ProgressType::Bytes) && prefix.starts_with(self.prefix);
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

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    #[test]
    fn webdav_address_is_split() {
        assert_eq!(
            webdav_parts(
                "webdav:https://u:p%40w%3A1@dav.example.com:8443/remote.php/dav/files/u/backup/"
            ),
            Some((
                "https://dav.example.com:8443".into(),
                "/remote.php/dav/files/u/backup".into(),
                Some("u".into()),
                Some("p@w:1".into())
            ))
        );
        assert_eq!(
            webdav_parts("webdav:http://nas"),
            Some(("http://nas".into(), "/".into(), None, None))
        );
        assert_eq!(webdav_parts("rest:http://nas"), None);
        assert_eq!(
            sftp_parts("sftp://u1@box.example.de:23/backups/nas"),
            Some((
                "ssh://box.example.de:23".into(),
                "u1".into(),
                "/backups/nas".into()
            ))
        );
    }

    #[test]
    fn throttle_option() {
        assert_eq!(throttle(0), None);
        let t = throttle(40).unwrap();
        assert_eq!(t, "5000kB,256MiB");
        assert!(rustic_backend::opendal::Throttle::from_str(&t).is_ok());
    }
}
