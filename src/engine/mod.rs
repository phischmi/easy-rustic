//! Backup engine abstraction, implemented in-process with rustic_core.
//! Repositories stay restic-compatible, so plain restic can always restore.

mod error;
mod rustic;
mod s3;
mod types;

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::Result;
use async_trait::async_trait;

pub use error::{EngineError, ErrorKind};
pub use rustic::RusticEngine;
pub use types::{
    BackupSummary, CopySummary, Entry, Progress, RepoStats, RestoreSummary, Retention, Snapshot,
    protected_bytes,
};

/// Shown in Home Assistant as the device model.
pub const RUSTIC_VERSION: &str = "rustic_core 0.14";

/// Receives the latest progress of a running job.
pub type ProgressTx = tokio::sync::watch::Sender<Option<Progress>>;

#[derive(Debug, Clone)]
pub struct BackupSource {
    /// Folder to read.
    pub path: PathBuf,
    /// Path recorded in the snapshot instead of `path` (NAS snapshots).
    pub as_path: Option<PathBuf>,
    pub excludes: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum RepoState {
    /// Not checked yet.
    Unknown,
    Ready,
    /// No storage target entered yet.
    NotConfigured,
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
    /// Direct children of a folder in a snapshot.
    async fn list(&self, snapshot: &str, path: &str) -> Result<Vec<Entry>>;
    /// Every file and folder of a snapshot, for the search.
    async fn walk(&self, snapshot: &str) -> Result<Vec<Entry>>;
    /// Restore `paths` below `dest`, keeping their path inside the snapshot.
    async fn restore(
        &self,
        snapshot: &str,
        paths: &[String],
        dest: &Path,
        progress: &ProgressTx,
    ) -> Result<RestoreSummary>;
    /// Write one file, or a folder as ZIP, to `w`. Blocks; call from a
    /// blocking thread.
    fn download(
        &self,
        snapshot: &str,
        path: &str,
        zip: bool,
        w: Box<dyn Write + Send>,
    ) -> Result<()>;
    /// Snapshots the retention would remove, grouped per backed-up path.
    async fn forget_plan(&self, keep: Retention) -> Result<Vec<String>>;
    async fn delete_snapshots(&self, ids: &[String]) -> Result<()>;
    /// Bytes a prune would free if `without` were deleted too.
    async fn prune_estimate(&self, without: &[String]) -> Result<u64>;
    /// Removes unused data; returns the bytes freed.
    async fn prune(&self) -> Result<u64>;
    /// Structure check without reading the data.
    async fn check(&self) -> Result<()>;
    /// Check that also reads about `percent` % of the stored data.
    async fn check_data(&self, _percent: f64) -> Result<()> {
        anyhow::bail!("not supported")
    }
    /// The storage target, if this engine has one.
    fn config(&self) -> Option<crate::config::RusticConfig> {
        None
    }
    /// Copies the snapshots that `dest` lacks to `dest`. Creates the
    /// repository there first if there is none, with the same chunker
    /// parameters, so the copy deduplicates as well as the original.
    async fn copy_to(&self, _dest: &crate::config::RusticConfig) -> Result<CopySummary> {
        anyhow::bail!("not supported")
    }
    /// Restores `paths` of a snapshot into `dest` and reads them back against
    /// the repository; returns how many restored files differ.
    async fn verify_restore(
        &self,
        _snapshot: &str,
        _paths: &[String],
        _dest: &Path,
    ) -> Result<usize> {
        anyhow::bail!("not supported")
    }
}
