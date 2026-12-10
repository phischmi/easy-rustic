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

/// Kind of storage target entered in the UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetKind {
    /// WebDAV, e.g. Nextcloud, kDrive or a Hetzner Storage Box.
    Webdav,
    /// restic's rest-server, e.g. on a second NAS.
    Rest,
    /// SFTP with easy-rustic's own SSH key, e.g. a Hetzner Storage Box.
    Sftp,
    /// Last, as it is also what an unknown stored kind becomes.
    #[default]
    #[serde(other)]
    S3,
}

impl TargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::S3 => "s3",
            Self::Webdav => "webdav",
            Self::Rest => "rest",
            Self::Sftp => "sftp",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "s3" => Some(Self::S3),
            "webdav" => Some(Self::Webdav),
            "rest" => Some(Self::Rest),
            "sftp" => Some(Self::Sftp),
            _ => None,
        }
    }
}

/// The storage target entered in the UI. Keys and passwords are stored in
/// the database (see README) and never shown; the environment wins. The
/// fields of the kinds not chosen are kept, so switching back restores them.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageSettings {
    pub kind: TargetKind,
    /// `https://host[:port]`
    pub endpoint: String,
    pub bucket: String,
    /// Folder inside the bucket.
    pub path: String,
    pub region: String,
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
    /// `https://host[:port]/path` without credentials.
    pub webdav_url: String,
    pub webdav_user: String,
    pub webdav_password: Option<String>,
    /// `http(s)://host[:port]/path` without credentials.
    pub rest_url: String,
    pub rest_user: String,
    pub rest_password: Option<String>,
    /// `host` or `host:port`.
    pub sftp_host: String,
    pub sftp_user: String,
    /// Absolute folder on the server.
    pub sftp_path: String,
    pub password: Option<String>,
}

impl std::fmt::Debug for StorageSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let set = |v: &Option<String>| v.as_ref().map(|_| "***");
        f.debug_struct("StorageSettings")
            .field("kind", &self.kind)
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("path", &self.path)
            .field("region", &self.region)
            .field("access_key_id", &self.access_key_id)
            .field("secret_access_key", &set(&self.secret_access_key))
            .field("webdav_url", &self.webdav_url)
            .field("webdav_user", &self.webdav_user)
            .field("webdav_password", &set(&self.webdav_password))
            .field("rest_url", &self.rest_url)
            .field("rest_user", &self.rest_user)
            .field("rest_password", &set(&self.rest_password))
            .field("sftp_host", &self.sftp_host)
            .field("sftp_user", &self.sftp_user)
            .field("sftp_path", &self.sftp_path)
            .field("password", &set(&self.password))
            .finish()
    }
}

impl StorageSettings {
    /// The restic-style address of the chosen kind, once it is complete.
    /// For a REST server it carries the credentials.
    pub fn repository(&self) -> Option<String> {
        match self.kind {
            TargetKind::S3 => {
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
            TargetKind::Webdav => with_login(
                "webdav",
                &self.webdav_url,
                &self.webdav_user,
                self.webdav_password.as_deref(),
            ),
            TargetKind::Sftp => {
                if self.sftp_host.is_empty() || self.sftp_user.is_empty() {
                    return None;
                }
                Some(format!(
                    "sftp://{}@{}/{}",
                    url_encode(&self.sftp_user),
                    self.sftp_host,
                    self.sftp_path.trim_matches('/')
                ))
            }
            TargetKind::Rest => with_login(
                "rest",
                &self.rest_url,
                &self.rest_user,
                self.rest_password.as_deref(),
            ),
        }
    }
}

/// `prefix:scheme://user:password@host/path`, the login percent-encoded.
fn with_login(prefix: &str, url: &str, user: &str, password: Option<&str>) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let user = user.trim();
    Some(if user.is_empty() {
        format!("{prefix}:{scheme}://{rest}")
    } else {
        let pw = password.unwrap_or("");
        format!(
            "{prefix}:{scheme}://{}:{}@{rest}",
            url_encode(user),
            url_encode(pw)
        )
    })
}

/// Percent-encoding for the user-info part of a URL.
fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_of_each_kind() {
        let mut s = StorageSettings {
            endpoint: "https://s3.example.com".into(),
            bucket: "b".into(),
            path: "x".into(),
            webdav_url: "https://dav.example.com/remote.php/dav/files/u/backup".into(),
            webdav_user: "u".into(),
            webdav_password: Some("app pw".into()),
            rest_url: "https://nas:8000/repo".into(),
            ..Default::default()
        };
        assert_eq!(
            s.repository().as_deref(),
            Some("s3:https://s3.example.com/b/x")
        );
        s.kind = TargetKind::Webdav;
        assert_eq!(
            s.repository().as_deref(),
            Some("webdav:https://u:app%20pw@dav.example.com/remote.php/dav/files/u/backup")
        );
        s.kind = TargetKind::Sftp;
        assert_eq!(s.repository(), None);
        s.sftp_host = "u1.example.de:23".into();
        s.sftp_user = "u1".into();
        s.sftp_path = "/backups/nas/".into();
        assert_eq!(
            s.repository().as_deref(),
            Some("sftp://u1@u1.example.de:23/backups/nas")
        );
        s.kind = TargetKind::Rest;
        assert_eq!(
            s.repository().as_deref(),
            Some("rest:https://nas:8000/repo")
        );
        s.rest_user = "nas".into();
        s.rest_password = Some("p@ss:w/rd".into());
        assert_eq!(
            s.repository().as_deref(),
            Some("rest:https://nas:p%40ss%3Aw%2Frd@nas:8000/repo")
        );
    }

    #[test]
    fn unknown_kind_reads_as_s3() {
        let s: StorageSettings =
            serde_json::from_str(r#"{"kind":"local","endpoint":"https://h","bucket":"bb"}"#)
                .unwrap();
        assert_eq!(s.kind, TargetKind::S3);
    }

    #[test]
    fn old_settings_stay_s3() {
        let s: StorageSettings =
            serde_json::from_str(r#"{"endpoint":"https://h","bucket":"bb"}"#).unwrap();
        assert_eq!(s.kind, TargetKind::S3);
        assert_eq!(s.repository().as_deref(), Some("s3:https://h/bb"));
    }
}
