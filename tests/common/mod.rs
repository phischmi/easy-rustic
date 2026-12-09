#![allow(dead_code)]

use std::{path::Path, sync::Arc};

use easy_rustic::{
    app::AppState,
    config::{Config, EnvTarget, RusticConfig, S3Config, Secret},
    db,
    engine::RusticEngine,
    queue::Queue,
    settings::SettingsStore,
};

/// restic is optional: when installed, tests check that it can read what
/// rustic wrote (the emergency restore path).
pub fn restic_available() -> bool {
    std::process::Command::new("restic")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn rustic_config(repo: &str, password: &str, cache: &Path) -> RusticConfig {
    let var = |k: &str| std::env::var(k).ok().map(Secret);
    RusticConfig {
        cache_dir: cache.to_path_buf(),
        host: "test".into(),
        repository: Secret(repo.into()),
        password: Secret(password.into()),
        s3: S3Config {
            access_key_id: var("AWS_ACCESS_KEY_ID"),
            secret_access_key: var("AWS_SECRET_ACCESS_KEY"),
            session_token: None,
            region: None,
        },
        bandwidth_mbit: Default::default(),
    }
}

pub const PASSWORD: &str = "lokal-testen-123";

pub async fn state(dir: &Path, rustic: RusticConfig) -> AppState {
    let engine = Arc::new(RusticEngine::new(Some(rustic.clone())));
    state_with(dir, rustic, engine, Some(10_000_000_000)).await
}

pub async fn state_with(
    dir: &Path,
    rustic: RusticConfig,
    engine: Arc<dyn easy_rustic::engine::BackupEngine>,
    quota: Option<u64>,
) -> AppState {
    let url = format!("sqlite://{}", dir.join("test.db").display());
    let db = db::connect(&url).await.unwrap();
    let cfg = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        data_dir: dir.to_path_buf(),
        database_url: url,
        secure_cookies: Some(true),
        admin_password_hash: Secret(easy_rustic::auth::hash_password(PASSWORD).unwrap()),
        user_name: None,
        timezone: chrono_tz::Europe::Berlin,
        log_json: false,
        storage_quota_bytes: quota,
        target_name: Some("Test".into()),
        default_source: None,
        sources_root: dir.to_path_buf(),
        restore_dir: dir.join("restore"),
        public_url: None,
        mqtt_password: None,
        cache_dir: rustic.cache_dir.clone(),
        snapshot_host: rustic.host.clone(),
        bandwidth_mbit: rustic.bandwidth_mbit.clone(),
        env_target: EnvTarget {
            repository: Some(rustic.repository.clone()),
            password: Some(rustic.password.clone()),
            s3: rustic.s3.clone(),
        },
    };
    let queue = Queue::new(db.clone(), engine, cfg.storage_quota_bytes);
    AppState {
        settings: SettingsStore::load(db.clone(), None).await.unwrap(),
        db,
        cfg: Arc::new(cfg),
        queue,
        login: Arc::default(),
        ha: Arc::default(),
    }
}

/// No storage target in the environment and none set up yet.
pub async fn unconfigured(dir: &Path) -> AppState {
    let rustic = rustic_config("/nonexistent", "x", dir);
    let engine = Arc::new(RusticEngine::new(None));
    let mut s = state_with(dir, rustic, engine, None).await;
    let mut cfg = (*s.cfg).clone();
    cfg.env_target = EnvTarget::default();
    cfg.target_name = None;
    s.cfg = Arc::new(cfg);
    s.queue.recheck().await;
    s
}
