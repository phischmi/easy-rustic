use std::{io::Write, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use easy_rustic::{
    app::AppState,
    config::{APP, Config, env_prefix},
    db,
    engine::RusticEngine,
    ha,
    queue::Queue,
    scheduler,
    settings::SettingsStore,
    web,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use tracing::info;
use tracing_subscriber::{EnvFilter, fmt, prelude::*};

fn init_logging(json: bool) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info,sqlx=warn"));
    let registry = tracing_subscriber::registry().with(filter);
    if json {
        registry
            .with(
                fmt::layer()
                    .json()
                    .flatten_event(true)
                    .with_current_span(false),
            )
            .init();
    } else {
        registry.with(fmt::layer().compact()).init();
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        None | Some("serve") => serve().await,
        Some("healthcheck") => healthcheck().await,
        Some("hash-password") => hash_password(),
        Some("--version" | "-V" | "version") => {
            println!("{APP} {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(other) => {
            eprintln!(
                "unknown command {other:?}. Usage: {APP} [serve|healthcheck|hash-password|version]"
            );
            std::process::exit(2);
        }
    }
}

/// Reads a password from stdin and prints its argon2 hash.
fn hash_password() -> Result<()> {
    eprint!("Password for the web UI (at least 10 characters): ");
    std::io::stderr().flush()?;
    let mut pw = String::new();
    std::io::stdin().read_line(&mut pw)?;
    let pw = pw.trim_end_matches(['\r', '\n']);
    if pw.chars().count() < 10 {
        anyhow::bail!("The password is too short: it needs at least 10 characters.");
    }
    println!("{}", easy_rustic::auth::hash_password(pw)?);
    Ok(())
}

/// Docker HEALTHCHECK; the image has no curl.
async fn healthcheck() -> Result<()> {
    let port = std::env::var(format!("{}BIND", env_prefix()))
        .ok()
        .and_then(|b| b.rsplit(':').next().map(str::to_string))
        .unwrap_or_else(|| "8080".into());
    let check = async {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port.parse::<u16>()?)).await?;
        s.write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")
            .await?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await?;
        anyhow::Ok(buf)
    };
    let buf = tokio::time::timeout(Duration::from_secs(4), check)
        .await
        .context("health endpoint did not answer")??;
    let head = String::from_utf8_lossy(&buf[..buf.len().min(32)]).to_string();
    if head.contains(" 200 ") {
        Ok(())
    } else {
        anyhow::bail!("unhealthy: {head}")
    }
}

async fn serve() -> Result<()> {
    let cfg = Arc::new(Config::from_env()?);
    init_logging(cfg.log_json);
    info!(version = env!("CARGO_PKG_VERSION"), "starting {APP}");

    if !cfg.database_url.contains(":memory:") {
        std::fs::create_dir_all(&cfg.data_dir).ok();
    }
    std::fs::create_dir_all(&cfg.cache_dir).ok();
    web::fmt::set_timezone(cfg.timezone);
    let db = db::connect(&cfg.database_url).await?;
    if let Some(p) = &cfg.default_source {
        db::sources::ensure_default(&db, p).await?;
    }
    let docker = cfg
        .docker_host
        .as_deref()
        .and_then(easy_rustic::pg::Docker::new);
    if cfg.docker_host.is_some() && docker.is_none() {
        tracing::warn!(
            "DOCKER_HOST must be tcp://host:port (a socket proxy); databases are not backed up"
        );
    }
    if docker.is_some() {
        db::sources::ensure_databases(&db, &cfg.dump_dir).await?;
    }

    let settings = SettingsStore::load(db.clone(), cfg.mqtt_password.clone()).await?;
    let engine = Arc::new(RusticEngine::new(cfg.rustic(&settings.get().storage)));
    let dumps = easy_rustic::pg::Dumps {
        docker,
        dir: cfg.dump_dir.clone(),
        scratch: cfg.data_dir.join("restore-test"),
    };
    let copy_engine = Arc::new(RusticEngine::new(cfg.rustic_copy(&settings.get())));
    let queue = Queue::new(db.clone(), engine.clone(), cfg.storage_quota_bytes, dumps)
        .with_copy(copy_engine.clone());
    let state = AppState {
        db: db.clone(),
        cfg: cfg.clone(),
        queue: queue.clone(),
        login: Arc::default(),
        settings: settings.clone(),
        ha: Arc::default(),
    };
    let shutdown = CancellationToken::new();
    let mut rx = settings.subscribe();
    let (c, q) = (cfg.clone(), queue.clone());
    tokio::spawn(async move {
        let mut storage = rx.borrow().storage.clone();
        let mut copy = rx.borrow().copy.clone();
        loop {
            let s = rx.borrow_and_update().clone();
            c.bandwidth_mbit
                .store(s.bandwidth_mbit, std::sync::atomic::Ordering::Relaxed);
            // The copy opens with the main target's password: both changes count.
            let copy_changed = s.copy != copy || s.storage != storage;
            if s.storage != storage {
                info!("storage target changed");
                engine.configure(c.rustic(&s.storage));
                q.recheck().await;
                storage = s.storage.clone();
            }
            if copy_changed {
                info!(enabled = s.copy.enabled, "second copy changed");
                copy_engine.configure(c.rustic_copy(&s));
                copy = s.copy;
            }
            if rx.changed().await.is_err() {
                return;
            }
        }
    });
    let worker = tokio::spawn(queue.clone().run(shutdown.clone()));
    for plan in [
        scheduler::Plan::Backup,
        scheduler::Plan::Cleanup,
        scheduler::Plan::RestoreTest,
    ] {
        tokio::spawn(scheduler::run(
            plan,
            queue.clone(),
            settings.clone(),
            db.clone(),
            cfg.timezone,
            shutdown.clone(),
        ));
    }
    let mqtt = tokio::spawn(ha::mqtt::run(state.clone(), shutdown.clone()));

    let app = web::router(state);
    let listener = tokio::net::TcpListener::bind(cfg.bind)
        .await
        .with_context(|| format!("binding {}", cfg.bind))?;
    info!(addr = %cfg.bind, "listening");

    let sd = shutdown.clone();
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            info!("shutting down");
            sd.cancel();
        })
        .await?;
    shutdown.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(10), worker).await;
    let _ = tokio::time::timeout(Duration::from_secs(3), mqtt).await;
    info!("bye");
    // A running backup cannot be interrupted; its thread would keep the
    // runtime alive. The repository stays consistent when it simply stops.
    std::process::exit(0)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}
