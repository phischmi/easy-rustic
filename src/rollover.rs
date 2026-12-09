//! Storage limit: when the repository fills the quota beyond 85 %, delete the
//! oldest states until about 75 % is reached, then prune once. The last 14
//! days and the newest state of every source always stay. After a
//! suspiciously large backup nothing is deleted: those old states may be the
//! ones still intact.

use std::collections::HashMap;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{db, engine::Snapshot};

pub const START_PCT: u64 = 85;
pub const TARGET_PCT: u64 = 75;
pub const KEEP_DAYS: i64 = 14;
pub const MAX_DELETE: usize = 20;
/// New data above this multiple of the usual amount is suspicious.
const SUSPICIOUS_FACTOR: u64 = 3;
/// Runs compared with; fewer than `MIN_HISTORY` are not judged (the first
/// backup of a source is always large).
const HISTORY: i64 = 14;
const MIN_HISTORY: usize = 3;

const KEY: &str = "storage_limit";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Rollover {
    pub at: i64,
    pub removed: usize,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LimitState {
    pub last: Option<Rollover>,
    /// The limit stayed out because of a suspiciously large backup.
    pub blocked: bool,
    /// Even deleting old states does not get below the threshold.
    pub too_small: bool,
}

pub async fn load(db: &db::Db) -> Result<LimitState> {
    db::settings::load(db, KEY).await
}

pub async fn store(db: &db::Db, s: &LimitState) -> Result<()> {
    db::settings::store(db, KEY, s).await
}

pub fn over(stored: u64, quota: u64, pct: u64) -> bool {
    stored.saturating_mul(100) > quota.saturating_mul(pct)
}

/// Bytes to free to get down to the target.
pub fn to_free(stored: u64, quota: u64) -> u64 {
    stored.saturating_sub(quota / 100 * TARGET_PCT)
}

/// States that may go, oldest first, at most `MAX_DELETE`.
pub fn candidates(snaps: &[Snapshot], now: i64) -> Vec<String> {
    let mut newest: HashMap<(&str, &[String]), i64> = HashMap::new();
    for s in snaps {
        let t = newest
            .entry((s.hostname.as_str(), s.paths.as_slice()))
            .or_insert(s.time);
        *t = (*t).max(s.time);
    }
    let floor = now - KEEP_DAYS * 86_400;
    let mut out: Vec<&Snapshot> = snaps
        .iter()
        .filter(|s| s.time < floor)
        .filter(|s| newest[&(s.hostname.as_str(), s.paths.as_slice())] != s.time)
        .collect();
    out.sort_by_key(|s| s.time);
    out.into_iter()
        .take(MAX_DELETE)
        .map(|s| s.id.clone())
        .collect()
}

pub fn suspicious(latest: u64, history: &[u64]) -> bool {
    if history.len() < MIN_HISTORY {
        return false;
    }
    let mut h = history.to_vec();
    h.sort_unstable();
    let median = h[h.len() / 2];
    latest > median.max(1) * SUSPICIOUS_FACTOR
}

/// Was any backup since job `since_job` suspiciously large for its source?
pub async fn recent_suspicious(db: &db::Db, since_job: i64) -> Result<bool> {
    let recent: Vec<(i64, Option<i64>, i64)> = sqlx::query_as(
        "SELECT id, source_id, coalesce(data_added, 0) FROM jobs \
         WHERE kind = 'backup' AND status = 'ok' AND id > ?",
    )
    .bind(since_job)
    .fetch_all(db)
    .await?;
    for (id, source, added) in recent {
        let history: Vec<i64> = sqlx::query_scalar(
            "SELECT coalesce(data_added, 0) FROM jobs WHERE kind = 'backup' AND status = 'ok' \
             AND source_id IS ? AND id < ? ORDER BY id DESC LIMIT ?",
        )
        .bind(source)
        .bind(id)
        .bind(HISTORY)
        .fetch_all(db)
        .await?;
        let history: Vec<u64> = history.into_iter().map(|v| v as u64).collect();
        if suspicious(added as u64, &history) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    fn snap(id: &str, days_ago: i64, path: &str) -> Snapshot {
        Snapshot {
            id: id.into(),
            time: 100 * DAY - days_ago * DAY,
            hostname: "nas".into(),
            paths: vec![path.into()],
            total_bytes_processed: None,
        }
    }

    #[test]
    fn keeps_recent_and_newest_per_source() {
        let snaps = [
            snap("a40", 40, "/a"),
            snap("a30", 30, "/a"),
            snap("a1", 1, "/a"),
            snap("b50", 50, "/b"), // only state of /b
            snap("a20", 20, "/a"),
        ];
        assert_eq!(candidates(&snaps, 100 * DAY), ["a40", "a30", "a20"]);
    }

    #[test]
    fn at_most_twenty() {
        let snaps: Vec<Snapshot> = (15..60).map(|d| snap(&d.to_string(), d, "/a")).collect();
        let c = candidates(&snaps, 100 * DAY);
        assert_eq!(c.len(), MAX_DELETE);
        assert_eq!(c[0], "59");
    }

    #[test]
    fn suspicion_needs_history() {
        assert!(!suspicious(1000, &[1, 2]));
        assert!(!suspicious(30, &[10, 10, 12, 9]));
        assert!(suspicious(31, &[10, 10, 12, 9]));
        assert!(suspicious(10, &[0, 0, 0]));
    }

    #[test]
    fn thresholds() {
        assert!(!over(85, 100, START_PCT));
        assert!(over(86, 100, START_PCT));
        assert_eq!(to_free(90, 100), 15);
    }
}
