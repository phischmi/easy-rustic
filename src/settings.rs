//! Settings edited in the UI. Kept in memory behind a watch channel so the
//! scheduler and the MQTT client react to changes right away.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{config::Secret, db, engine::Retention};

pub const KEY: &str = "app";
pub const DEFAULT_SCHEDULE: &str = "0 2 * * *";
/// System clutter of macOS and Windows.
pub const DEFAULT_EXCLUDES: [&str; 3] = [".DS_Store", "._*", "Thumbs.db"];
/// Sundays 04:00.
pub const DEFAULT_CLEANUP_SCHEDULE: &str = "0 4 * * 0";
/// First day of the month, 05:00.
pub const DEFAULT_RESTORE_TEST_SCHEDULE: &str = "0 5 1 * *";

/// The three presets on the retention page (lean, balanced, thorough);
/// the middle one is the default. Their names are in the text table.
pub const PRESETS: [Retention; 3] = [
    Retention {
        daily: 7,
        weekly: 0,
        monthly: 6,
        yearly: 0,
    },
    Retention {
        daily: 14,
        weekly: 8,
        monthly: 12,
        yearly: 0,
    },
    Retention {
        daily: 30,
        weekly: 26,
        monthly: 24,
        yearly: 5,
    },
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mqtt: MqttSettings,
    /// Not part of the configuration export.
    pub storage: StorageSettings,
    /// Cron expression for the automatic backup of all sources.
    pub schedule: String,
    /// Paths shown as "not backed up" unless a source covers them.
    pub gap_paths: Vec<String>,
    /// Exclude patterns for every source, before the source's own.
    pub global_excludes: Vec<String>,
    /// Limit to the storage target in Mbit/s, 0 for none.
    pub bandwidth_mbit: u32,
    pub ha: HaSettings,
    pub retention: Retention,
    /// Cron expression for forget, prune and check.
    pub cleanup_schedule: String,
    /// Storage limit: delete the oldest states when the quota runs full.
    pub storage_limit: bool,
    /// Cron expression for the restore test; empty turns it off.
    pub restore_test_schedule: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mqtt: MqttSettings::default(),
            storage: StorageSettings::default(),
            schedule: DEFAULT_SCHEDULE.into(),
            gap_paths: Vec::new(),
            global_excludes: DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
            bandwidth_mbit: 0,
            ha: HaSettings::default(),
            retention: PRESETS[1],
            cleanup_schedule: DEFAULT_CLEANUP_SCHEDULE.into(),
            storage_limit: true,
            restore_test_schedule: DEFAULT_RESTORE_TEST_SCHEDULE.into(),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MqttSettings {
    pub host: String,
    pub port: u16,
    pub username: String,
    /// Stored in the database (see README); never shown in the UI.
    pub password: Option<String>,
    pub discovery_prefix: String,
}

impl std::fmt::Debug for MqttSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MqttSettings")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "***"))
            .finish()
    }
}

impl Default for MqttSettings {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 1883,
            username: String::new(),
            password: None,
            discovery_prefix: "homeassistant".into(),
        }
    }
}

/// The S3 storage target entered in the UI. Keys and password are stored in
/// the database (see README) and never shown; the environment wins.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageSettings {
    /// `https://host[:port]`
    pub endpoint: String,
    pub bucket: String,
    /// Folder inside the bucket.
    pub path: String,
    pub region: String,
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
    pub password: Option<String>,
}

impl std::fmt::Debug for StorageSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let set = |v: &Option<String>| v.as_ref().map(|_| "***");
        f.debug_struct("StorageSettings")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("path", &self.path)
            .field("region", &self.region)
            .field("access_key_id", &self.access_key_id)
            .field("secret_access_key", &set(&self.secret_access_key))
            .field("password", &set(&self.password))
            .finish()
    }
}

impl StorageSettings {
    /// The restic-style address, once endpoint and bucket are known.
    pub fn repository(&self) -> Option<String> {
        if self.endpoint.is_empty() || self.bucket.is_empty() {
            return None;
        }
        let path = self.path.trim_matches('/');
        Some(if path.is_empty() {
            format!("s3:{}/{}", self.endpoint, self.bucket)
        } else {
            format!("s3:{}/{}/{path}", self.endpoint, self.bucket)
        })
    }
}

impl MqttSettings {
    pub fn configured(&self) -> bool {
        !self.host.trim().is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HaSettings {
    /// Object ids of entities switched off in the UI.
    pub disabled: Vec<String>,
    pub rules: Rules,
    /// Language of entity names and problem texts in Home Assistant.
    pub lang: crate::i18n::Lang,
}

/// When `binary_sensor.<key>_problem` turns on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub no_backup: bool,
    pub no_backup_hours: u32,
    pub backup_failed: bool,
    pub storage: bool,
    pub storage_pct: u8,
    pub restore_test_failed: bool,
    pub prune_overdue: bool,
    pub prune_days: u32,
    pub rollover_triggered: bool,
    pub rollover_blocked: bool,
    pub quota_too_small: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            no_backup: true,
            no_backup_hours: 36,
            backup_failed: true,
            storage: true,
            storage_pct: 80,
            restore_test_failed: true,
            prune_overdue: true,
            prune_days: 14,
            rollover_triggered: false,
            rollover_blocked: true,
            quota_too_small: true,
        }
    }
}

/// Shared, live settings.
#[derive(Clone)]
pub struct SettingsStore {
    db: db::Db,
    tx: watch::Sender<Settings>,
    /// From EASY_RUSTIC_MQTT_PASSWORD(_FILE); wins over the stored one.
    env_mqtt_password: Option<Secret>,
}

impl SettingsStore {
    pub async fn load(db: db::Db, env_mqtt_password: Option<Secret>) -> Result<Self> {
        let s: Settings = db::settings::load(&db, KEY).await?;
        Ok(Self {
            db,
            tx: watch::Sender::new(s),
            env_mqtt_password,
        })
    }

    pub fn get(&self) -> Settings {
        self.tx.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Settings> {
        self.tx.subscribe()
    }

    pub async fn update(&self, f: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut s = self.get();
        f(&mut s);
        db::settings::store(&self.db, KEY, &s).await?;
        self.tx.send_replace(s);
        Ok(())
    }

    pub fn mqtt_password(&self) -> Option<String> {
        self.env_mqtt_password
            .as_ref()
            .map(|s| s.0.clone())
            .or_else(|| self.tx.borrow().mqtt.password.clone())
    }

    pub fn mqtt_password_from_env(&self) -> bool {
        self.env_mqtt_password.is_some()
    }
}
