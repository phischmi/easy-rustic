//! Configuration from environment variables. Secrets may also come from a
//! file named in `<VAR>_FILE` (Docker secrets).

use std::{collections::BTreeMap, env, net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::{Context, Result, anyhow, bail};

/// The product name. Everything else (UI title, ENV prefix, image name)
/// derives from the crate name in Cargo.toml.
pub const APP: &str = env!("CARGO_PKG_NAME");
/// Short key for Home Assistant entities and MQTT topics (`sensor.restic_status`).
pub const HA_KEY: &str = "restic";

/// Prefix of this app's own variables, e.g. `EASY_RESTIC_`.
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
    /// `false` only when the public URL is plain http (local testing).
    pub secure_cookies: bool,
    pub admin_password_hash: Secret,
    pub user_name: Option<String>,
    pub timezone: chrono_tz::Tz,
    pub log_json: bool,
    pub storage_quota_bytes: Option<u64>,
    /// Shown in the sidebar; defaults to the repository host.
    pub target_name: String,
    /// Folder backed up when no source exists yet (M1: the only source).
    pub default_source: Option<PathBuf>,
    pub restic: ResticConfig,
    pub job_timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct ResticConfig {
    pub binary: PathBuf,
    pub cache_dir: PathBuf,
    /// Fixed host name for snapshots; the container's own changes on recreate.
    pub host: String,
    /// Environment for the restic process. Holds secrets.
    pub env: BTreeMap<String, Secret>,
    pub repository: String,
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

/// Variables passed on to restic. `*_FILE` forms are resolved here because
/// restic only knows `RESTIC_PASSWORD_FILE`, not the AWS ones.
const RESTIC_SECRETS: &[&str] = &[
    "RESTIC_REPOSITORY",
    "RESTIC_PASSWORD",
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
];

fn restic_env() -> Result<BTreeMap<String, Secret>> {
    let mut out = BTreeMap::new();
    for name in RESTIC_SECRETS {
        if let Some(v) = var_or_file(name)? {
            out.insert(name.to_string(), Secret(v));
        }
    }
    // Other restic and S3 settings (region, compression, ...) pass through.
    for (k, v) in env::vars() {
        let passthrough = (k.starts_with("RESTIC_") || k.starts_with("AWS_"))
            && !k.ends_with("_FILE")
            && !out.contains_key(&k);
        if passthrough {
            out.insert(k, Secret(v));
        }
    }
    Ok(out)
}

/// Host part of the repository URL without credentials, for display.
pub fn repository_host(repo: &str) -> String {
    let rest = repo
        .split_once("://")
        .map(|(_, r)| r)
        .or_else(|| repo.strip_prefix("s3:"))
        .unwrap_or(repo);
    if repo.starts_with('/') || !repo.contains(':') {
        return "Lokaler Ordner".into();
    }
    let host = rest.split('/').next().unwrap_or(rest);
    host.rsplit('@').next().unwrap_or(host).to_string()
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

        let restic_env = restic_env()?;
        let repository = restic_env
            .get("RESTIC_REPOSITORY")
            .map(|s| s.0.clone())
            .ok_or_else(|| anyhow!("RESTIC_REPOSITORY is not set"))?;
        if !restic_env.contains_key("RESTIC_PASSWORD") {
            bail!("RESTIC_PASSWORD_FILE (or RESTIC_PASSWORD) is not set");
        }

        let quota_gb: Option<f64> = v("STORAGE_QUOTA_GB")
            .map(|s| s.replace(',', ".").parse())
            .transpose()
            .map_err(|e| anyhow!("invalid value for {p}STORAGE_QUOTA_GB: {e}"))?;

        Ok(Self {
            bind,
            secure_cookies: !v("PUBLIC_URL").is_some_and(|u| u.starts_with("http://")),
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
            target_name: v("TARGET_NAME").unwrap_or_else(|| repository_host(&repository)),
            default_source: v("DEFAULT_SOURCE").map(PathBuf::from),
            restic: ResticConfig {
                binary: PathBuf::from(v("RESTIC_BINARY").unwrap_or_else(|| "restic".into())),
                cache_dir: v("CACHE_DIR")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| data_dir.join("cache")),
                host: v("HOSTNAME").unwrap_or_else(|| "nas".into()),
                env: restic_env,
                repository,
            },
            job_timeout: Duration::from_secs(
                parse_var(&format!("{p}JOB_TIMEOUT_HOURS"), 12u64)? * 3600,
            ),
            data_dir,
            database_url,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_from_crate_name() {
        assert_eq!(env_prefix(), "EASY_RESTIC_");
    }

    #[test]
    fn repository_host_hides_credentials() {
        assert_eq!(
            repository_host("s3:https://s3.swiss-backup04.infomaniak.com/bucket/x"),
            "s3.swiss-backup04.infomaniak.com"
        );
        assert_eq!(
            repository_host("rest:https://u:pw@nas:8000/repo"),
            "nas:8000"
        );
        assert_eq!(repository_host("/data/test-repo"), "Lokaler Ordner");
        assert_eq!(repository_host("s3:minio:9000/bucket"), "minio:9000");
    }
}
