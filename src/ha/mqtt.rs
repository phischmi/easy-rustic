//! MQTT client: announces the entities (Discovery), publishes retained states
//! and listens for the "start backup" button. A broker that is down never
//! blocks backups: this task only reads the app's state.

use std::time::{Duration, Instant};

use rumqttc::{
    AsyncClient, ConnectReturnCode, ConnectionError, Event, EventLoop, LastWill, MqttOptions,
    Packet, QoS,
};
use tokio_util::sync::CancellationToken;

use super::{Connection, Facts, MqttError, entities};
use crate::{app::AppState, config::APP, settings::Settings};

const PROGRESS_INTERVAL: Duration = Duration::from_secs(5);
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

pub async fn run(app: AppState, shutdown: CancellationToken) {
    let mut settings = app.settings.subscribe();
    loop {
        let s = settings.borrow_and_update().clone();
        if !s.mqtt.configured() {
            app.ha.set_connection(Connection::NotConfigured);
            tokio::select! {
                r = settings.changed() => if r.is_err() { return },
                _ = shutdown.cancelled() => return,
            }
            continue;
        }
        let password = app.settings.mqtt_password();
        session(&app, &s, password, &mut settings, &shutdown).await;
        if shutdown.is_cancelled() {
            return;
        }
    }
}

fn options(s: &Settings, password: Option<String>) -> MqttOptions {
    let id = format!("{APP}-{}", &crate::util::random_token(6)[..8]);
    let mut o = MqttOptions::new(id, s.mqtt.host.trim(), s.mqtt.port);
    o.set_keep_alive(Duration::from_secs(30));
    o.set_last_will(LastWill::new(
        entities::availability_topic(),
        "offline",
        QoS::AtLeastOnce,
        true,
    ));
    if !s.mqtt.username.is_empty() {
        o.set_credentials(s.mqtt.username.clone(), password.unwrap_or_default());
    }
    o
}

/// One connection with fixed settings. Returns when the MQTT settings change
/// or on shutdown.
async fn session(
    app: &AppState,
    s: &Settings,
    password: Option<String>,
    settings: &mut tokio::sync::watch::Receiver<Settings>,
    shutdown: &CancellationToken,
) {
    app.ha.set_connection(Connection::Connecting);
    let (client, mut events) = AsyncClient::new(options(s, password), 256);
    let mut live = app.queue.subscribe();
    let mut finished = live.borrow().finished;
    let mut last_progress = Instant::now() - PROGRESS_INTERVAL;
    let mut tick = tokio::time::interval(REFRESH_INTERVAL);
    let mut backoff = Duration::from_secs(1);
    let mut current = s.clone();
    let mut connected = false;

    loop {
        tokio::select! {
            ev = events.poll() => match ev {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    connected = true;
                    backoff = Duration::from_secs(1);
                    app.ha.set_connection(Connection::Connected);
                    tracing::info!(broker = %current.mqtt.host, "MQTT connected");
                    let _ = client.try_subscribe(entities::command_topic(), QoS::AtLeastOnce);
                    publish_discovery(&client, app, &current);
                    publish_states(&client, app, &current).await;
                }
                Ok(Event::Incoming(Packet::Publish(p))) if p.topic == entities::command_topic() => {
                    tracing::info!("backup requested from Home Assistant");
                    if let Err(e) = app.queue.backup_all().await {
                        tracing::error!(error = ?e, "queueing backup from Home Assistant");
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    connected = false;
                    let msg = describe(&e);
                    tracing::warn!(error = %e, "MQTT connection failed");
                    app.ha.set_connection(Connection::Failed(msg));
                    if wait_or_change(backoff, settings, &current, shutdown).await {
                        break;
                    }
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                }
            },
            r = live.changed() => {
                if r.is_err() { break; }
                let l = live.borrow_and_update().clone();
                if !connected { continue; }
                if l.finished != finished {
                    finished = l.finished;
                    publish_states(&client, app, &current).await;
                } else if last_progress.elapsed() >= PROGRESS_INTERVAL {
                    last_progress = Instant::now();
                    publish_progress(&client, app).await;
                }
            }
            _ = tick.tick() => if connected { publish_states(&client, app, &current).await },
            _ = app.ha.republish.notified() => if connected {
                publish_discovery(&client, app, &current);
                publish_states(&client, app, &current).await;
            },
            r = settings.changed() => {
                if r.is_err() { break; }
                let new = settings.borrow_and_update().clone();
                if new.mqtt != current.mqtt {
                    break;
                }
                if new.ha.disabled != current.ha.disabled || new.ha.lang != current.ha.lang {
                    current = new;
                    if connected { publish_discovery(&client, app, &current); }
                } else {
                    current = new;
                }
                if connected { publish_states(&client, app, &current).await; }
            }
            _ = shutdown.cancelled() => break,
        }
    }

    if connected {
        let _ = client.try_publish(
            entities::availability_topic(),
            QoS::AtLeastOnce,
            true,
            "offline",
        );
        let _ = client.try_disconnect();
        // Let the event loop send both before the client is dropped.
        let _ = tokio::time::timeout(Duration::from_secs(2), drain(&mut events)).await;
    }
}

async fn drain(events: &mut EventLoop) {
    while events.poll().await.is_ok() {}
}

/// Sleep with backoff; true when the session should end instead.
async fn wait_or_change(
    d: Duration,
    settings: &mut tokio::sync::watch::Receiver<Settings>,
    current: &Settings,
    shutdown: &CancellationToken,
) -> bool {
    let deadline = tokio::time::sleep(d);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return false,
            r = settings.changed() => {
                if r.is_err() || settings.borrow().mqtt != current.mqtt {
                    return true;
                }
            }
            _ = shutdown.cancelled() => return true,
        }
    }
}

fn describe(e: &ConnectionError) -> MqttError {
    match e {
        ConnectionError::ConnectionRefused(
            ConnectReturnCode::BadUserNamePassword | ConnectReturnCode::NotAuthorized,
        ) => MqttError::Credentials,
        ConnectionError::ConnectionRefused(code) => MqttError::Refused(format!("{code:?}")),
        ConnectionError::Io(io) => MqttError::Unreachable(io.to_string()),
        other => MqttError::Other(other.to_string()),
    }
}

fn mark_published(app: &AppState) {
    *app.ha.last_publish.lock().unwrap() = Some(crate::db::now());
}

fn publish_discovery(client: &AsyncClient, app: &AppState, s: &Settings) {
    let url = app.cfg.public_url.as_deref();
    for e in entities::ENTITIES {
        let payload = if s.ha.disabled.iter().any(|d| d == e.id) {
            String::new()
        } else {
            e.discovery(url, s.ha.lang.tr()).to_string()
        };
        let _ = client.try_publish(
            e.discovery_topic(&s.mqtt.discovery_prefix),
            QoS::AtLeastOnce,
            true,
            payload,
        );
    }
    let _ = client.try_publish(
        entities::availability_topic(),
        QoS::AtLeastOnce,
        true,
        "online",
    );
}

/// States and problem texts, in the Home Assistant language.
async fn publish_states(client: &AsyncClient, app: &AppState, s: &Settings) {
    s.ha.lang.scope(publish_states_now(client, app, s)).await;
}

async fn publish_states_now(client: &AsyncClient, app: &AppState, s: &Settings) {
    let facts = match Facts::collect(app).await {
        Ok(f) => f,
        Err(e) => {
            tracing::error!(error = ?e, "collecting state for Home Assistant");
            return;
        }
    };
    let reasons = super::problems(&facts, &s.ha.rules);
    for (topic, payload) in entities::states(&facts, &reasons) {
        let _ = client.try_publish(topic, QoS::AtLeastOnce, true, payload);
    }
    mark_published(app);
}

async fn publish_progress(client: &AsyncClient, app: &AppState) {
    let Ok(facts) = Facts::collect(app).await else {
        return;
    };
    let _ = client.try_publish(
        entities::topic("status"),
        QoS::AtLeastOnce,
        true,
        facts.status(),
    );
    let _ = client.try_publish(
        entities::topic("progress"),
        QoS::AtLeastOnce,
        true,
        entities::progress_payload(&facts),
    );
    mark_published(app);
}
