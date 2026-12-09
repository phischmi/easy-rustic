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
    timeout: std::time::Duration,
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
                stderr: e.stderr,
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
    pub fn new(db: Db, engine: Arc<dyn BackupEngine>, timeout: std::time::Duration) -> Self {
        Self {
            inner: Arc::new(Inner {
                db,
                engine,
                live: watch::Sender::new(Live::default()),
                wake: Notify::new(),
                repo: RwLock::new(RepoState::Unknown),
                timeout,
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
            r = tokio::time::timeout(self.inner.timeout, self.execute(&job)) => match r {
                Ok(r) => r,
                Err(_) => Err(Failure {
                    message: format!(
                        "Abgebrochen nach {} Stunden ohne Ergebnis. Prüfe die Verbindung zum Speicherziel und starte das Backup erneut.",
                        self.inner.timeout.as_secs() / 3600
                    ),
                    stderr: String::new(),
                }),
            },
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
        if tokio::fs::metadata(&source.path).await.is_err() {
            return Err(fail(format!(
                "Der Ordner {} wurde nicht gefunden. Prüfe, ob er in compose.yml unter volumes eingebunden ist.",
                source.path
            )));
        }
        if matches!(self.repo_state(), RepoState::Missing) {
            return Err(fail(
                "Das Speicherziel ist noch nicht eingerichtet. Richte es in der Übersicht mit „Speicherziel einrichten“ ein."
                    .into(),
            ));
        }

        let src = BackupSource {
            path: source.path.into(),
            excludes: source
                .excludes
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect(),
        };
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
            snapshot_id: summary.snapshot_id,
            files_processed: Some(summary.total_files_processed),
            bytes_processed: Some(summary.total_bytes_processed),
            data_added: Some(summary.data_added),
        })
    }

    /// Store current repository figures.
    async fn refresh(&self) -> Result<()> {
        let snaps = self.inner.engine.snapshots().await?;
        let stats = self.inner.engine.stats().await?;
        let oldest = snaps.iter().map(|s| s.time.timestamp()).min();
        db::stats::insert(
            &self.inner.db,
            stats.total_size,
            crate::engine::json::protected_bytes(&snaps),
            snaps.len(),
            oldest,
        )
        .await
    }
}
