//! Engine results in the shape the app needs, independent of rustic's types.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// 0 while the size of the source is still being counted.
    pub total_bytes: u64,
    pub bytes_done: u64,
}

impl Progress {
    pub fn fraction(&self) -> f64 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.bytes_done as f64 / self.total_bytes as f64).min(1.0)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BackupSummary {
    pub snapshot_id: String,
    pub files_new: u64,
    pub files_changed: u64,
    pub total_files_processed: u64,
    pub total_bytes_processed: u64,
    pub data_added: u64,
    /// Files or folders that could not be read; the rest is saved.
    pub error_count: u64,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub id: String,
    /// Unix seconds.
    pub time: i64,
    pub hostname: String,
    pub paths: Vec<String>,
    pub total_bytes_processed: Option<u64>,
}

/// A file or folder inside a snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Absolute path inside the snapshot, e.g. `/sources/volume1/Fotos/a.jpg`.
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    /// Unix seconds.
    pub mtime: Option<i64>,
}

impl Entry {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// Result of copying snapshots to the second target.
#[derive(Debug, Clone, Default)]
pub struct CopySummary {
    /// Snapshots copied in this run.
    pub copied: usize,
    /// Snapshots at the second target afterwards.
    pub snapshots: usize,
    /// The second target's repository was created in this run.
    pub created: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RestoreSummary {
    pub files: u64,
    pub bytes: u64,
}

/// How many daily, weekly, monthly and yearly states to keep.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Retention {
    pub daily: u32,
    pub weekly: u32,
    pub monthly: u32,
    pub yearly: u32,
}

impl Retention {
    pub fn command(&self) -> String {
        format!(
            "restic forget --keep-daily {} --keep-weekly {} --keep-monthly {} --keep-yearly {} --prune",
            self.daily, self.weekly, self.monthly, self.yearly
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct RepoStats {
    /// Bytes as stored (compressed, encrypted).
    pub stored_bytes: u64,
}

/// Size of the data the newest snapshot of each backup set covers.
pub fn protected_bytes(snapshots: &[Snapshot]) -> u64 {
    let mut latest: BTreeMap<(&str, &[String]), &Snapshot> = BTreeMap::new();
    for s in snapshots {
        let key = (s.hostname.as_str(), s.paths.as_slice());
        if latest.get(&key).is_none_or(|l| l.time < s.time) {
            latest.insert(key, s);
        }
    }
    latest
        .values()
        .filter_map(|s| s.total_bytes_processed)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(time: i64, path: &str, bytes: u64) -> Snapshot {
        Snapshot {
            id: format!("{time}"),
            time,
            hostname: "nas".into(),
            paths: vec![path.into()],
            total_bytes_processed: Some(bytes),
        }
    }

    #[test]
    fn protected_size_counts_newest_per_folder() {
        let snaps = [snap(1, "/a", 100), snap(2, "/a", 120), snap(1, "/b", 50)];
        assert_eq!(protected_bytes(&snaps), 170);
    }

    #[test]
    fn fraction() {
        let p = |done, total| Progress {
            total_bytes: total,
            bytes_done: done,
        };
        assert_eq!(p(5, 0).fraction(), 0.0);
        assert_eq!(p(5, 10).fraction(), 0.5);
        assert_eq!(p(20, 10).fraction(), 1.0);
    }
}
