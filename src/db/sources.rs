//! What gets backed up.

use anyhow::Result;

use super::{Db, now};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Source {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub excludes: String,
}

pub async fn enabled(db: &Db) -> Result<Vec<Source>> {
    Ok(
        sqlx::query_as(
            "SELECT id, name, path, excludes FROM sources WHERE enabled = 1 ORDER BY id",
        )
        .fetch_all(db)
        .await?,
    )
}

pub async fn get(db: &Db, id: i64) -> Result<Option<Source>> {
    Ok(
        sqlx::query_as("SELECT id, name, path, excludes FROM sources WHERE id = ?")
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}

/// Create the configured default folder source if there is no source yet.
pub async fn ensure_default(db: &Db, path: &std::path::Path) -> Result<()> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM sources")
        .fetch_one(db)
        .await?;
    if count > 0 {
        return Ok(());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    sqlx::query("INSERT INTO sources (name, path, created_at) VALUES (?, ?, ?)")
        .bind(name)
        .bind(path.display().to_string())
        .bind(now())
        .execute(db)
        .await?;
    Ok(())
}
