//! Home Assistant: current facts, problem rules and the MQTT connection.

pub mod entities;
pub mod mqtt;

use std::sync::Mutex;

use anyhow::Result;
use tokio::sync::Notify;

use crate::{
    app::AppState,
    db::{self, jobs},
    engine::RepoState,
    settings::Rules,
};

/// How long "Testmeldung senden" keeps the problem sensor on.
pub const TEST_SECONDS: i64 = 60;

#[derive(Debug, Clone, PartialEq)]
pub enum Connection {
    NotConfigured,
    Connecting,
    Connected,
    /// Last error, in German.
    Failed(String),
}

/// Shared between the MQTT task and the UI.
pub struct Runtime {
    pub connection: Mutex<Connection>,
    pub last_publish: Mutex<Option<i64>>,
    pub test_until: Mutex<Option<i64>>,
    /// Publish everything again (settings or rules changed, test message).
    pub republish: Notify,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            connection: Mutex::new(Connection::NotConfigured),
            last_publish: Mutex::new(None),
            test_until: Mutex::new(None),
            republish: Notify::new(),
        }
    }
}

impl Runtime {
    pub fn connection(&self) -> Connection {
        self.connection.lock().unwrap().clone()
    }

    pub fn set_connection(&self, c: Connection) {
        *self.connection.lock().unwrap() = c;
    }

    pub fn test_active(&self, now: i64) -> bool {
        self.test_until.lock().unwrap().is_some_and(|t| t > now)
    }

    pub fn start_test(&self, now: i64) {
        *self.test_until.lock().unwrap() = Some(now + TEST_SECONDS);
        self.republish.notify_one();
    }
}

/// Everything the entities and problem rules are computed from.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub now: i64,
    pub running: bool,
    pub progress_pct: Option<u8>,
    pub last_backup_failed: bool,
    pub repo_error: bool,
    pub last_ok_at: Option<i64>,
    /// Since when backups are expected (oldest enabled source).
    pub expected_since: Option<i64>,
    pub stored_bytes: Option<u64>,
    pub quota_bytes: Option<u64>,
    pub test: bool,
}

impl Facts {
    pub async fn collect(s: &AppState) -> Result<Self> {
        let now = db::now();
        let live = s.queue.live();
        let last = jobs::recent(&s.db, jobs::KIND_BACKUP, 1).await?.pop();
        let last_ok = jobs::last_ok(&s.db, jobs::KIND_BACKUP).await?;
        let stats = db::stats::latest(&s.db).await?;
        let expected_since: Option<i64> =
            sqlx::query_scalar("SELECT min(created_at) FROM sources WHERE enabled = 1")
                .fetch_one(&s.db)
                .await?;
        let progress_pct = live.running.as_ref().and_then(|r| {
            r.progress
                .as_ref()
                .map(|p| (p.fraction() * 100.0).floor() as u8)
        });
        Ok(Self {
            now,
            running: live.running.is_some(),
            progress_pct,
            last_backup_failed: last.is_some_and(|j| j.status == "failed"),
            repo_error: matches!(s.queue.repo_state(), RepoState::Error(_)),
            last_ok_at: last_ok.and_then(|j| j.finished_at),
            expected_since,
            stored_bytes: stats.map(|st| st.stored_bytes as u64),
            quota_bytes: s.cfg.storage_quota_bytes,
            test: s.ha.test_active(now),
        })
    }

    pub fn status(&self) -> &'static str {
        if self.running {
            "running"
        } else if self.last_backup_failed || self.repo_error {
            "error"
        } else {
            "ok"
        }
    }

    pub fn storage_pct(&self) -> Option<f64> {
        match (self.stored_bytes, self.quota_bytes) {
            (Some(b), Some(q)) if q > 0 => Some((b as f64 / q as f64 * 1000.0).round() / 10.0),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reason {
    /// Stable code for automations.
    pub code: &'static str,
    pub text: String,
}

/// Problem rules that apply now. Rules for retention, storage limit and
/// restore tests have no data yet (milestones 3 and 4).
pub fn problems(f: &Facts, r: &Rules) -> Vec<Reason> {
    let mut out = Vec::new();
    let mut add = |code, text: String| out.push(Reason { code, text });
    if f.test {
        add("test", "Testmeldung aus easy-rustic".into());
    }
    if r.no_backup {
        let since = f.last_ok_at.or(f.expected_since);
        if let Some(t) = since
            && f.now - t > i64::from(r.no_backup_hours) * 3600
        {
            add(
                "no_backup",
                format!(
                    "Kein erfolgreiches Backup seit {} Stunden",
                    (f.now - t) / 3600
                ),
            );
        }
    }
    if r.backup_failed && f.last_backup_failed {
        add(
            "backup_failed",
            "Das letzte Backup ist fehlgeschlagen".into(),
        );
    }
    if r.storage
        && let Some(p) = f.storage_pct()
        && p > f64::from(r.storage_pct)
    {
        add(
            "storage",
            format!("Speicher zu {} % belegt", p.round() as u64),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600;

    fn facts() -> Facts {
        Facts {
            now: 100 * H,
            last_ok_at: Some(99 * H),
            expected_since: Some(0),
            stored_bytes: Some(50),
            quota_bytes: Some(100),
            ..Default::default()
        }
    }

    fn codes(f: &Facts, r: &Rules) -> Vec<&'static str> {
        problems(f, r).into_iter().map(|p| p.code).collect()
    }

    #[test]
    fn healthy_has_no_problem() {
        assert!(codes(&facts(), &Rules::default()).is_empty());
        assert_eq!(facts().status(), "ok");
    }

    #[test]
    fn rules_fire_and_can_be_switched_off() {
        let mut f = facts();
        f.last_ok_at = Some(50 * H);
        f.last_backup_failed = true;
        f.stored_bytes = Some(85);
        f.test = true;
        let r = Rules::default();
        assert_eq!(
            codes(&f, &r),
            ["test", "no_backup", "backup_failed", "storage"]
        );
        assert_eq!(f.status(), "error");
        let off = Rules {
            no_backup: false,
            backup_failed: false,
            storage: false,
            ..Rules::default()
        };
        assert_eq!(codes(&f, &off), ["test"]);
        let lenient = Rules {
            no_backup_hours: 60,
            storage_pct: 90,
            ..Rules::default()
        };
        assert_eq!(codes(&f, &lenient), ["test", "backup_failed"]);
    }

    #[test]
    fn never_backed_up_counts_from_first_source() {
        let mut f = facts();
        f.last_ok_at = None;
        f.expected_since = Some(90 * H);
        assert!(codes(&f, &Rules::default()).is_empty());
        f.expected_since = Some(10 * H);
        assert_eq!(codes(&f, &Rules::default()), ["no_backup"]);
    }
}
