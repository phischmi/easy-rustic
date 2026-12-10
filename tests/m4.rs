//! Milestone 4: Postgres dumps through a (fake) Docker API and the restore
//! test. The dump test needs a Postgres server and the client tools; it runs
//! when `EASY_RUSTIC_TEST_PG_HOST` is set (CI).

mod common;

use std::{path::Path, process::Command, time::Duration};

use axum::{Json, Router, routing::get};
use easy_rustic::{app::AppState, db, db::jobs, ha};
use serde_json::json;
use tokio_util::sync::CancellationToken;

/// Waits until a job of `kind` has finished and returns it.
async fn finished(s: &AppState, kind: &str) -> jobs::Job {
    tokio::time::timeout(Duration::from_secs(300), async {
        loop {
            if let Some(j) = jobs::last_done(&s.db, kind).await.unwrap() {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("job finishes in time")
}

fn start(s: &AppState) -> CancellationToken {
    let stop = CancellationToken::new();
    tokio::spawn(s.queue.clone().run(stop.clone()));
    stop
}

#[tokio::test]
async fn restore_test_reads_back_a_sample() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("daten");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    for i in 0..80 {
        std::fs::write(src.join(format!("sub/f{i}.txt")), format!("inhalt {i}")).unwrap();
    }
    let repo = tmp.path().join("repo").display().to_string();
    let s = common::state(
        tmp.path(),
        common::rustic_config(&repo, "pw", &tmp.path().join("cache")),
    )
    .await;
    db::sources::ensure_default(&s.db, &src).await.unwrap();
    let stop = start(&s);

    assert!(s.queue.enqueue(jobs::KIND_INIT, "init").await.unwrap());
    s.queue.backup_all().await.unwrap();
    finished(&s, jobs::KIND_BACKUP).await;
    assert!(s.queue.restore_test().await.unwrap());
    let job = finished(&s, jobs::KIND_RESTORE_TEST).await;
    stop.cancel();

    assert_eq!(job.status, "ok", "{:?} {:?}", job.error, job.stderr);
    assert!(jobs::text(job.result.as_deref().unwrap()).starts_with("50 "));
    assert!(
        !tmp.path().join("restore-test").exists(),
        "test folder is removed"
    );

    let facts = ha::Facts::collect(&s).await.unwrap();
    let states = ha::entities::states(&facts, &[]);
    let state = |t: &str| {
        states
            .iter()
            .find(|(k, _)| k.ends_with(t))
            .unwrap()
            .1
            .clone()
    };
    assert_eq!(state("/restore_test"), "passed");
    assert!(state("/restore_test/attributes").contains("tested_at\":\"20"));
}

/// A Docker API that knows one labelled Postgres container, reachable under
/// `host` (the container name is the host pg_dump connects to).
async fn fake_docker(host: &str, password: &str) -> String {
    let inspect = json!({
        "Name": format!("/{host}"),
        "Config": {
            "Env": [format!("POSTGRES_PASSWORD={password}"), "POSTGRES_USER=postgres", "POSTGRES_DB=app"],
            "Labels": {"rustic.pg.enable": "true"}
        },
        "NetworkSettings": {"Networks": {"db": {}}}
    });
    let app = Router::new()
        .route(
            "/containers/json",
            get(|| async { Json(json!([{"Id": "pg1"}])) }),
        )
        .route(
            "/containers/pg1/json",
            get(move || async move { Json(inspect) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("tcp://{addr}")
}

fn psql(host: &str, db: &str, sql: &str) -> String {
    let out = Command::new("psql")
        .args(["-h", host, "-U", "postgres", "-d", db, "-tAc", sql])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test]
async fn postgres_dump_restores_into_an_empty_database() {
    let Ok(host) = std::env::var("EASY_RUSTIC_TEST_PG_HOST") else {
        eprintln!("skipped: EASY_RUSTIC_TEST_PG_HOST not set");
        return;
    };
    let password = std::env::var("PGPASSWORD").expect("PGPASSWORD for the test server");
    psql(
        &host,
        "app",
        "DROP TABLE IF EXISTS notes; CREATE TABLE notes (t text); \
                        INSERT INTO notes VALUES ('a'), ('b'), ('c');",
    );

    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo").display().to_string();
    let rustic = common::rustic_config(&repo, "pw", &tmp.path().join("cache"));
    let docker = fake_docker(&host, &password).await;
    let s = common::state_with_docker(tmp.path(), rustic, &docker).await;
    db::sources::ensure_databases(&s.db, &s.cfg.dump_dir)
        .await
        .unwrap();
    let source = db::sources::all(&s.db).await.unwrap().pop().unwrap();
    assert!(source.is_postgres());
    let stop = start(&s);

    assert!(s.queue.enqueue(jobs::KIND_INIT, "init").await.unwrap());
    s.queue.backup_all().await.unwrap();
    let backup = finished(&s, jobs::KIND_BACKUP).await;
    assert_eq!(
        backup.status,
        "ok",
        "{:?}",
        backup.error.as_deref().map(jobs::text)
    );

    assert!(s.queue.restore_test().await.unwrap());
    let test = finished(&s, jobs::KIND_RESTORE_TEST).await;
    stop.cancel();
    assert_eq!(
        test.status,
        "ok",
        "{:?}",
        test.error.as_deref().map(jobs::text)
    );
    assert!(jobs::text(test.result.as_deref().unwrap()).contains("1 "));

    // Acceptance: the dump from the backup goes into an empty database.
    let engine = s.queue.engine();
    let snap = engine.snapshots().await.unwrap().pop().unwrap();
    let dump = format!("{}/{host}-app.dump", s.cfg.dump_dir.display());
    let out = tmp.path().join("out");
    let (tx, _rx) = tokio::sync::watch::channel(None);
    engine
        .restore(&snap.id, std::slice::from_ref(&dump), &out, &tx)
        .await
        .unwrap();
    let file = out.join(dump.trim_start_matches('/'));
    assert!(Path::new(&file).exists());

    psql(&host, "postgres", "DROP DATABASE IF EXISTS app_restored");
    psql(&host, "postgres", "CREATE DATABASE app_restored");
    let r = Command::new("pg_restore")
        .args([
            "-h",
            &host,
            "-U",
            "postgres",
            "-d",
            "app_restored",
            "--no-owner",
        ])
        .arg(&file)
        .output()
        .unwrap();
    // A newer pg_restore sets `transaction_timeout`, which servers before 17
    // don't know; that one error is harmless (see README).
    let err = String::from_utf8_lossy(&r.stderr);
    let real: Vec<&str> = err
        .lines()
        .filter(|l| l.starts_with("pg_restore: error:") && !l.contains("transaction_timeout"))
        .collect();
    assert!(real.is_empty(), "{err}");
    assert_eq!(
        psql(&host, "app_restored", "SELECT count(*) FROM notes"),
        "3"
    );
}
