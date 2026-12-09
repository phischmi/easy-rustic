//! Backup engine abstraction. The first implementation calls the restic
//! binary; rustic could follow behind the same trait, since both share the
//! repository format. Methods for restore, forget/prune and check are added
//! with the milestones that use them.

mod error;
pub mod json;
mod restic;

use std::path::PathBuf;

use anyhow::Result;
use async_trait::async_trait;

pub use error::{EngineError, ErrorKind};
pub use json::{BackupSummary, Progress, RepoStats, Snapshot};
pub use restic::ResticCli;

/// Receives the latest progress of a running job.
pub type ProgressTx = tokio::sync::watch::Sender<Option<Progress>>;

#[derive(Debug, Clone)]
pub struct BackupSource {
    pub path: PathBuf,
    pub excludes: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum RepoState {
    /// Not checked yet.
    Unknown,
    Ready,
    /// Reachable, but no repository there yet.
    Missing,
    Error(EngineError),
}

#[async_trait]
pub trait BackupEngine: Send + Sync {
    async fn status(&self) -> RepoState;
    async fn init(&self) -> Result<()>;
    async fn backup(&self, src: &BackupSource, progress: &ProgressTx) -> Result<BackupSummary>;
    async fn snapshots(&self) -> Result<Vec<Snapshot>>;
    async fn stats(&self) -> Result<RepoStats>;
}
