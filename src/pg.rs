//! Postgres dumps. Databases are found by Docker labels through a read-only
//! socket proxy; `pg_dump` runs from this container over the network, so it
//! must share a Docker network with each database.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;

use crate::i18n::Msg;

const LABEL: &str = "rustic.pg.";

#[derive(Clone, PartialEq)]
pub struct Database {
    pub container: String,
    pub database: String,
    pub user: String,
    pub password: Option<String>,
    pub port: u16,
    pub networks: Vec<String>,
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database")
            .field("container", &self.container)
            .field("database", &self.database)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("port", &self.port)
            .finish()
    }
}

impl Database {
    /// `container/database`, as shown in the UI.
    pub fn label(&self) -> String {
        format!("{}/{}", self.container, self.database)
    }

    pub fn file_name(&self) -> String {
        let clean = |s: &str| {
            s.chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>()
        };
        format!("{}-{}.dump", clean(&self.container), clean(&self.database))
    }
}

/// Where dumps are made and how databases are found.
#[derive(Clone, Default)]
pub struct Dumps {
    /// None without `DOCKER_HOST`.
    pub docker: Option<Docker>,
    pub dir: PathBuf,
    /// Temporary folder of the restore test, emptied afterwards.
    pub scratch: PathBuf,
}

/// Read-only client for the Docker API behind the socket proxy.
#[derive(Clone)]
pub struct Docker {
    base: String,
    http: reqwest::Client,
}

impl Docker {
    /// From `DOCKER_HOST` (`tcp://docker-proxy:2375`); a Unix socket is not
    /// supported on purpose (see README: socket proxy).
    pub fn new(host: &str) -> Option<Self> {
        let host = host.trim().trim_end_matches('/');
        let base = match host.split_once("://") {
            Some(("tcp" | "http", rest)) => format!("http://{rest}"),
            Some(("https", rest)) => format!("https://{rest}"),
            _ => return None,
        };
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .ok()?;
        Some(Self { base, http })
    }

    async fn get(&self, path: &str) -> Result<Value, Msg> {
        let fail = |e: String| Msg::DockerFailed { error: e };
        let resp = self
            .http
            .get(format!("{}{path}", self.base))
            .send()
            .await
            .map_err(|e| fail(format!("{e:#}")))?;
        let status = resp.status();
        let body = resp.bytes().await.map_err(|e| fail(format!("{e:#}")))?;
        if !status.is_success() {
            return Err(fail(format!("HTTP {status}")));
        }
        serde_json::from_slice(&body).map_err(|e| fail(e.to_string()))
    }

    /// The networks of this container, to tell which databases it can reach.
    pub async fn own_networks(&self) -> Option<Vec<String>> {
        let id = std::fs::read_to_string("/etc/hostname").ok()?;
        let v = self
            .get(&format!("/containers/{}/json", id.trim()))
            .await
            .ok()?;
        Some(
            v["NetworkSettings"]["Networks"]
                .as_object()?
                .keys()
                .cloned()
                .collect(),
        )
    }

    /// All databases of containers labelled `rustic.pg.enable=true`.
    pub async fn databases(&self) -> Result<Vec<Database>, Msg> {
        let list = self
            .get("/containers/json?filters=%7B%22label%22%3A%5B%22rustic.pg.enable%3Dtrue%22%5D%7D")
            .await?;
        let mut out = Vec::new();
        for c in list.as_array().into_iter().flatten() {
            let Some(id) = c["Id"].as_str() else { continue };
            let inspect = self.get(&format!("/containers/{id}/json")).await?;
            out.extend(from_inspect(&inspect));
        }
        out.sort_by_key(Database::label);
        Ok(out)
    }
}

/// The databases of one container, from `docker inspect`. User, password
/// and database name default to the official image's variables.
pub fn from_inspect(v: &Value) -> Vec<Database> {
    let label = |k: &str| {
        v["Config"]["Labels"][format!("{LABEL}{k}")]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let env: BTreeMap<&str, &str> = v["Config"]["Env"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e.as_str()?.split_once('='))
        .collect();
    let container = v["Name"]
        .as_str()
        .unwrap_or_default()
        .trim_start_matches('/');
    let user = label("user")
        .or_else(|| env.get("POSTGRES_USER").map(|s| s.to_string()))
        .unwrap_or_else(|| "postgres".into());
    let password_var = label("password_env").unwrap_or_else(|| "POSTGRES_PASSWORD".into());
    let password = env.get(password_var.as_str()).map(|s| s.to_string());
    let port = label("port").and_then(|p| p.parse().ok()).unwrap_or(5432);
    let networks: Vec<String> = v["NetworkSettings"]["Networks"]
        .as_object()
        .map(|n| n.keys().cloned().collect())
        .unwrap_or_default();
    let names = label("database")
        .or_else(|| env.get("POSTGRES_DB").map(|s| s.to_string()))
        .unwrap_or_else(|| user.clone());
    names
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|database| Database {
            container: container.to_string(),
            database: database.to_string(),
            user: user.clone(),
            password: password.clone(),
            port,
            networks: networks.clone(),
        })
        .collect()
}

/// Dumps one database into `dir` in pg_dump's custom format. The password
/// goes to pg_dump through the environment, never on the command line.
pub async fn dump(db: &Database, dir: &Path) -> Result<PathBuf, Msg> {
    let path = dir.join(db.file_name());
    let part = dir.join(format!("{}.part", db.file_name()));
    let mut cmd = tokio::process::Command::new("pg_dump");
    cmd.args(["--format=custom", "--no-password", "--host"])
        .arg(&db.container)
        .arg("--port")
        .arg(db.port.to_string())
        .arg("--username")
        .arg(&db.user)
        .arg("--dbname")
        .arg(&db.database)
        .arg("--file")
        .arg(&part)
        .env("PGCONNECT_TIMEOUT", "15")
        .kill_on_drop(true);
    match &db.password {
        Some(p) => cmd.env("PGPASSWORD", p),
        None => cmd.env_remove("PGPASSWORD"),
    };
    let failed = |error: String| Msg::DumpFailed {
        database: db.label(),
        error,
    };
    let out = cmd.output().await.map_err(|e| failed(e.to_string()))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&part);
        let err = String::from_utf8_lossy(&out.stderr);
        if let Some((server, client)) = version_mismatch(&err) {
            return Err(Msg::DumpClientTooOld {
                database: db.label(),
                server,
                client,
            });
        }
        return Err(failed(err.trim().lines().last().unwrap_or("").to_string()));
    }
    std::fs::rename(&part, &path).map_err(|e| failed(e.to_string()))?;
    Ok(path)
}

/// Reads pg_dump's refusal to dump a newer server, e.g.
/// `pg_dump: detail: server version: 19.0 (Debian 19.0-1.pgdg12+1); pg_dump version: 18.7`,
/// and returns the server and client versions.
fn version_mismatch(stderr: &str) -> Option<(String, String)> {
    if !stderr.contains("server version mismatch") {
        return None;
    }
    let line = stderr.lines().find(|l| l.contains("server version:"))?;
    let (_, rest) = line.split_once("server version:")?;
    let (server, client) = rest.split_once("; pg_dump version:")?;
    let server = server.split_whitespace().next()?.to_string();
    let client = client.split_whitespace().next()?.to_string();
    Some((server, client))
}

/// Checks that a dump can be read back (`pg_restore --list`).
pub async fn readable(file: &Path) -> Result<(), String> {
    let out = tokio::process::Command::new("pg_restore")
        .arg("--list")
        .arg(file)
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_a_server_newer_than_pg_dump() {
        let err = "pg_dump: error: aborting because of server version mismatch\n\
                   pg_dump: detail: server version: 19.0 (Debian 19.0-1.pgdg12+1); pg_dump version: 18.7\n";
        assert_eq!(
            version_mismatch(err),
            Some(("19.0".to_string(), "18.7".to_string()))
        );
        assert_eq!(
            version_mismatch("pg_dump: error: connection to server failed"),
            None
        );
    }

    #[test]
    fn reads_the_official_image_variables() {
        let v = serde_json::json!({
            "Name": "/immich_postgres",
            "Config": {
                "Env": ["POSTGRES_PASSWORD=secret", "POSTGRES_USER=immich", "POSTGRES_DB=immich", "PATH=/usr/bin"],
                "Labels": {"rustic.pg.enable": "true"}
            },
            "NetworkSettings": {"Networks": {"immich-app_default": {}}}
        });
        let dbs = from_inspect(&v);
        assert_eq!(dbs.len(), 1);
        let d = &dbs[0];
        assert_eq!(
            (d.container.as_str(), d.database.as_str(), d.user.as_str()),
            ("immich_postgres", "immich", "immich")
        );
        assert_eq!(d.password.as_deref(), Some("secret"));
        assert_eq!(d.port, 5432);
        assert_eq!(d.networks, ["immich-app_default"]);
        assert!(!format!("{d:?}").contains("secret"));
    }

    #[test]
    fn labels_override_the_defaults() {
        let v = serde_json::json!({
            "Name": "/db",
            "Config": {
                "Env": ["DB_PASS=x"],
                "Labels": {"rustic.pg.enable": "true", "rustic.pg.database": "a, b",
                           "rustic.pg.user": "admin", "rustic.pg.password_env": "DB_PASS", "rustic.pg.port": "5433"}
            }
        });
        let dbs = from_inspect(&v);
        assert_eq!(
            dbs.iter().map(|d| d.database.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(
            dbs.iter()
                .all(|d| d.user == "admin" && d.password.as_deref() == Some("x") && d.port == 5433)
        );
        assert_eq!(dbs[0].file_name(), "db-a.dump");
    }

    #[test]
    fn docker_host_must_be_tcp() {
        assert_eq!(
            Docker::new("tcp://docker-proxy:2375").unwrap().base,
            "http://docker-proxy:2375"
        );
        assert!(Docker::new("unix:///var/run/docker.sock").is_none());
    }
}
