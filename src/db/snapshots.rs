//! Snapshots as of the last refresh, and the file lists used to browse them.

use anyhow::Result;

use super::{Db, now};
use crate::engine::{Entry, Snapshot};

/// File lists kept at most; older ones are rebuilt when opened again.
const KEEP_INDEXES: i64 = 5;

pub async fn replace(db: &Db, snaps: &[Snapshot]) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM snapshots")
        .execute(&mut *tx)
        .await?;
    for s in snaps {
        sqlx::query(
            "INSERT INTO snapshots (id, time, hostname, paths, bytes) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&s.id)
        .bind(s.time)
        .bind(&s.hostname)
        .bind(serde_json::to_string(&s.paths)?)
        .bind(s.total_bytes_processed.map(|b| b as i64))
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("DELETE FROM snapshot_index WHERE snapshot_id NOT IN (SELECT id FROM snapshots)")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    time: i64,
    hostname: String,
    paths: String,
    bytes: Option<i64>,
}

/// Newest first.
pub async fn all(db: &Db) -> Result<Vec<Snapshot>> {
    let rows: Vec<Row> =
        sqlx::query_as("SELECT id, time, hostname, paths, bytes FROM snapshots ORDER BY time DESC")
            .fetch_all(db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|r| Snapshot {
            id: r.id,
            time: r.time,
            hostname: r.hostname,
            paths: serde_json::from_str(&r.paths).unwrap_or_default(),
            total_bytes_processed: r.bytes.map(|b| b as u64),
        })
        .collect())
}

pub async fn is_indexed(db: &Db, snapshot: &str) -> Result<bool> {
    Ok(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM snapshot_index WHERE snapshot_id = ?")
            .bind(snapshot)
            .fetch_one(db)
            .await?
            > 0,
    )
}

fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

pub async fn store_index(db: &Db, snapshot: &str, entries: &[Entry]) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM snapshot_index WHERE snapshot_id = ?")
        .bind(snapshot)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO snapshot_index (snapshot_id, indexed_at) VALUES (?, ?)")
        .bind(snapshot)
        .bind(now())
        .execute(&mut *tx)
        .await?;
    for e in entries {
        sqlx::query(
            "INSERT OR REPLACE INTO snapshot_files (snapshot_id, path, parent, name, is_dir, size, mtime) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(snapshot)
        .bind(&e.path)
        .bind(parent(&e.path))
        .bind(e.name())
        .bind(e.is_dir)
        .bind(e.size as i64)
        .bind(e.mtime)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "DELETE FROM snapshot_index WHERE snapshot_id NOT IN ( \
           SELECT snapshot_id FROM snapshot_index ORDER BY indexed_at DESC LIMIT ?)",
    )
    .bind(KEEP_INDEXES)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct FileRow {
    path: String,
    is_dir: bool,
    size: i64,
    mtime: Option<i64>,
}

impl From<FileRow> for Entry {
    fn from(r: FileRow) -> Self {
        Entry {
            path: r.path,
            is_dir: r.is_dir,
            size: r.size as u64,
            mtime: r.mtime,
        }
    }
}

/// Folders first, then files, by name.
pub async fn children(db: &Db, snapshot: &str, dir: &str) -> Result<Vec<Entry>> {
    let rows: Vec<FileRow> = sqlx::query_as(
        "SELECT path, is_dir, size, mtime FROM snapshot_files WHERE snapshot_id = ? AND parent = ? \
         ORDER BY is_dir DESC, name COLLATE NOCASE",
    )
    .bind(snapshot)
    .bind(dir)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Entry::from).collect())
}

/// `dir` with a trailing slash, to match everything below it.
fn prefix(dir: &str) -> String {
    format!("{}/", dir.trim_end_matches('/'))
}

/// Files and folders below `dir` whose name contains `term`.
pub async fn search(
    db: &Db,
    snapshot: &str,
    dir: &str,
    term: &str,
    limit: i64,
) -> Result<Vec<Entry>> {
    let like = format!(
        "%{}%",
        term.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let below = prefix(dir);
    let rows: Vec<FileRow> = sqlx::query_as(
        "SELECT path, is_dir, size, mtime FROM snapshot_files \
         WHERE snapshot_id = ? AND substr(path, 1, length(?)) = ? AND name LIKE ? ESCAPE '\\' \
         ORDER BY is_dir DESC, name COLLATE NOCASE LIMIT ?",
    )
    .bind(snapshot)
    .bind(&below)
    .bind(&below)
    .bind(&like)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Entry::from).collect())
}

/// Entries by path, e.g. the selection of a restore.
pub async fn lookup(db: &Db, snapshot: &str, paths: &[String]) -> Result<Vec<Entry>> {
    let mut out = Vec::new();
    for p in paths {
        let row: Option<FileRow> = sqlx::query_as(
            "SELECT path, is_dir, size, mtime FROM snapshot_files WHERE snapshot_id = ? AND path = ?",
        )
        .bind(snapshot)
        .bind(p)
        .fetch_optional(db)
        .await?;
        out.extend(row.map(Entry::from));
    }
    Ok(out)
}

/// Total size of the files at or below `path`.
pub async fn size_below(db: &Db, snapshot: &str, path: &str) -> Result<u64> {
    let below = prefix(path);
    let n: Option<i64> = sqlx::query_scalar(
        "SELECT sum(size) FROM snapshot_files WHERE snapshot_id = ? AND is_dir = 0 \
         AND (path = ? OR substr(path, 1, length(?)) = ?)",
    )
    .bind(snapshot)
    .bind(path)
    .bind(&below)
    .bind(&below)
    .fetch_one(db)
    .await?;
    Ok(n.unwrap_or(0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parents() {
        assert_eq!(parent("/a"), "/");
        assert_eq!(parent("/a/b/c.txt"), "/a/b");
    }
}
