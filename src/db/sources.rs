//! What gets backed up.

use anyhow::Result;

use super::{Db, now};

#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub struct Source {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub description: String,
    pub excludes: String,
    pub enabled: bool,
    /// `path` holds dated NAS snapshots; back up the newest.
    pub snapshot_mode: bool,
    /// Folder inside the snapshot, empty for all of it.
    pub subpath: String,
    /// Regex for snapshot folder names, empty for all.
    pub snapshot_pattern: String,
}

impl Source {
    pub fn exclude_list(&self) -> Vec<String> {
        self.excludes
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    }

    /// The compiled snapshot name filter; the error is German.
    pub fn snapshot_regex(&self) -> Result<Option<regex::Regex>, String> {
        let p = self.snapshot_pattern.trim();
        if p.is_empty() {
            return Ok(None);
        }
        regex::Regex::new(p)
            .map(Some)
            .map_err(|_| format!("Das Muster „{p}“ ist kein gültiger regulärer Ausdruck."))
    }

    /// The path as stored in snapshots: stable even when the NAS snapshot
    /// name changes every day.
    pub fn stable_path(&self) -> String {
        let sub = self.subpath.trim_matches('/');
        if sub.is_empty() {
            self.path.clone()
        } else {
            format!("{}/{sub}", self.path.trim_end_matches('/'))
        }
    }
}

const COLS: &str =
    "id, name, path, description, excludes, enabled, snapshot_mode, subpath, snapshot_pattern";

pub async fn all(db: &Db) -> Result<Vec<Source>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM sources ORDER BY id"
    )))
    .fetch_all(db)
    .await?)
}

pub async fn enabled(db: &Db) -> Result<Vec<Source>> {
    Ok(all(db).await?.into_iter().filter(|s| s.enabled).collect())
}

pub async fn get(db: &Db, id: i64) -> Result<Option<Source>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM sources WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(db)
    .await?)
}

/// Insert (id 0) or update a source; returns its id.
pub async fn save(db: &Db, s: &Source) -> Result<i64> {
    if s.id == 0 {
        let id = sqlx::query_scalar(
            "INSERT INTO sources (name, path, description, excludes, enabled, snapshot_mode, \
             subpath, snapshot_pattern, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(&s.name)
        .bind(&s.path)
        .bind(&s.description)
        .bind(&s.excludes)
        .bind(s.enabled)
        .bind(s.snapshot_mode)
        .bind(&s.subpath)
        .bind(&s.snapshot_pattern)
        .bind(now())
        .fetch_one(db)
        .await?;
        return Ok(id);
    }
    sqlx::query(
        "UPDATE sources SET name = ?, path = ?, description = ?, excludes = ?, enabled = ?, \
         snapshot_mode = ?, subpath = ?, snapshot_pattern = ? WHERE id = ?",
    )
    .bind(&s.name)
    .bind(&s.path)
    .bind(&s.description)
    .bind(&s.excludes)
    .bind(s.enabled)
    .bind(s.snapshot_mode)
    .bind(&s.subpath)
    .bind(&s.snapshot_pattern)
    .bind(s.id)
    .execute(db)
    .await?;
    Ok(s.id)
}

/// Remove a source and its queued backups. Its backups stay in the repository.
pub async fn delete(db: &Db, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM jobs WHERE source_id = ? AND status = 'queued'")
        .bind(id)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM sources WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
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
    save(
        db,
        &Source {
            name,
            path: path.display().to_string(),
            enabled: true,
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}
