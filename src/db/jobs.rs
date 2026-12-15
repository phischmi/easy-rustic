//! Job queue and history.

use anyhow::Result;

use super::{Db, now};

pub const KIND_BACKUP: &str = "backup";
pub const KIND_INIT: &str = "init";
pub const KIND_REFRESH: &str = "refresh";
pub const KIND_RESTORE: &str = "restore";
/// Retention: forget, prune, check.
pub const KIND_CLEANUP: &str = "cleanup";
/// Storage limit after backups.
pub const KIND_ROLLOVER: &str = "rollover";
/// Read a sample of the data back and check the database dumps.
pub const KIND_RESTORE_TEST: &str = "restore_test";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Job {
    pub id: i64,
    pub kind: String,
    pub source_id: Option<i64>,
    pub label: String,
    pub status: String,
    pub queued_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub snapshot_id: Option<String>,
    pub files_processed: Option<i64>,
    pub bytes_processed: Option<i64>,
    pub data_added: Option<i64>,
    pub error: Option<String>,
    pub stderr: Option<String>,
    pub payload: Option<String>,
    pub result: Option<String>,
}

impl Job {
    pub fn duration_secs(&self) -> Option<i64> {
        Some(self.finished_at? - self.started_at?)
    }
}

const COLS: &str = "id, kind, source_id, label, status, queued_at, started_at, finished_at, \
                    snapshot_id, files_processed, bytes_processed, data_added, error, stderr, payload, result";

/// Queue a job unless the same kind for the same source is already waiting
/// or running. Returns whether a job was added.
pub async fn enqueue(db: &Db, kind: &str, source_id: Option<i64>, label: &str) -> Result<bool> {
    let added = sqlx::query(
        "INSERT INTO jobs (kind, source_id, label, status, queued_at) \
         SELECT ?, ?, ?, 'queued', ? WHERE NOT EXISTS ( \
           SELECT 1 FROM jobs WHERE kind = ? AND source_id IS ? AND status IN ('queued', 'running'))",
    )
    .bind(kind)
    .bind(source_id)
    .bind(label)
    .bind(now())
    .bind(kind)
    .bind(source_id)
    .execute(db)
    .await?
    .rows_affected();
    Ok(added > 0)
}

/// Queue a job that carries its parameters; never merged with others.
pub async fn enqueue_with(db: &Db, kind: &str, label: &str, payload: &str) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO jobs (kind, label, status, queued_at, payload) VALUES (?, ?, 'queued', ?, ?) \
         RETURNING id",
    )
    .bind(kind)
    .bind(label)
    .bind(now())
    .bind(payload)
    .fetch_one(db)
    .await?)
}

/// Take the oldest queued job and mark it running.
pub async fn start_next(db: &Db) -> Result<Option<Job>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE jobs SET status = 'running', started_at = ? \
         WHERE id = (SELECT id FROM jobs WHERE status = 'queued' ORDER BY id LIMIT 1) \
         RETURNING {COLS}"
    )))
    .bind(now())
    .fetch_optional(db)
    .await?)
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub snapshot_id: Option<String>,
    pub result: Option<String>,
    pub files_processed: Option<u64>,
    pub bytes_processed: Option<u64>,
    pub data_added: Option<u64>,
}

/// A stored result or error in the current language. Older entries were
/// stored as German text and are shown as they are.
pub fn text(stored: &str) -> String {
    match serde_json::from_str::<crate::i18n::Msg>(stored) {
        Ok(m) => (crate::i18n::t().msg)(&m),
        Err(_) => stored.to_string(),
    }
}

pub async fn finish_ok(db: &Db, id: i64, o: &Outcome) -> Result<()> {
    sqlx::query(
        "UPDATE jobs SET status = 'ok', finished_at = ?, snapshot_id = ?, files_processed = ?, \
         bytes_processed = ?, data_added = ?, result = ? WHERE id = ?",
    )
    .bind(now())
    .bind(&o.snapshot_id)
    .bind(o.files_processed.map(|v| v as i64))
    .bind(o.bytes_processed.map(|v| v as i64))
    .bind(o.data_added.map(|v| v as i64))
    .bind(&o.result)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn finish_failed(db: &Db, id: i64, error: &str, stderr: &str) -> Result<()> {
    sqlx::query(
        "UPDATE jobs SET status = 'failed', finished_at = ?, error = ?, stderr = ? WHERE id = ?",
    )
    .bind(now())
    .bind(error)
    .bind(stderr)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

/// Jobs left running by a previous process (container restart) failed.
pub async fn fail_interrupted(db: &Db) -> Result<u64> {
    Ok(sqlx::query(
        "UPDATE jobs SET status = 'failed', finished_at = ?, \
         error = ? WHERE status = 'running'",
    )
    .bind(now())
    .bind(crate::i18n::Msg::Interrupted.store())
    .execute(db)
    .await?
    .rows_affected())
}

pub async fn recent(db: &Db, kind: &str, limit: i64) -> Result<Vec<Job>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM jobs WHERE kind = ? AND status IN ('ok', 'failed') \
         ORDER BY id DESC LIMIT ?"
    )))
    .bind(kind)
    .bind(limit)
    .fetch_all(db)
    .await?)
}

/// The last finished job of a kind, ok or failed.
pub async fn last_done(db: &Db, kind: &str) -> Result<Option<Job>> {
    Ok(recent(db, kind, 1).await?.pop())
}

pub async fn last_ok(db: &Db, kind: &str) -> Result<Option<Job>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM jobs WHERE kind = ? AND status = 'ok' ORDER BY id DESC LIMIT 1"
    )))
    .bind(kind)
    .fetch_optional(db)
    .await?)
}

/// Since when the cleanup is due: its last success, or the first backup if
/// it never ran. `None` before the first backup.
pub async fn cleanup_since(db: &Db) -> Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(
            (SELECT max(finished_at) FROM jobs WHERE kind = ? AND status = 'ok'),
            (SELECT min(queued_at) FROM jobs WHERE kind = ?))",
    )
    .bind(KIND_CLEANUP)
    .bind(KIND_BACKUP)
    .fetch_one(db)
    .await?)
}

pub async fn queued_count(db: &Db) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE status = 'queued'")
            .fetch_one(db)
            .await?,
    )
}

/// Newest finished backup of one source, optionally only successful ones.
pub async fn last_for_source(db: &Db, source_id: i64, only_ok: bool) -> Result<Option<Job>> {
    let status = if only_ok {
        "('ok')"
    } else {
        "('ok', 'failed')"
    };
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM jobs WHERE kind = 'backup' AND source_id = ? AND status IN {status} \
         ORDER BY id DESC LIMIT 1"
    )))
    .bind(source_id)
    .fetch_optional(db)
    .await?)
}

/// Finished backups (ok or failed) since `since`, oldest first.
pub async fn backups_since(db: &Db, since: i64) -> Result<Vec<Job>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM jobs WHERE kind = 'backup' AND status IN ('ok', 'failed') \
         AND finished_at >= ? ORDER BY finished_at"
    )))
    .bind(since)
    .fetch_all(db)
    .await?)
}

/// All jobs, newest first.
pub async fn history(db: &Db, limit: i64) -> Result<Vec<Job>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM jobs ORDER BY id DESC LIMIT ?"
    )))
    .bind(limit)
    .fetch_all(db)
    .await?)
}

/// Enabled sources whose latest finished backup failed: that job each,
/// newest first. A later success of another source does not hide them.
pub async fn failing(db: &Db) -> Result<Vec<Job>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM jobs WHERE status = 'failed' AND id IN ( \
           SELECT (SELECT max(j.id) FROM jobs j WHERE j.source_id = s.id AND j.kind = 'backup' \
                   AND j.status IN ('ok', 'failed')) \
           FROM sources s WHERE s.enabled = 1) \
         ORDER BY id DESC"
    )))
    .fetch_all(db)
    .await?)
}

/// Oldest "last successful backup" over all enabled sources; a source that
/// never succeeded counts from when it was added.
pub async fn stale_since(db: &Db) -> Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT min(coalesce( \
           (SELECT max(j.finished_at) FROM jobs j WHERE j.source_id = s.id \
            AND j.kind = 'backup' AND j.status = 'ok'), s.created_at)) \
         FROM sources s WHERE s.enabled = 1",
    )
    .fetch_one(db)
    .await?)
}

/// How long after a backup finished a later one still counts to the same
/// run: covers the network retry, which is queued ten minutes after the
/// failure.
const RUN_GAP: i64 = 15 * 60;

/// The finished backups of the last run, oldest first: the jobs queued
/// together ("Back up now" or the schedule) and the retries that followed.
pub async fn last_run(db: &Db) -> Result<Vec<Job>> {
    let recent: Vec<Job> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM jobs WHERE kind = 'backup' AND status IN ('ok', 'failed') \
         ORDER BY id DESC LIMIT 500"
    )))
    .fetch_all(db)
    .await?;
    Ok(run_of(recent))
}

/// Takes finished backups newest first and keeps the run of the newest one:
/// going back, an older job belongs to it while the run was queued no later
/// than `RUN_GAP` after that job finished.
fn run_of(newest_first: Vec<Job>) -> Vec<Job> {
    let mut run: Vec<Job> = Vec::new();
    let mut first_queued = i64::MAX;
    for j in newest_first {
        let finished = j.finished_at.unwrap_or(j.queued_at);
        if !run.is_empty() && first_queued > finished + RUN_GAP {
            break;
        }
        first_queued = first_queued.min(j.queued_at);
        run.push(j);
    }
    run.reverse();
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: i64, source: i64, queued: i64, started: i64, finished: i64) -> Job {
        Job {
            id,
            kind: KIND_BACKUP.into(),
            source_id: Some(source),
            label: format!("s{source}"),
            status: "ok".into(),
            queued_at: queued,
            started_at: Some(started),
            finished_at: Some(finished),
            snapshot_id: None,
            files_processed: None,
            bytes_processed: None,
            data_added: None,
            error: None,
            stderr: None,
            payload: None,
            result: None,
        }
    }

    fn ids(run: &[Job]) -> Vec<i64> {
        run.iter().map(|j| j.id).collect()
    }

    #[test]
    fn run_is_the_last_batch() {
        let day = 86_400;
        // Yesterday's run, then today's three sources queued together.
        let jobs = vec![
            job(5, 3, day, day + 200, day + 400),
            job(4, 2, day, day + 60, day + 200),
            job(3, 1, day, day, day + 60),
            job(2, 2, 0, 30, 90),
            job(1, 1, 0, 0, 30),
        ];
        assert_eq!(ids(&run_of(jobs)), [3, 4, 5]);
    }

    #[test]
    fn run_includes_the_retry() {
        // Source 1 failed at 100, its retry was queued ten minutes later.
        let jobs = vec![
            job(4, 1, 700, 700, 760),
            job(3, 3, 0, 300, 400),
            job(2, 2, 0, 100, 300),
            job(1, 1, 0, 0, 100),
        ];
        assert_eq!(ids(&run_of(jobs)), [1, 2, 3, 4]);
    }

    #[test]
    fn run_of_nothing() {
        assert!(run_of(Vec::new()).is_empty());
    }
}
