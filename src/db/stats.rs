//! Repository figures over time.

use anyhow::Result;

use super::{Db, now};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RepoStats {
    pub taken_at: i64,
    pub stored_bytes: i64,
    pub protected_bytes: i64,
    pub snapshot_count: i64,
    pub oldest_snapshot: Option<i64>,
}

pub async fn insert(
    db: &Db,
    stored_bytes: u64,
    protected_bytes: u64,
    snapshot_count: usize,
    oldest_snapshot: Option<i64>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO repo_stats (taken_at, stored_bytes, protected_bytes, snapshot_count, oldest_snapshot) \
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(now())
    .bind(stored_bytes as i64)
    .bind(protected_bytes as i64)
    .bind(snapshot_count as i64)
    .bind(oldest_snapshot)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn latest(db: &Db) -> Result<Option<RepoStats>> {
    Ok(sqlx::query_as(
        "SELECT taken_at, stored_bytes, protected_bytes, snapshot_count, oldest_snapshot \
         FROM repo_stats ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(db)
    .await?)
}

/// (unix time, stored bytes) since `since`, oldest first.
pub async fn stored_since(db: &Db, since: i64) -> Result<Vec<(i64, i64)>> {
    Ok(sqlx::query_as(
        "SELECT taken_at, stored_bytes FROM repo_stats WHERE taken_at >= ? ORDER BY taken_at",
    )
    .bind(since)
    .fetch_all(db)
    .await?)
}
