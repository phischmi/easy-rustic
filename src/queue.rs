//! Job queue: one worker, so only one job touches the repository at a time.
//! Jobs live in SQLite; the live state (running job, progress) is broadcast
//! through a watch channel for the SSE stream.

use std::sync::{Arc, RwLock};

use anyhow::Result;
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

use crate::{
    db::{
        self, Db,
        jobs::{self, Job, Outcome},
    },
    engine::{BackupEngine, BackupSource, EngineError, Progress, RepoState},
};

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
    live: watch::Sender<Live>,
    wake: Notify,
    repo: RwLock<RepoState>,
}

struct Failure {
    message: String,
    stderr: String,
}

impl From<anyhow::Error> for Failure {
    fn from(e: anyhow::Error) -> Self {
        match e.downcast::<EngineError>() {
            Ok(e) => Failure {
                message: e.friendly(),
                stderr: e.details,
            },
            Err(e) => Failure {
                message: format!(
                    "Unerwarteter Fehler: {e:#}. Versuche es erneut; hilft das nicht, steht mehr im Log."
                ),
                stderr: String::new(),
            },
        }
    }
}

impl Queue {
    pub fn new(db: Db, engine: Arc<dyn BackupEngine>) -> Self {
        Self {
            inner: Arc::new(Inner {
                db,
                engine,
                live: watch::Sender::new(Live::default()),
                wake: Notify::new(),
                repo: RwLock::new(RepoState::Unknown),
            }),
        }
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

    pub async fn enqueue(&self, kind: &str, label: &str) -> Result<bool> {
        let added = jobs::enqueue(&self.inner.db, kind, None, label).await?;
        self.inner.wake.notify_one();
        Ok(added)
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
        if matches!(self.repo_state(), RepoState::Ready)
            && db::stats::latest(&self.inner.db)
                .await
                .ok()
                .flatten()
                .is_none()
            && let Err(e) = self.enqueue(jobs::KIND_REFRESH, "Kennzahlen").await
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
            _ = shutdown.cancelled() => Err(Failure {
                message: "Abgebrochen, weil der Container gestoppt wurde. Starte das Backup erneut.".into(),
                stderr: String::new(),
            }),
        };

        let db = &self.inner.db;
        let saved = match &result {
            Ok(o) => jobs::finish_ok(db, job.id, o).await,
            Err(f) => jobs::finish_failed(db, job.id, &f.message, &f.stderr).await,
        };
        if let Err(e) = saved {
            tracing::error!(error = ?e, id = job.id, "saving job result");
        }
        match &result {
            Ok(_) => {
                tracing::info!(id = job.id, "job finished");
                *self.inner.repo.write().unwrap() = RepoState::Ready;
            }
            Err(f) => {
                tracing::warn!(id = job.id, error = %f.message, "job failed");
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

    async fn execute(&self, job: &Job) -> Result<Outcome, Failure> {
        let empty = Outcome {
            snapshot_id: None,
            files_processed: None,
            bytes_processed: None,
            data_added: None,
        };
        match job.kind.as_str() {
            jobs::KIND_BACKUP => self.backup(job).await,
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
            other => Err(Failure {
                message: format!("Unbekannte Aufgabe „{other}“."),
                stderr: String::new(),
            }),
        }
    }

    async fn backup(&self, job: &Job) -> Result<Outcome, Failure> {
        let fail = |message: String| Failure {
            message,
            stderr: String::new(),
        };
        let source = match job.source_id {
            Some(id) => db::sources::get(&self.inner.db, id).await?,
            None => None,
        }
        .ok_or_else(|| fail("Diese Quelle gibt es nicht mehr.".into()))?;
        let src = resolve_source(&source).map_err(fail)?;
        if source.snapshot_mode {
            check_snapshot_fresh(&self.inner.db, source.id, &src.path)
                .await
                .map_err(|e| match e {
                    SnapshotCheck::Stale(msg) => fail(msg),
                    SnapshotCheck::Db(e) => Failure::from(e),
                })?;
        }
        if matches!(self.repo_state(), RepoState::Missing) {
            return Err(fail(
                "Das Speicherziel ist noch nicht eingerichtet. Richte es in der Übersicht mit „Speicherziel einrichten“ ein."
                    .into(),
            ));
        }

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
        })
    }

    /// Store current repository figures.
    async fn refresh(&self) -> Result<()> {
        let snaps = self.inner.engine.snapshots().await?;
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

/// How long the newest NAS snapshot may stay the same before backups fail.
const MAX_SNAPSHOT_AGE: i64 = 36 * 3600;

enum SnapshotCheck {
    Stale(String),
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
        return Err(SnapshotCheck::Stale(format!(
            "Seit {} Stunden ist kein neuer NAS-Snapshot dazugekommen (neuester: {current}). Prüfe, ob die NAS noch täglich Snapshots anlegt.",
            age / 3600
        )));
    }
    Ok(())
}

/// The folder to read and the path to record. In snapshot mode that is the
/// newest NAS snapshot, recorded under the stable source path so the
/// previous backup is found as parent.
fn resolve_source(source: &db::sources::Source) -> Result<BackupSource, String> {
    let missing = |p: &str| {
        format!(
            "Der Ordner {p} wurde nicht gefunden. Prüfe, ob er in compose.yml unter volumes eingebunden ist."
        )
    };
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
        .ok_or_else(|| {
            format!(
                "Im Ordner {} liegt kein NAS-Snapshot. Prüfe, ob die NAS Snapshots anlegt und der richtige Ordner gewählt ist.",
                source.path
            )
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
