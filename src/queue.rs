//! Job queue: one worker, so only one job touches the repository at a time.
//! Jobs live in SQLite; the live state (running job, progress) is broadcast
//! through a watch channel for the SSE stream.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};

use anyhow::Result;
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

use crate::{
    db::{
        self, Db,
        jobs::{self, Job, Outcome},
    },
    engine::{BackupEngine, BackupSource, EngineError, ErrorKind, Progress, RepoState},
    i18n::Msg,
    rollover,
    settings::Settings,
};

/// Parameters of a restore job.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RestoreRequest {
    pub snapshot: String,
    pub paths: Vec<String>,
    pub dest: std::path::PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct Live {
    pub running: Option<RunningJob>,
    /// Counts finished jobs, so listeners know when to refresh.
    pub finished: u64,
}

#[derive(Debug, Clone)]
pub struct RunningJob {
    pub id: i64,
    pub kind: String,
    pub label: String,
    pub started_at: i64,
    pub progress: Option<Progress>,
}

#[derive(Clone)]
pub struct Queue {
    inner: Arc<Inner>,
}

struct Inner {
    db: Db,
    engine: Arc<dyn BackupEngine>,
    /// The second target; configured only while the copy is switched on.
    copy: Arc<dyn BackupEngine>,
    live: watch::Sender<Live>,
    wake: Notify,
    repo: RwLock<RepoState>,
    quota: Option<u64>,
    /// Sources whose backup was already tried again after a network error.
    retried: Mutex<HashSet<i64>>,
    dumps: crate::pg::Dumps,
}

/// Restore test: share of the stored data read back, files restored and
/// the largest file taken into the sample (keeps the test to minutes).
const TEST_PERCENT: f64 = 1.0;
const TEST_FILES: usize = 50;
const TEST_MAX_FILE: u64 = 64 << 20;

/// A backup that failed on the network is tried once more after this.
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

struct Failure {
    msg: Msg,
    stderr: String,
}

impl Failure {
    fn network(&self) -> bool {
        matches!(
            self.msg,
            Msg::Engine {
                kind: ErrorKind::Unreachable | ErrorKind::ConnectionLost
            }
        )
    }
}

impl From<Msg> for Failure {
    fn from(msg: Msg) -> Self {
        Failure {
            msg,
            stderr: String::new(),
        }
    }
}

impl From<anyhow::Error> for Failure {
    fn from(e: anyhow::Error) -> Self {
        match e.downcast::<EngineError>() {
            Ok(e) => Failure {
                msg: Msg::Engine { kind: e.kind },
                stderr: e.details,
            },
            Err(e) => Msg::Unexpected {
                error: format!("{e:#}"),
            }
            .into(),
        }
    }
}

impl Queue {
    pub fn new(
        db: Db,
        engine: Arc<dyn BackupEngine>,
        quota: Option<u64>,
        dumps: crate::pg::Dumps,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                db,
                engine,
                copy: Arc::new(crate::engine::RusticEngine::new(None)),
                live: watch::Sender::new(Live::default()),
                wake: Notify::new(),
                repo: RwLock::new(RepoState::Unknown),
                quota,
                retried: Mutex::default(),
                dumps,
            }),
        }
    }

    /// Sets the engine of the second target; call before cloning the queue.
    pub fn with_copy(mut self, copy: Arc<dyn BackupEngine>) -> Self {
        Arc::get_mut(&mut self.inner)
            .expect("with_copy before the queue is shared")
            .copy = copy;
        self
    }

    pub fn copy_engine(&self) -> Arc<dyn BackupEngine> {
        self.inner.copy.clone()
    }

    /// Queue a copy to the second target, if one is set up.
    pub async fn copy(&self) -> Result<bool> {
        if self.inner.copy.config().is_none() {
            return Ok(false);
        }
        self.enqueue(jobs::KIND_COPY, "second copy").await
    }

    pub fn docker(&self) -> Option<crate::pg::Docker> {
        self.inner.dumps.docker.clone()
    }

    pub fn engine(&self) -> Arc<dyn BackupEngine> {
        self.inner.engine.clone()
    }

    pub async fn restore(&self, req: &RestoreRequest, label: &str) -> Result<i64> {
        let id = jobs::enqueue_with(
            &self.inner.db,
            jobs::KIND_RESTORE,
            label,
            &serde_json::to_string(req)?,
        )
        .await?;
        self.inner.wake.notify_one();
        Ok(id)
    }

    pub fn subscribe(&self) -> watch::Receiver<Live> {
        self.inner.live.subscribe()
    }

    pub fn live(&self) -> Live {
        self.inner.live.borrow().clone()
    }

    pub fn repo_state(&self) -> RepoState {
        self.inner.repo.read().unwrap().clone()
    }

    /// Queue a backup of every enabled source. Returns how many were added.
    pub async fn backup_all(&self) -> Result<usize> {
        let mut n = 0;
        for s in db::sources::enabled(&self.inner.db).await? {
            if jobs::enqueue(&self.inner.db, jobs::KIND_BACKUP, Some(s.id), &s.name).await? {
                n += 1;
            }
        }
        self.inner.wake.notify_one();
        Ok(n)
    }

    pub async fn backup_one(&self, source: &db::sources::Source) -> Result<bool> {
        let added = jobs::enqueue(
            &self.inner.db,
            jobs::KIND_BACKUP,
            Some(source.id),
            &source.name,
        )
        .await?;
        self.inner.wake.notify_one();
        Ok(added)
    }

    pub async fn cleanup(&self) -> Result<bool> {
        self.enqueue(jobs::KIND_CLEANUP, "cleanup").await
    }

    pub async fn restore_test(&self) -> Result<bool> {
        self.enqueue(jobs::KIND_RESTORE_TEST, "restore test").await
    }

    pub async fn enqueue(&self, kind: &str, label: &str) -> Result<bool> {
        let added = jobs::enqueue(&self.inner.db, kind, None, label).await?;
        self.inner.wake.notify_one();
        Ok(added)
    }

    /// Checks the storage target again, e.g. after it changed.
    pub async fn recheck(&self) {
        self.check_repo().await;
        if matches!(self.repo_state(), RepoState::Ready)
            && let Err(e) = self.enqueue(jobs::KIND_REFRESH, "figures").await
        {
            tracing::error!(error = ?e, "queueing refresh");
        }
    }

    async fn check_repo(&self) {
        let state = self.inner.engine.status().await;
        if let RepoState::Error(e) = &state {
            tracing::warn!(error = %e, "repository not usable");
        }
        *self.inner.repo.write().unwrap() = state;
    }

    pub async fn run(self, shutdown: CancellationToken) {
        match jobs::fail_interrupted(&self.inner.db).await {
            Ok(n) if n > 0 => tracing::warn!(jobs = n, "marked interrupted jobs as failed"),
            Err(e) => tracing::error!(error = ?e, "cleaning up interrupted jobs"),
            _ => {}
        }
        self.check_repo().await;
        // Figures and the snapshot list are missing on a fresh start and after
        // an update that added the snapshot list.
        let missing = db::stats::latest(&self.inner.db)
            .await
            .ok()
            .flatten()
            .is_none()
            || db::snapshots::all(&self.inner.db)
                .await
                .is_ok_and(|s| s.is_empty());
        if matches!(self.repo_state(), RepoState::Ready)
            && missing
            && let Err(e) = self.enqueue(jobs::KIND_REFRESH, "figures").await
        {
            tracing::error!(error = ?e, "queueing refresh");
        }

        loop {
            let job = match jobs::start_next(&self.inner.db).await {
                Ok(j) => j,
                Err(e) => {
                    tracing::error!(error = ?e, "reading job queue");
                    None
                }
            };
            let Some(job) = job else {
                tokio::select! {
                    _ = self.inner.wake.notified() => continue,
                    _ = shutdown.cancelled() => return,
                }
            };
            self.process(job, &shutdown).await;
            if shutdown.is_cancelled() {
                return;
            }
        }
    }

    async fn process(&self, job: Job, shutdown: &CancellationToken) {
        tracing::info!(id = job.id, kind = %job.kind, label = %job.label, "job started");
        self.inner.live.send_modify(|l| {
            l.running = Some(RunningJob {
                id: job.id,
                kind: job.kind.clone(),
                label: job.label.clone(),
                started_at: job.started_at.unwrap_or_else(db::now),
                progress: None,
            })
        });

        let result = tokio::select! {
            r = self.execute(&job) => r,
            _ = shutdown.cancelled() => Err(Msg::Stopped.into()),
        };

        let db = &self.inner.db;
        let saved = match &result {
            Ok(o) => jobs::finish_ok(db, job.id, o).await,
            Err(f) => jobs::finish_failed(db, job.id, &f.msg.store(), &f.stderr).await,
        };
        if let Err(e) = saved {
            tracing::error!(error = ?e, id = job.id, "saving job result");
        }
        if job.kind == jobs::KIND_BACKUP
            && let Some(source) = job.source_id
        {
            self.retry_later(source, &job.label, &result);
        }
        match &result {
            Ok(_) => {
                tracing::info!(id = job.id, "job finished");
                *self.inner.repo.write().unwrap() = RepoState::Ready;
            }
            Err(f) => {
                tracing::warn!(id = job.id, error = ?f.msg, "job failed");
                if !shutdown.is_cancelled() {
                    self.check_repo().await;
                }
            }
        }
        self.inner.live.send_modify(|l| {
            l.running = None;
            l.finished += 1;
        });
    }

    /// Queues a backup that failed on the network once more, after a pause.
    fn retry_later(&self, source: i64, label: &str, result: &Result<Outcome, Failure>) {
        let mut retried = self.inner.retried.lock().unwrap();
        match result {
            Err(f) if f.network() && retried.insert(source) => {
                tracing::info!(source, "backup failed on the network, trying again later");
                let (q, label) = (self.clone(), label.to_string());
                tokio::spawn(async move {
                    tokio::time::sleep(RETRY_AFTER).await;
                    if let Err(e) =
                        jobs::enqueue(&q.inner.db, jobs::KIND_BACKUP, Some(source), &label).await
                    {
                        tracing::error!(error = ?e, "queueing retry");
                    }
                    q.inner.wake.notify_one();
                });
            }
            // The retry failed too, or another error: the next failure may
            // be tried again.
            Err(_) | Ok(_) => {
                retried.remove(&source);
            }
        }
    }

    async fn execute(&self, job: &Job) -> Result<Outcome, Failure> {
        let empty = Outcome::default();
        match job.kind.as_str() {
            jobs::KIND_BACKUP => {
                let o = self.backup(job).await?;
                if self.inner.quota.is_some() && self.settings().await.storage_limit {
                    let _ =
                        jobs::enqueue(&self.inner.db, jobs::KIND_ROLLOVER, None, "storage limit")
                            .await;
                }
                if let Err(e) = self.copy().await {
                    tracing::error!(error = ?e, "queueing second copy");
                }
                Ok(o)
            }
            jobs::KIND_RESTORE => self.restore_job(job).await,
            jobs::KIND_CLEANUP => {
                let o = self.cleanup_job().await?;
                if self.inner.copy.config().is_some()
                    && let Err(e) = self
                        .enqueue(jobs::KIND_COPY_CLEANUP, "second copy cleanup")
                        .await
                {
                    tracing::error!(error = ?e, "queueing cleanup of the second copy");
                }
                Ok(o)
            }
            jobs::KIND_COPY => self.copy_job().await.map_err(at_copy),
            jobs::KIND_COPY_CLEANUP => self.copy_cleanup_job().await.map_err(at_copy),
            jobs::KIND_ROLLOVER => self.rollover(job.id).await,
            jobs::KIND_INIT => {
                self.inner.engine.init().await?;
                self.check_repo().await;
                self.refresh().await?;
                Ok(empty)
            }
            jobs::KIND_REFRESH => {
                self.refresh().await?;
                Ok(empty)
            }
            jobs::KIND_RESTORE_TEST => {
                let scratch = &self.inner.dumps.scratch;
                let r = self.restore_test_job(scratch).await;
                let _ = std::fs::remove_dir_all(scratch);
                r
            }
            other => Err(Msg::UnknownJob { kind: other.into() }.into()),
        }
    }

    async fn backup(&self, job: &Job) -> Result<Outcome, Failure> {
        let source = match job.source_id {
            Some(id) => db::sources::get(&self.inner.db, id).await?,
            None => None,
        }
        .ok_or(Msg::SourceGone)?;
        let src = if source.is_postgres() {
            self.dump_all().await?;
            BackupSource {
                path: self.inner.dumps.dir.clone(),
                as_path: None,
                excludes: Vec::new(),
            }
        } else {
            let mut src = resolve_source(&source)?;
            let global = self.settings().await.global_excludes;
            src.excludes.splice(0..0, global);
            src
        };
        if source.snapshot_mode {
            check_snapshot_fresh(&self.inner.db, source.id, &src.path)
                .await
                .map_err(|e| match e {
                    SnapshotCheck::Stale(msg) => Failure::from(msg),
                    SnapshotCheck::Db(e) => Failure::from(e),
                })?;
        }
        if matches!(self.repo_state(), RepoState::Missing) {
            return Err(Msg::Engine {
                kind: ErrorKind::RepoMissing,
            }
            .into());
        }

        let (tx, forward) = self.forward_progress();
        let result = self.inner.engine.backup(&src, &tx).await;
        drop(tx);
        let _ = forward.await;
        let summary = result?;

        if let Err(e) = self.refresh().await {
            tracing::warn!(error = ?e, "updating repository figures after backup");
        }
        Ok(Outcome {
            snapshot_id: Some(summary.snapshot_id),
            files_processed: Some(summary.total_files_processed),
            bytes_processed: Some(summary.total_bytes_processed),
            data_added: Some(summary.data_added),
            result: None,
        })
    }

    /// Reads about 5 % of the stored data, restores a random sample of files
    /// from the newest state of each source and compares them with the
    /// repository, then checks that the newest database dumps can be read.
    async fn restore_test_job(&self, scratch: &std::path::Path) -> Result<Outcome, Failure> {
        use rand::seq::IndexedRandom;
        let engine = &self.inner.engine;
        engine.check_data(TEST_PERCENT).await?;

        let mut newest: std::collections::BTreeMap<(String, Vec<String>), crate::engine::Snapshot> =
            Default::default();
        for s in engine.snapshots().await? {
            let key = (s.hostname.clone(), s.paths.clone());
            if newest.get(&key).is_none_or(|n| n.time < s.time) {
                newest.insert(key, s);
            }
        }
        if newest.is_empty() {
            return Err(Msg::NothingToTest.into());
        }
        let dump_dir = self.inner.dumps.dir.display().to_string();
        let mut files = Vec::new();
        let mut dumps = Vec::new();
        for snap in newest.values() {
            for e in engine.walk(&snap.id).await? {
                if e.is_dir {
                    continue;
                }
                if snap.paths.contains(&dump_dir) && e.path.ends_with(".dump") {
                    dumps.push((snap.id.clone(), e.path));
                } else if e.size <= TEST_MAX_FILE {
                    files.push((snap.id.clone(), e.path));
                }
            }
        }
        let sample: Vec<_> = files
            .sample(&mut rand::rng(), TEST_FILES)
            .cloned()
            .collect();
        let mut differ = 0;
        for (snap, path) in sample.iter().chain(&dumps) {
            differ += engine
                .verify_restore(snap, std::slice::from_ref(path), scratch)
                .await?;
        }
        if differ > 0 {
            return Err(Msg::RestoreTestMismatch { files: differ }.into());
        }
        for (_, path) in &dumps {
            let file = scratch.join(path.trim_start_matches('/'));
            crate::pg::readable(&file)
                .await
                .map_err(|error| Msg::DumpUnreadable {
                    file: path.rsplit('/').next().unwrap_or(path).to_string(),
                    error,
                })?;
        }
        Ok(Outcome {
            result: Some(
                Msg::RestoreTestPassed {
                    files: sample.len(),
                    dumps: dumps.len(),
                }
                .store(),
            ),
            ..Outcome::default()
        })
    }

    /// Dumps every labelled database into the staging folder; one failed
    /// dump fails the backup (a backup without a current dump would be a
    /// false sense of safety).
    async fn dump_all(&self) -> Result<(), Failure> {
        let d = &self.inner.dumps;
        let docker = d.docker.as_ref().ok_or(Msg::NoDocker)?;
        let dbs = docker.databases().await?;
        if dbs.is_empty() {
            return Err(Msg::NoDatabases.into());
        }
        let io = |e: std::io::Error| Msg::Unexpected {
            error: format!("{}: {e}", d.dir.display()),
        };
        std::fs::create_dir_all(&d.dir).map_err(io)?;
        for entry in std::fs::read_dir(&d.dir).map_err(io)?.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "dump" || e == "part") {
                std::fs::remove_file(&p).map_err(io)?;
            }
        }
        for db in &dbs {
            tracing::info!(database = %db.label(), "dumping database");
            crate::pg::dump(db, &d.dir).await?;
        }
        Ok(())
    }

    /// A progress channel whose updates show up in the live state.
    fn forward_progress(&self) -> (crate::engine::ProgressTx, tokio::task::JoinHandle<()>) {
        let (tx, mut rx) = watch::channel(None);
        let live = self.inner.live.clone();
        let forward = tokio::spawn(async move {
            while rx.changed().await.is_ok() {
                let p = rx.borrow_and_update().clone();
                live.send_modify(|l| {
                    if let Some(r) = l.running.as_mut() {
                        r.progress = p;
                    }
                });
            }
        });
        (tx, forward)
    }

    async fn settings(&self) -> Settings {
        db::settings::load(&self.inner.db, crate::settings::KEY)
            .await
            .unwrap_or_default()
    }

    async fn restore_job(&self, job: &Job) -> Result<Outcome, Failure> {
        let req: RestoreRequest = job
            .payload
            .as_deref()
            .and_then(|p| serde_json::from_str(p).ok())
            .ok_or(Msg::RestoreIncomplete)?;
        let (tx, forward) = self.forward_progress();
        let result = self
            .inner
            .engine
            .restore(&req.snapshot, &req.paths, &req.dest, &tx)
            .await;
        drop(tx);
        let _ = forward.await;
        let sum = result?;
        Ok(Outcome {
            files_processed: Some(sum.files),
            bytes_processed: Some(sum.bytes),
            result: Some(
                Msg::RestoredTo {
                    dest: req.dest.display().to_string(),
                }
                .store(),
            ),
            ..Default::default()
        })
    }

    /// Copies the snapshots the second target lacks.
    async fn copy_job(&self) -> Result<Outcome, Failure> {
        let Some(dest) = self.inner.copy.config() else {
            return Ok(Outcome {
                result: Some(Msg::CopyOff.store()),
                ..Default::default()
            });
        };
        let sum = self.inner.engine.copy_to(&dest).await?;
        tracing::info!(
            copied = sum.copied,
            total = sum.snapshots,
            "second copy done"
        );
        Ok(Outcome {
            result: Some(
                Msg::Copied {
                    copied: sum.copied,
                    snapshots: sum.snapshots,
                    created: sum.created,
                }
                .store(),
            ),
            ..Default::default()
        })
    }

    /// Retention at the second target: forget and prune, like the main one.
    async fn copy_cleanup_job(&self) -> Result<Outcome, Failure> {
        let copy = &self.inner.copy;
        if copy.config().is_none() {
            return Ok(Outcome {
                result: Some(Msg::CopyOff.store()),
                ..Default::default()
            });
        }
        let keep = self.settings().await.retention;
        let gone = copy.forget_plan(keep).await?;
        if !gone.is_empty() {
            copy.delete_snapshots(&gone).await?;
        }
        let freed = copy.prune().await?;
        Ok(Outcome {
            result: Some(
                Msg::Cleaned {
                    removed: gone.len(),
                    freed,
                }
                .store(),
            ),
            ..Default::default()
        })
    }

    /// Retention: forget, prune, check.
    async fn cleanup_job(&self) -> Result<Outcome, Failure> {
        let keep = self.settings().await.retention;
        let engine = &self.inner.engine;
        let gone = engine.forget_plan(keep).await?;
        if !gone.is_empty() {
            engine.delete_snapshots(&gone).await?;
        }
        let freed = engine.prune().await?;
        engine.check().await?;
        self.refresh().await?;
        Ok(Outcome {
            result: Some(
                Msg::Cleaned {
                    removed: gone.len(),
                    freed,
                }
                .store(),
            ),
            ..Default::default()
        })
    }

    /// The storage limit, after backups.
    async fn rollover(&self, job_id: i64) -> Result<Outcome, Failure> {
        let db = &self.inner.db;
        let Some(quota) = self.inner.quota else {
            return Ok(Outcome::default());
        };
        let done = |msg: Msg| {
            Ok(Outcome {
                result: Some(msg.store()),
                ..Default::default()
            })
        };
        let mut state = rollover::load(db).await?;
        let engine = &self.inner.engine;
        let stored = engine.stats().await?.stored_bytes;
        if !rollover::over(stored, quota, rollover::START_PCT) {
            if state.blocked || state.too_small || state.too_many {
                state.blocked = false;
                state.too_small = false;
                state.too_many = false;
                rollover::store(db, &state).await?;
            }
            return done(Msg::EnoughSpace);
        }
        let since: i64 = sqlx::query_scalar(
            "SELECT coalesce(max(id), 0) FROM jobs WHERE kind = 'rollover' AND status = 'ok' AND id < ?",
        )
        .bind(job_id)
        .fetch_one(db)
        .await
        .map_err(anyhow::Error::from)?;
        if rollover::recent_suspicious(db, since).await? {
            tracing::warn!("storage limit held back: suspiciously large backup");
            state.blocked = true;
            rollover::store(db, &state).await?;
            return done(Msg::RolloverHeld);
        }
        state.blocked = false;

        let snaps = engine.snapshots().await?;
        let all = rollover::candidates(&snaps, db::now());
        let cands = &all[..all.len().min(rollover::MAX_DELETE)];
        let need = rollover::to_free(stored, quota);
        let enough = !cands.is_empty() && engine.prune_estimate(cands).await? >= need;
        state.too_many = !enough && all.len() > cands.len();
        if state.too_many {
            tracing::warn!(
                eligible = all.len(),
                "storage limit stopped: more than {} states would have to go",
                rollover::MAX_DELETE
            );
            state.too_small = false;
            rollover::store(db, &state).await?;
            return done(Msg::RolloverTooMany {
                max: rollover::MAX_DELETE,
            });
        }
        // Smallest number of oldest states whose removal frees enough.
        let mut k = cands.len();
        if enough {
            let (mut lo, mut hi) = (1, k);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if engine.prune_estimate(&cands[..mid]).await? >= need {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            k = lo;
        }
        let mut freed = 0;
        if k > 0 {
            engine.delete_snapshots(&cands[..k]).await?;
            freed = engine.prune().await?;
            self.refresh().await?;
            tracing::warn!(removed = k, freed, ids = ?&cands[..k], "storage limit removed old states");
            state.last = Some(rollover::Rollover {
                at: db::now(),
                removed: k,
                freed_bytes: freed,
            });
        }
        let after = engine.stats().await?.stored_bytes;
        state.too_small = rollover::over(after, quota, rollover::START_PCT);
        rollover::store(db, &state).await?;
        done(Msg::RolloverDone {
            removed: k,
            freed,
            too_small: state.too_small,
        })
    }

    /// Store current repository figures.
    async fn refresh(&self) -> Result<()> {
        let snaps = self.inner.engine.snapshots().await?;
        db::snapshots::replace(&self.inner.db, &snaps).await?;
        let stats = self.inner.engine.stats().await?;
        let oldest = snaps.iter().map(|s| s.time).min();
        db::stats::insert(
            &self.inner.db,
            stats.stored_bytes,
            crate::engine::protected_bytes(&snaps),
            snaps.len(),
            oldest,
        )
        .await
    }
}

/// An engine error at the second target is reported as such, so it is not
/// mistaken for a problem with the main one.
fn at_copy(f: Failure) -> Failure {
    match f.msg {
        Msg::Engine { kind } => Failure {
            msg: Msg::CopyEngine { kind },
            stderr: f.stderr,
        },
        _ => f,
    }
}

/// How long the newest NAS snapshot may stay the same before backups fail.
const MAX_SNAPSHOT_AGE: i64 = 36 * 3600;

enum SnapshotCheck {
    Stale(Msg),
    Db(anyhow::Error),
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct SnapshotSeen {
    path: String,
    since: i64,
}

/// The NAS should make a new snapshot every day. Remember since when the
/// newest one is the newest; fail once that is longer than 36 hours.
async fn check_snapshot_fresh(
    db: &Db,
    source_id: i64,
    path: &std::path::Path,
) -> Result<(), SnapshotCheck> {
    let key = format!("snapshot_seen_{source_id}");
    let seen: SnapshotSeen = db::settings::load(db, &key)
        .await
        .map_err(SnapshotCheck::Db)?;
    let now = db::now();
    let current = path.display().to_string();
    if seen.path != current {
        let new = SnapshotSeen {
            path: current,
            since: now,
        };
        return db::settings::store(db, &key, &new)
            .await
            .map_err(SnapshotCheck::Db);
    }
    let age = now - seen.since;
    if age > MAX_SNAPSHOT_AGE {
        return Err(SnapshotCheck::Stale(Msg::SnapshotStale {
            hours: age / 3600,
            newest: current,
        }));
    }
    Ok(())
}

/// The folder to read and the path to record. In snapshot mode that is the
/// newest NAS snapshot, recorded under the stable source path so the
/// previous backup is found as parent.
fn resolve_source(source: &db::sources::Source) -> Result<BackupSource, Msg> {
    let missing = |p: &str| Msg::FolderMissing { path: p.into() };
    let excludes = source.exclude_list();
    if !source.snapshot_mode {
        if std::fs::metadata(&source.path).is_err() {
            return Err(missing(&source.path));
        }
        return Ok(BackupSource {
            path: source.path.clone().into(),
            as_path: None,
            excludes,
        });
    }
    let newest = crate::sources::newest_snapshot(std::path::Path::new(&source.path))
        .map_err(|_| missing(&source.path))?
        .ok_or_else(|| Msg::NoSnapshot {
            path: source.path.clone(),
        })?;
    let sub = source.subpath.trim_matches('/');
    let path = if sub.is_empty() {
        newest
    } else {
        newest.join(sub)
    };
    if std::fs::metadata(&path).is_err() {
        return Err(missing(&path.display().to_string()));
    }
    Ok(BackupSource {
        path,
        as_path: Some(source.stable_path().into()),
        excludes,
    })
}
