//! Configuration from environment variables. Secrets may also come from a
//! file named in `<VAR>_FILE` (Docker secrets).

use std::{env, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, anyhow, bail};

/// The product name. Everything else (UI title, ENV prefix, image name)
/// derives from the crate name in Cargo.toml.
pub const APP: &str = env!("CARGO_PKG_NAME");
/// Short key for Home Assistant entities and MQTT topics (`sensor.rustic_status`).
pub const HA_KEY: &str = "rustic";

/// Prefix of this app's own variables, e.g. `EASY_RUSTIC_`.
pub fn env_prefix() -> String {
    format!("{}_", APP.to_ascii_uppercase().replace('-', "_"))
}

/// A credential that never shows up in `Debug` output or logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    pub database_url: String,
    /// `Secure` on the session cookie: `Some(true)` for an `https://` public
    /// URL, `Some(false)` for `http://` (LAN without TLS), `None` (no public
    /// URL) decides per request from `X-Forwarded-Proto`.
    pub secure_cookies: Option<bool>,
    pub admin_password_hash: Secret,
    pub user_name: Option<String>,
    pub timezone: chrono_tz::Tz,
    pub log_json: bool,
    pub storage_quota_bytes: Option<u64>,
    /// Shown in the sidebar instead of the repository host.
    pub target_name: Option<String>,
    /// Folder backed up when no source exists yet (M1: the only source).
    pub default_source: Option<PathBuf>,
    /// The folder browser for sources stays inside this directory.
    pub sources_root: PathBuf,
    /// Where restored files go, one folder per restore.
    pub restore_dir: PathBuf,
    /// Address of the UI, linked from Home Assistant.
    pub public_url: Option<String>,
    /// Overrides the MQTT password stored in the UI.
    pub mqtt_password: Option<Secret>,
    pub cache_dir: PathBuf,
    /// Fixed host name for snapshots; the container's own changes on recreate.
    pub snapshot_host: String,
    /// Bandwidth limit in Mbit/s, kept in step with the settings.
    pub bandwidth_mbit: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Storage target values from the environment; each wins over the UI.
    pub env_target: EnvTarget,
    /// Docker API behind the socket proxy, for Postgres dumps.
    pub docker_host: Option<String>,
    /// Staging folder for the dumps; backed up by the "Datenbanken" source.
    pub dump_dir: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct EnvTarget {
    pub repository: Option<Secret>,
    pub password: Option<Secret>,
    pub s3: S3Config,
}

impl Config {
    /// The storage target: environment first, then the settings. `None`
    /// until repository and password are known.
    pub fn rustic(&self, stored: &crate::settings::StorageSettings) -> Option<RusticConfig> {
        let e = &self.env_target;
        let or = |env: &Option<Secret>, ui: &Option<String>| {
            env.clone()
                .or_else(|| ui.clone().filter(|v| !v.is_empty()).map(Secret))
        };
        Some(RusticConfig {
            cache_dir: self.cache_dir.clone(),
            host: self.snapshot_host.clone(),
            repository: e
                .repository
                .clone()
                .or_else(|| stored.repository().map(Secret))?,
            password: or(&e.password, &stored.password)?,
            s3: S3Config {
                access_key_id: or(&e.s3.access_key_id, &stored.access_key_id),
                secret_access_key: or(&e.s3.secret_access_key, &stored.secret_access_key),
                session_token: e.s3.session_token.clone(),
                region: e
                    .s3
                    .region
                    .clone()
                    .or_else(|| Some(stored.region.trim().to_string()).filter(|r| !r.is_empty())),
            },
            bandwidth_mbit: self.bandwidth_mbit.clone(),
        })
    }
}

impl Config {
    /// The second target, when it is switched on and complete. It opens with
    /// the main target's repository password; the environment does not
    /// apply to it.
    pub fn rustic_copy(&self, s: &crate::settings::Settings) -> Option<RusticConfig> {
        if !s.copy.enabled {
            return None;
        }
        let main = self.rustic(&s.storage)?;
        let t = &s.copy.target;
        let some = |v: &Option<String>| v.clone().filter(|v| !v.is_empty()).map(Secret);
        Some(RusticConfig {
            repository: Secret(t.repository()?),
            s3: S3Config {
                access_key_id: some(&t.access_key_id),
                secret_access_key: some(&t.secret_access_key),
                session_token: None,
                region: Some(t.region.trim().to_string()).filter(|r| !r.is_empty()),
            },
            ..main
        })
    }
}

#[derive(Debug, Clone)]
pub struct RusticConfig {
    pub cache_dir: PathBuf,
    /// Fixed host name for snapshots; the container's own changes on recreate.
    pub host: String,
    /// May contain credentials (`rest:https://user:pw@host/`).
    pub repository: Secret,
    pub password: Secret,
    pub s3: S3Config,
    /// Bandwidth limit to the storage target in Mbit/s, 0 for none. Set from
    /// the settings; shared, so a change applies to the next operation.
    pub bandwidth_mbit: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

/// Credentials and region for `s3:` repositories.
#[derive(Debug, Clone, Default)]
pub struct S3Config {
    pub access_key_id: Option<Secret>,
    pub secret_access_key: Option<Secret>,
    pub session_token: Option<Secret>,
    pub region: Option<String>,
}

fn var(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// `NAME`, or the contents of the file named in `NAME_FILE`.
fn var_or_file(name: &str) -> Result<Option<String>> {
    if let Some(v) = var(name) {
        return Ok(Some(v));
    }
    let Some(path) = var(&format!("{name}_FILE")) else {
        return Ok(None);
    };
    let s = std::fs::read_to_string(&path)
        .with_context(|| format!("{name}_FILE: cannot read {path}"))?;
    Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty()))
}

fn parse_var<T: std::str::FromStr>(name: &str, default: T) -> Result<T>
where
    T::Err: std::fmt::Display,
{
    match var(name) {
        None => Ok(default),
        Some(v) => v
            .parse::<T>()
            .map_err(|e| anyhow!("invalid value for {name}: {e}")),
    }
}

fn secret(name: &str) -> Result<Option<Secret>> {
    Ok(var_or_file(name)?.map(Secret))
}

/// Host part of the repository URL without credentials, for display;
/// `None` for a local folder.
pub fn repository_host(repo: &str) -> Option<String> {
    let rest = repo
        .split_once("://")
        .map(|(_, r)| r)
        .or_else(|| repo.strip_prefix("s3:"))
        .unwrap_or(repo);
    if repo.starts_with('/') || !repo.contains(':') {
        return None;
    }
    let host = rest.split('/').next().unwrap_or(rest);
    Some(host.rsplit('@').next().unwrap_or(host).to_string())
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let p = env_prefix();
        let v = |n: &str| var(&format!("{p}{n}"));
        let bind: SocketAddr = parse_var(&format!("{p}BIND"), "0.0.0.0:8080".parse()?)?;
        let data_dir = PathBuf::from(v("DATA_DIR").unwrap_or_else(|| "/data".into()));
        let database_url = v("DATABASE_URL").unwrap_or_else(|| {
            format!("sqlite://{}", data_dir.join(format!("{APP}.db")).display())
        });

        let hash_var = format!("{p}ADMIN_PASSWORD_HASH");
        let admin_password_hash = var_or_file(&hash_var)?.ok_or_else(|| {
            anyhow!(
                "{hash_var}_FILE (or {hash_var}) is not set. Create a hash with \
                 `docker run --rm -i ghcr.io/phischmi/{APP} hash-password` and store it as a Docker secret."
            )
        })?;
        if !admin_password_hash.starts_with("$argon2") {
            bail!("{hash_var} is not an argon2 hash (expected it to start with $argon2)");
        }

        let quota_gb: Option<f64> = v("STORAGE_QUOTA_GB")
            .map(|s| s.replace(',', ".").parse())
            .transpose()
            .map_err(|e| anyhow!("invalid value for {p}STORAGE_QUOTA_GB: {e}"))?;

        Ok(Self {
            bind,
            secure_cookies: v("PUBLIC_URL").map(|u| !u.starts_with("http://")),
            admin_password_hash: Secret(admin_password_hash),
            user_name: v("USER_NAME"),
            timezone: match v("TIMEZONE").or_else(|| var("TZ")) {
                None => chrono_tz::Europe::Berlin,
                Some(tz) => tz
                    .parse()
                    .map_err(|_| anyhow!("unknown time zone in {p}TIMEZONE: {tz}"))?,
            },
            log_json: v("LOG_FORMAT").as_deref() != Some("pretty"),
            storage_quota_bytes: quota_gb.filter(|g| *g > 0.0).map(|g| (g * 1e9) as u64),
            target_name: v("TARGET_NAME"),
            default_source: v("DEFAULT_SOURCE").map(PathBuf::from),
            sources_root: PathBuf::from(v("SOURCES_ROOT").unwrap_or_else(|| "/sources".into())),
            restore_dir: PathBuf::from(v("RESTORE_DIR").unwrap_or_else(|| "/restore".into())),
            public_url: v("PUBLIC_URL"),
            mqtt_password: secret(&format!("{p}MQTT_PASSWORD"))?,
            cache_dir: v("CACHE_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| data_dir.join("cache")),
            snapshot_host: v("HOSTNAME").unwrap_or_else(|| "nas".into()),
            bandwidth_mbit: Default::default(),
            env_target: EnvTarget {
                repository: secret("RUSTIC_REPOSITORY")?,
                password: secret("RUSTIC_PASSWORD")?,
                s3: S3Config {
                    access_key_id: secret("AWS_ACCESS_KEY_ID")?,
                    secret_access_key: secret("AWS_SECRET_ACCESS_KEY")?,
                    session_token: secret("AWS_SESSION_TOKEN")?,
                    region: var("AWS_DEFAULT_REGION").or_else(|| var("AWS_REGION")),
                },
            },
            docker_host: var("DOCKER_HOST").filter(|h| !h.trim().is_empty()),
            dump_dir: data_dir.join("dumps"),
            data_dir,
            database_url,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_wins_over_the_ui() {
        let mut cfg = Config {
            bind: "127.0.0.1:0".parse().unwrap(),
            data_dir: PathBuf::new(),
            database_url: String::new(),
            secure_cookies: None,
            admin_password_hash: Secret(String::new()),
            user_name: None,
            timezone: chrono_tz::Europe::Berlin,
            log_json: false,
            storage_quota_bytes: None,
            target_name: None,
            default_source: None,
            sources_root: PathBuf::new(),
            restore_dir: PathBuf::new(),
            public_url: None,
            mqtt_password: None,
            cache_dir: PathBuf::new(),
            snapshot_host: String::new(),
            bandwidth_mbit: Default::default(),
            env_target: EnvTarget::default(),
            docker_host: None,
            dump_dir: PathBuf::new(),
        };
        let mut ui = crate::settings::StorageSettings {
            endpoint: "https://s3.example.com".into(),
            bucket: "b".into(),
            access_key_id: Some("ui-key".into()),
            secret_access_key: Some("ui-secret".into()),
            ..Default::default()
        };
        assert!(cfg.rustic(&ui).is_none(), "no password yet");
        ui.password = Some("ui-password".into());
        let r = cfg.rustic(&ui).unwrap();
        assert_eq!(r.repository.0, "s3:https://s3.example.com/b");
        assert_eq!(r.s3.access_key_id.unwrap().0, "ui-key");
        cfg.env_target.password = Some(Secret("env-password".into()));
        cfg.env_target.s3.access_key_id = Some(Secret("env-key".into()));
        let r = cfg.rustic(&ui).unwrap();
        assert_eq!(r.password.0, "env-password");
        assert_eq!(r.s3.access_key_id.unwrap().0, "env-key");
        assert_eq!(r.s3.secret_access_key.unwrap().0, "ui-secret");
    }

    #[test]
    fn prefix_from_crate_name() {
        assert_eq!(env_prefix(), "EASY_RUSTIC_");
    }

    #[test]
    fn repository_host_hides_credentials() {
        assert_eq!(
            repository_host("s3:https://s3.swiss-backup04.infomaniak.com/bucket/x"),
            Some("s3.swiss-backup04.infomaniak.com".into())
        );
        assert_eq!(
            repository_host("rest:https://u:pw@nas:8000/repo"),
            Some("nas:8000".into())
        );
        assert_eq!(repository_host("/data/test-repo"), None);
        assert_eq!(
            repository_host("s3:minio:9000/bucket").as_deref(),
            Some("minio:9000")
        );
    }
}
