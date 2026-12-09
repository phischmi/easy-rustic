#![allow(dead_code)]

use std::{collections::BTreeMap, path::Path, sync::Arc};

use easy_restic::{
    app::AppState,
    config::{Config, ResticConfig, Secret},
    db,
    engine::ResticCli,
    queue::Queue,
};

pub fn restic_available() -> bool {
    std::process::Command::new("restic")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn restic_config(repo: &str, password: &str, cache: &Path) -> ResticConfig {
    let mut env = BTreeMap::new();
    env.insert("RESTIC_REPOSITORY".into(), Secret(repo.into()));
    env.insert("RESTIC_PASSWORD".into(), Secret(password.into()));
    for k in ["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY"] {
        if let Ok(v) = std::env::var(k) {
            env.insert(k.into(), Secret(v));
        }
    }
    ResticConfig {
        binary: "restic".into(),
        cache_dir: cache.to_path_buf(),
        host: "test".into(),
        env,
        repository: repo.into(),
    }
}

pub const PASSWORD: &str = "lokal-testen-123";

pub async fn state(dir: &Path, restic: ResticConfig) -> AppState {
    let url = format!("sqlite://{}", dir.join("test.db").display());
    let db = db::connect(&url).await.unwrap();
    let cfg = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        data_dir: dir.to_path_buf(),
        database_url: url,
        secure_cookies: true,
        admin_password_hash: Secret(easy_restic::auth::hash_password(PASSWORD).unwrap()),
        user_name: None,
        timezone: chrono_tz::Europe::Berlin,
        log_json: false,
        storage_quota_bytes: Some(10_000_000_000),
        target_name: "Test".into(),
        default_source: None,
        restic: restic.clone(),
        job_timeout: std::time::Duration::from_secs(600),
    };
    let queue = Queue::new(
        db.clone(),
        Arc::new(ResticCli::new(restic)),
        cfg.job_timeout,
    );
    AppState {
        db,
        cfg: Arc::new(cfg),
        queue,
        login: Arc::default(),
    }
}
