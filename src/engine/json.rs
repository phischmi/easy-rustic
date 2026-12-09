//! restic's `--json` output. Checked against recorded output in
//! `tests/fixtures/restic/` (re-record when the pinned restic version changes).

use chrono::{DateTime, FixedOffset};
use serde::Deserialize;

/// One line of `restic backup --json` on stdout.
#[derive(Debug, Deserialize)]
#[serde(tag = "message_type", rename_all = "snake_case")]
pub enum BackupLine {
    Status(Progress),
    Summary(BackupSummary),
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub percent_done: f64,
    pub seconds_elapsed: u64,
    pub seconds_remaining: Option<u64>,
    pub total_files: u64,
    pub files_done: u64,
    pub total_bytes: u64,
    pub bytes_done: u64,
    pub error_count: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BackupSummary {
    pub files_new: u64,
    pub files_changed: u64,
    pub files_unmodified: u64,
    pub data_added: u64,
    pub data_added_packed: u64,
    pub total_files_processed: u64,
    pub total_bytes_processed: u64,
    pub total_duration: f64,
    pub snapshot_id: Option<String>,
}

/// One line of JSON that restic writes to stderr.
#[derive(Debug, Deserialize)]
#[serde(tag = "message_type", rename_all = "snake_case")]
pub enum StderrLine {
    Error {
        error: ErrorText,
        item: Option<String>,
    },
    ExitError {
        code: i32,
        message: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct ErrorText {
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub short_id: String,
    pub time: DateTime<FixedOffset>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub summary: Option<SnapshotSummary>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SnapshotSummary {
    pub data_added: u64,
    pub total_files_processed: u64,
    pub total_bytes_processed: u64,
}

/// `restic stats --mode raw-data --json`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RepoStats {
    /// Bytes as stored (compressed, encrypted).
    pub total_size: u64,
    pub total_uncompressed_size: u64,
    pub snapshots_count: u64,
}

/// Messages from restic's stderr: the exit error if any, else the item
/// errors, else the plain text.
pub fn stderr_message(stderr: &str) -> String {
    let mut exit = None;
    let mut errors = Vec::new();
    let mut plain = Vec::new();
    for line in stderr.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match serde_json::from_str::<StderrLine>(line) {
            Ok(StderrLine::ExitError { message, .. }) => exit = Some(message),
            Ok(StderrLine::Error { error, .. }) => errors.push(error.message),
            Ok(StderrLine::Other) => {}
            Err(_) => plain.push(line.to_string()),
        }
    }
    let mut parts: Vec<String> = Vec::new();
    parts.extend(exit);
    parts.extend(errors.into_iter().take(3));
    if parts.is_empty() {
        parts.extend(plain.into_iter().take(3));
    }
    parts.join(" · ")
}

/// Size of the data the newest snapshot of each backup set covers.
pub fn protected_bytes(snapshots: &[Snapshot]) -> u64 {
    let mut latest: std::collections::BTreeMap<(String, Vec<String>), &Snapshot> =
        Default::default();
    for s in snapshots {
        let key = (s.hostname.clone(), s.paths.clone());
        if latest.get(&key).is_none_or(|l| l.time < s.time) {
            latest.insert(key, s);
        }
    }
    latest
        .values()
        .filter_map(|s| s.summary.as_ref())
        .map(|s| s.total_bytes_processed)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/restic/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn lines(name: &str) -> Vec<BackupLine> {
        fixture(name)
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn backup_with_progress() {
        let all = lines("backup_progress.jsonl");
        let status: Vec<&Progress> = all
            .iter()
            .filter_map(|l| match l {
                BackupLine::Status(p) => Some(p),
                _ => None,
            })
            .collect();
        assert!(status.len() >= 5);
        assert_eq!(status[0].total_bytes, 900_000_000);
        assert!(
            status
                .windows(2)
                .all(|w| w[0].bytes_done <= w[1].bytes_done)
        );
        let Some(BackupLine::Summary(s)) = all.last() else {
            panic!("last line is the summary")
        };
        assert_eq!(s.files_new, 6);
        assert_eq!(s.total_bytes_processed, 900_000_000);
        assert_eq!(s.snapshot_id.as_deref().map(str::len), Some(64));
    }

    #[test]
    fn second_backup_adds_little() {
        let Some(BackupLine::Summary(s)) = lines("backup2.jsonl").pop() else {
            panic!("summary")
        };
        assert_eq!(s.files_changed, 1);
        assert!(s.data_added < 10_000);
    }

    #[test]
    fn snapshots_and_protected_size() {
        let snaps: Vec<Snapshot> = serde_json::from_str(&fixture("snapshots.json")).unwrap();
        assert_eq!(snaps.len(), 2);
        assert_eq!(snaps[0].hostname, "nas");
        assert_eq!(snaps[0].paths, ["/sources/volume1/dokumente"]);
        // Both snapshots cover the same folder: only the newer one counts.
        let newest = snaps[1].summary.as_ref().unwrap().total_bytes_processed;
        assert_eq!(protected_bytes(&snaps), newest);
    }

    #[test]
    fn stats_raw_data() {
        let s: RepoStats = serde_json::from_str(&fixture("stats_raw.json")).unwrap();
        assert_eq!(s.snapshots_count, 2);
        assert!(s.total_size > 30_000_000);
    }

    #[test]
    fn stderr_messages() {
        assert_eq!(
            stderr_message(&fixture("wrong_password.stderr")),
            "Fatal: wrong password or no key found"
        );
        let unreadable = stderr_message(&fixture("backup_unreadable.stderr"));
        assert!(unreadable.starts_with("Warning: at least one source file could not be read"));
        assert!(unreadable.contains("permission denied"));
        assert!(
            stderr_message(&fixture("cat_config_missing.stderr"))
                .starts_with("Fatal: repository does not exist")
        );
    }
}
