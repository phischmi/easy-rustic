//! Starts the automatic backup of all sources and the cleanup (retention,
//! prune, check) on the cron schedules from the settings. A run missed while
//! the container was down is made up at start.

use std::str::FromStr;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use croner::Cron;
use tokio_util::sync::CancellationToken;

use crate::{
    db,
    queue::Queue,
    settings::{Settings, SettingsStore},
};

#[derive(Debug, Clone, Copy)]
pub enum Plan {
    Backup,
    Cleanup,
    RestoreTest,
}

impl Plan {
    fn expr(self, s: &Settings) -> String {
        match self {
            Plan::Backup => s.schedule.clone(),
            Plan::Cleanup => s.cleanup_schedule.clone(),
            Plan::RestoreTest => s.restore_test_schedule.clone(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Plan::Backup => "scheduler_last_run",
            Plan::Cleanup => "scheduler_last_cleanup",
            Plan::RestoreTest => "scheduler_last_restore_test",
        }
    }

    async fn start(self, queue: &Queue, db: &db::Db) {
        let _ = db::settings::store(db, self.key(), &db::now()).await;
        let r = match self {
            Plan::Backup => queue.backup_all().await.map(|n| n > 0),
            Plan::Cleanup => queue.cleanup().await,
            Plan::RestoreTest => queue.restore_test().await,
        };
        match r {
            Ok(_) => tracing::info!(plan = ?self, "scheduled job queued"),
            Err(e) => tracing::error!(plan = ?self, error = ?e, "queueing scheduled job"),
        }
    }
}
/// Older missed runs are not made up.
const CATCH_UP_WINDOW: i64 = 24 * 3600;

pub fn parse(expr: &str) -> Option<Cron> {
    Cron::from_str(expr.trim()).ok()
}

/// Next run after `now`, in the UI time zone.
pub fn next_run(expr: &str, tz: Tz, now: DateTime<Utc>) -> Option<DateTime<Tz>> {
    parse(expr)?
        .find_next_occurrence(&now.with_timezone(&tz), false)
        .ok()
}

/// The schedule in words, e.g. "jede Nacht um 02:00 Uhr".
pub fn describe(expr: &str) -> String {
    let f: Vec<&str> = expr.split_whitespace().collect();
    if let [m, h, "*", "*", "*"] = f.as_slice()
        && let (Ok(m), Ok(h)) = (m.parse::<u32>(), h.parse::<u32>())
        && m < 60
        && h < 24
    {
        return (crate::i18n::t().sched_daily)(h < 6, &format!("{h:02}:{m:02}"));
    }
    (crate::i18n::t().sched_cron)(expr.trim())
}

pub async fn run(
    plan: Plan,
    queue: Queue,
    settings: SettingsStore,
    db: db::Db,
    tz: Tz,
    shutdown: CancellationToken,
) {
    let mut rx = settings.subscribe();
    let mut first = true;
    loop {
        let expr = plan.expr(&rx.borrow_and_update());
        if expr.trim().is_empty() {
            // Turned off.
            tokio::select! {
                r = rx.changed() => if r.is_err() { return },
                _ = shutdown.cancelled() => return,
            }
            continue;
        }
        let Some(cron) = parse(&expr) else {
            tracing::warn!(schedule = %expr, "invalid schedule, no automatic backups");
            tokio::select! {
                r = rx.changed() => if r.is_err() { return },
                _ = shutdown.cancelled() => return,
            }
            continue;
        };
        let now = Utc::now().with_timezone(&tz);
        if first {
            first = false;
            catch_up(plan, &cron, &queue, &db, now).await;
        }
        let Ok(next) = cron.find_next_occurrence(&now, false) else {
            tracing::warn!(schedule = %expr, "schedule never fires, no automatic backups");
            tokio::select! {
                r = rx.changed() => if r.is_err() { return },
                _ = shutdown.cancelled() => return,
            }
            continue;
        };
        let wait = (next - now).to_std().unwrap_or_default();
        tracing::info!(plan = ?plan, next = %next, "next scheduled run");
        tokio::select! {
            _ = tokio::time::sleep(wait) => plan.start(&queue, &db).await,
            r = rx.changed() => if r.is_err() { return },
            _ = shutdown.cancelled() => return,
        }
    }
}

async fn catch_up(plan: Plan, cron: &Cron, queue: &Queue, db: &db::Db, now: DateTime<Tz>) {
    let last: i64 = db::settings::load(db, plan.key()).await.unwrap_or(0);
    if last == 0 {
        // Fresh install: start counting from now.
        let _ = db::settings::store(db, plan.key(), &now.timestamp()).await;
        return;
    }
    if let Ok(prev) = cron.find_previous_occurrence(&now, false)
        && prev.timestamp() > last
        && now.timestamp() - prev.timestamp() < CATCH_UP_WINDOW
    {
        tracing::info!(plan = ?plan, missed = %prev, "making up a missed scheduled run");
        plan.start(queue, db).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_daily_schedules() {
        // Checks the German texts; the default language is English.
        crate::i18n::Lang::De.with(|| {
            assert_eq!(describe("0 2 * * *"), "jede Nacht um 02:00 Uhr");
            assert_eq!(describe("30 19 * * *"), "täglich um 19:30 Uhr");
            assert_eq!(describe("0 3 * * 0"), "nach Zeitplan „0 3 * * 0“");
        })
    }

    #[test]
    fn next_run_in_local_time() {
        let now = DateTime::parse_from_rfc3339("2026-12-09T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next = next_run("0 2 * * *", chrono_tz::Europe::Zurich, now).unwrap();
        assert_eq!(next.to_rfc3339(), "2026-12-10T02:00:00+01:00");
        assert!(next_run("kaputt", chrono_tz::Europe::Zurich, now).is_none());
    }
}
