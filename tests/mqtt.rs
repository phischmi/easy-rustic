//! Home Assistant via MQTT against an embedded broker: the device announces
//! itself, a failing backup turns the problem sensor on, the button queues a
//! backup.

mod common;

use std::{collections::HashMap, time::Duration};

use easy_rustic::{
    db::{self, jobs, sources::Source},
    ha,
};
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn start_broker(port: u16) {
    let cfg: rumqttd::Config = serde_json::from_value(serde_json::json!({
        "id": 0,
        "router": {"max_connections": 100, "max_outgoing_packet_count": 200,
                   "max_segment_size": 1048576, "max_segment_count": 10},
        "v4": {"1": {"name": "v4", "listen": format!("127.0.0.1:{port}"),
                     "next_connection_delay_ms": 1,
                     "connections": {"connection_timeout_ms": 5000, "max_payload_size": 65536,
                                     "max_inflight_count": 100, "dynamic_filters": true}}}
    }))
    .unwrap();
    std::thread::spawn(move || rumqttd::Broker::new(cfg).start().unwrap());
}

/// Every message on `rustic/#` and `homeassistant/#`.
async fn listen(port: u16) -> (AsyncClient, mpsc::UnboundedReceiver<(String, String)>) {
    let (client, mut events) =
        AsyncClient::new(MqttOptions::new("observer", "127.0.0.1", port), 64);
    client
        .subscribe("rustic/#", QoS::AtLeastOnce)
        .await
        .unwrap();
    client
        .subscribe("homeassistant/#", QoS::AtLeastOnce)
        .await
        .unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            match events.poll().await {
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    let _ = tx.send((p.topic, String::from_utf8_lossy(&p.payload).into_owned()));
                }
                Ok(_) => {}
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    });
    (client, rx)
}

/// Wait until `topic` has `want` (or any value with `None`), keeping all seen.
async fn wait_for(
    rx: &mut mpsc::UnboundedReceiver<(String, String)>,
    seen: &mut HashMap<String, String>,
    topic: &str,
    want: Option<&str>,
) -> String {
    wait_until(rx, seen, topic, |v| want.is_none_or(|w| w == v)).await
}

async fn wait_until(
    rx: &mut mpsc::UnboundedReceiver<(String, String)>,
    seen: &mut HashMap<String, String>,
    topic: &str,
    ok: impl Fn(&str) -> bool,
) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(v) = seen.get(topic)
            && ok(v)
        {
            return v.clone();
        }
        let msg = tokio::time::timeout_at(deadline, rx.recv())
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {topic}; seen: {seen:?}"))
            .unwrap();
        seen.insert(msg.0, msg.1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn discovery_problem_and_button() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let rustic = common::rustic_config(repo.to_str().unwrap(), "pw", &dir.path().join("cache"));
    let state = common::state(dir.path(), rustic).await;
    let port = free_port();
    start_broker(port);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (observer, mut rx) = listen(port).await;
    let mut seen = HashMap::new();

    let shutdown = CancellationToken::new();
    tokio::spawn(state.queue.clone().run(shutdown.clone()));
    state
        .settings
        .update(|s| {
            s.mqtt.host = "127.0.0.1".into();
            s.mqtt.port = port;
        })
        .await
        .unwrap();
    let mqtt = tokio::spawn(ha::mqtt::run(state.clone(), shutdown.clone()));

    let config = wait_for(
        &mut rx,
        &mut seen,
        "homeassistant/binary_sensor/easy_rustic/problem/config",
        None,
    )
    .await;
    let config: serde_json::Value = serde_json::from_str(&config).unwrap();
    assert_eq!(config["default_entity_id"], "binary_sensor.rustic_problem");
    assert_eq!(config["device"]["name"], "easy-rustic");
    wait_for(&mut rx, &mut seen, "rustic/availability", Some("online")).await;
    wait_for(&mut rx, &mut seen, "rustic/problem", Some("OFF")).await;
    assert!(matches!(state.ha.connection(), ha::Connection::Connected));

    // A source whose folder is gone: the backup fails, the problem sensor turns on.
    db::sources::save(
        &state.db,
        &Source {
            name: "Weg".into(),
            path: dir.path().join("gibt-es-nicht").display().to_string(),
            enabled: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    state.queue.backup_all().await.unwrap();
    wait_for(&mut rx, &mut seen, "rustic/problem", Some("ON")).await;
    wait_until(&mut rx, &mut seen, "rustic/problem/attributes", |v| {
        v.contains("backup_failed")
    })
    .await;
    wait_for(&mut rx, &mut seen, "rustic/status", Some("error")).await;

    // Disabling an entity removes it from HA (empty retained config).
    state
        .settings
        .update(|s| s.ha.disabled.push("fortschritt".into()))
        .await
        .unwrap();
    wait_for(
        &mut rx,
        &mut seen,
        "homeassistant/sensor/easy_rustic/fortschritt/config",
        Some(""),
    )
    .await;

    // The button in HA queues a backup.
    let before = jobs::history(&state.db, 100).await.unwrap().len();
    observer
        .publish("rustic/backup/set", QoS::AtLeastOnce, false, "PRESS")
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while jobs::history(&state.db, 100).await.unwrap().len() == before {
        assert!(
            tokio::time::Instant::now() < deadline,
            "button press queued nothing"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), mqtt)
        .await
        .unwrap()
        .unwrap();
    wait_for(&mut rx, &mut seen, "rustic/availability", Some("offline")).await;
}

/// One source fails, a later one succeeds: still a problem.
#[tokio::test]
async fn failure_of_one_source_is_not_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let rustic = common::rustic_config("/nonexistent", "pw", dir.path());
    let s = common::state(dir.path(), rustic).await;
    let mut ids = vec![];
    for name in ["A", "B"] {
        ids.push(
            db::sources::save(
                &s.db,
                &Source {
                    name: name.into(),
                    path: "/x".into(),
                    enabled: true,
                    ..Default::default()
                },
            )
            .await
            .unwrap(),
        );
    }
    for (id, ok) in [(ids[0], false), (ids[1], true)] {
        jobs::enqueue(&s.db, jobs::KIND_BACKUP, Some(id), "x")
            .await
            .unwrap();
        let j = jobs::start_next(&s.db).await.unwrap().unwrap();
        if ok {
            let o = jobs::Outcome {
                snapshot_id: None,
                files_processed: None,
                bytes_processed: None,
                data_added: None,
            };
            jobs::finish_ok(&s.db, j.id, &o).await.unwrap();
        } else {
            jobs::finish_failed(&s.db, j.id, "kaputt", "")
                .await
                .unwrap();
        }
    }
    let f = ha::Facts::collect(&s).await.unwrap();
    assert!(f.last_backup_failed);
    assert_eq!(f.status(), "error");
}
