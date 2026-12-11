//! Milestone 3 acceptance: restore through the UI, configuration round trip,
//! and the storage limit (with a fake engine, so states can be weeks old).

mod common;

use std::{
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::Result;
use async_trait::async_trait;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use easy_rustic::{
    app::AppState,
    db::{self, jobs, sources::Source},
    engine::{
        BackupEngine, BackupSource, BackupSummary, Entry, ProgressTx, RepoState, RepoStats,
        RestoreSummary, Retention, Snapshot,
    },
    ha, rollover,
};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const DAY: i64 = 86_400;

// ---------------------------------------------------------------------------
// helpers

fn form(uri: &str, body: &str, cookie: Option<&str>) -> Request<Body> {
    let mut r = Request::post(uri)
        // These tests check the German texts; English is the default.
        .header(header::ACCEPT_LANGUAGE, "de")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("sec-fetch-site", "same-origin");
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    r.body(Body::from(body.to_string())).unwrap()
}

fn get(uri: &str, cookie: &str) -> Request<Body> {
    Request::get(uri)
        .header(header::ACCEPT_LANGUAGE, "de")
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap()
}

async fn login(app: &axum::Router) -> String {
    let resp = app
        .clone()
        .oneshot(form(
            "/login",
            &format!("password={}", common::PASSWORD),
            None,
        ))
        .await
        .unwrap();
    let c = resp.headers()[header::SET_COOKIE].to_str().unwrap();
    c.split(';').next().unwrap().to_string()
}

async fn text(resp: axum::response::Response) -> String {
    let b = axum::body::to_bytes(resp.into_body(), 1 << 24)
        .await
        .unwrap();
    String::from_utf8_lossy(&b).to_string()
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn wait_idle(s: &AppState) {
    let start = Instant::now();
    loop {
        let busy: i64 =
            sqlx::query_scalar("SELECT count(*) FROM jobs WHERE status IN ('queued', 'running')")
                .fetch_one(&s.db)
                .await
                .unwrap();
        if busy == 0 {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "jobs still busy");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn add_source(s: &AppState, name: &str, path: &Path) {
    db::sources::save(
        &s.db,
        &Source {
            id: 0,
            name: name.into(),
            path: path.display().to_string(),
            description: String::new(),
            excludes: String::new(),
            enabled: true,
            snapshot_mode: false,
            subpath: String::new(),
            kind: String::new(),
        },
    )
    .await
    .unwrap();
}

// ---------------------------------------------------------------------------
// Restore a deleted file through the UI

#[tokio::test(flavor = "multi_thread")]
async fn restore_a_deleted_file_through_the_ui() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let rustic = common::rustic_config(repo.to_str().unwrap(), "pw", &dir.path().join("cache"));
    let state = common::state(dir.path(), rustic).await;
    let shutdown = CancellationToken::new();
    tokio::spawn(state.queue.clone().run(shutdown.clone()));

    let data = dir.path().join("Dokumente");
    std::fs::create_dir_all(data.join("Steuer")).unwrap();
    let file = data.join("Steuer").join("Rechnung 2026.pdf");
    std::fs::write(&file, b"Rechnung").unwrap();
    std::fs::write(data.join("andere.txt"), b"x").unwrap();
    add_source(&state, "Dokumente", &data).await;
    state
        .queue
        .enqueue(jobs::KIND_INIT, "Speicherziel")
        .await
        .unwrap();
    wait_idle(&state).await;
    state.queue.backup_all().await.unwrap();
    wait_idle(&state).await;
    std::fs::remove_file(&file).unwrap();

    let app = easy_rustic::web::router(state.clone());
    let c = login(&app).await;
    let started = Instant::now();
    let page = text(app.clone().oneshot(get("/restore", &c)).await.unwrap()).await;
    assert!(page.contains("Dokumente"), "{page}");
    let at = page
        .split("at=")
        .nth(1)
        .unwrap()
        .split(['&', '"'])
        .next()
        .unwrap()
        .to_string();

    // Search; the file list is built on first use.
    let url = format!("/restore/list?at={at}&path=&q=rechnung");
    let list = loop {
        let l = text(app.clone().oneshot(get(&url, &c)).await.unwrap()).await;
        if !l.contains("wird geladen") {
            break l;
        }
        assert!(started.elapsed() < Duration::from_secs(30));
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let value = list
        .split("name=\"selected\" value=\"")
        .nth(1)
        .expect("search finds the file")
        .split('"')
        .next()
        .unwrap()
        .replace("&#x20;", " ");
    assert!(value.ends_with("Rechnung 2026.pdf"), "{value}");
    assert!(!list.contains("andere.txt"));

    // Download the file directly.
    let (snap, path) = value.split_once(':').unwrap();
    let dl = app
        .clone()
        .oneshot(get(
            &format!("/restore/download?snap={snap}&path={}", enc(path)),
            &c,
        ))
        .await
        .unwrap();
    assert_eq!(dl.status(), StatusCode::OK);
    assert_eq!(text(dl).await, "Rechnung");

    // Restore it into its own folder.
    let resp = app
        .clone()
        .oneshot(form(
            "/restore",
            &format!("at={at}&path=&selected={}", enc(&value)),
            Some(&c),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    wait_idle(&state).await;
    let restored: Vec<_> = walk(&dir.path().join("restore"))
        .into_iter()
        .filter(|p| p.ends_with("Rechnung 2026.pdf"))
        .collect();
    assert_eq!(restored.len(), 1);
    assert_eq!(std::fs::read(&restored[0]).unwrap(), b"Rechnung");
    assert!(!file.exists(), "the original place stays untouched");
    assert!(started.elapsed() < Duration::from_secs(60));
    let last = jobs::recent(&state.db, jobs::KIND_RESTORE, 1)
        .await
        .unwrap();
    assert_eq!(last[0].status, "ok");
    shutdown.cancel();
}

fn walk(p: &Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Configuration export and import

#[tokio::test]
async fn configuration_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let rustic = common::rustic_config("/nonexistent", "x", dir.path());
    let state = common::state(dir.path(), rustic).await;
    let fotos = dir.path().join("Fotos");
    let alt = dir.path().join("Alt");
    std::fs::create_dir(&fotos).unwrap();
    std::fs::create_dir(&alt).unwrap();
    add_source(&state, "Fotos", &fotos).await;
    add_source(&state, "Alt", &alt).await;
    state
        .settings
        .update(|s| {
            s.mqtt.host = "broker".into();
            s.mqtt.password = Some("geheim".into());
        })
        .await
        .unwrap();
    let app = easy_rustic::web::router(state.clone());
    let c = login(&app).await;

    let exported = text(
        app.clone()
            .oneshot(get("/settings/export", &c))
            .await
            .unwrap(),
    )
    .await;
    assert!(exported.contains("name = \"Fotos\""));
    assert!(!exported.contains("geheim") && !exported.contains("broker"));

    // Change it: drop "Alt", keep Fotos with a new exclude, Sparsam, limit off.
    let changed = exported
        .replace("storage_limit = true", "storage_limit = false")
        .replace("daily = 14", "daily = 7")
        .replacen("excludes = []", "excludes = [\"*.tmp\"]", 1);
    let alt_block = changed.find("name = \"Alt\"").unwrap();
    let start = changed[..alt_block].rfind("[[sources]]").unwrap();
    let end = changed[alt_block..]
        .find("[[sources]]")
        .map_or(changed.len(), |i| alt_block + i);
    let changed = format!("{}{}", &changed[..start], &changed[end..]);

    let boundary = "XyZ";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"c.toml\"\r\n\
         Content-Type: text/plain\r\n\r\n{changed}\r\n--{boundary}--\r\n"
    );
    let preview = app
        .clone()
        .oneshot(
            Request::post("/settings/import")
                .header(header::ACCEPT_LANGUAGE, "de")
                .header(header::COOKIE, &c)
                .header("sec-fetch-site", "same-origin")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let preview = text(preview).await;
    assert!(
        preview.contains("wird entfernt") && preview.contains("Alles ersetzen"),
        "{preview}"
    );
    // Nothing changed yet.
    assert_eq!(db::sources::all(&state.db).await.unwrap().len(), 2);

    let resp = app
        .clone()
        .oneshot(form(
            "/settings/import/apply",
            &format!("toml={}", enc(&changed)),
            Some(&c),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let sources = db::sources::all(&state.db).await.unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].excludes, "*.tmp");
    let s = state.settings.get();
    assert_eq!(s.retention.daily, 7);
    assert!(!s.storage_limit);
    assert_eq!(s.mqtt.host, "broker", "MQTT stays as it was");

    // Outside the mounted root: refused.
    let bad = changed.replace(&fotos.display().to_string(), "/etc");
    let resp = app
        .clone()
        .oneshot(form(
            "/settings/import/apply",
            &format!("toml={}", enc(&bad)),
            Some(&c),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        db::sources::all(&state.db).await.unwrap()[0].path,
        fotos.display().to_string()
    );
}

// ---------------------------------------------------------------------------
// Storage limit

struct Fake {
    snaps: Mutex<Vec<(Snapshot, u64, bool)>>,
    next_size: Mutex<u64>,
    path: String,
}

impl Fake {
    fn live(&self) -> Vec<Snapshot> {
        self.snaps
            .lock()
            .unwrap()
            .iter()
            .filter(|s| !s.2)
            .map(|s| s.0.clone())
            .collect()
    }
}

#[async_trait]
impl BackupEngine for Fake {
    async fn status(&self) -> RepoState {
        RepoState::Ready
    }
    async fn init(&self) -> Result<()> {
        Ok(())
    }
    async fn backup(&self, _src: &BackupSource, _p: &ProgressTx) -> Result<BackupSummary> {
        let size = *self.next_size.lock().unwrap();
        let mut snaps = self.snaps.lock().unwrap();
        let id = format!("new{}", snaps.len());
        snaps.push((
            Snapshot {
                id: id.clone(),
                time: db::now(),
                hostname: "nas".into(),
                paths: vec![self.path.clone()],
                total_bytes_processed: Some(size),
            },
            size,
            false,
        ));
        Ok(BackupSummary {
            snapshot_id: id,
            files_new: 1,
            files_changed: 0,
            total_files_processed: 1,
            total_bytes_processed: size,
            data_added: size,
            error_count: 0,
        })
    }
    async fn snapshots(&self) -> Result<Vec<Snapshot>> {
        Ok(self.live())
    }
    async fn stats(&self) -> Result<RepoStats> {
        Ok(RepoStats {
            stored_bytes: self.snaps.lock().unwrap().iter().map(|s| s.1).sum(),
        })
    }
    async fn list(&self, _: &str, _: &str) -> Result<Vec<Entry>> {
        Ok(vec![])
    }
    async fn walk(&self, _: &str) -> Result<Vec<Entry>> {
        Ok(vec![])
    }
    async fn restore(
        &self,
        _: &str,
        _: &[String],
        _: &Path,
        _: &ProgressTx,
    ) -> Result<RestoreSummary> {
        unimplemented!()
    }
    fn download(&self, _: &str, _: &str, _: bool, _: Box<dyn Write + Send>) -> Result<()> {
        unimplemented!()
    }
    async fn forget_plan(&self, _: Retention) -> Result<Vec<String>> {
        Ok(vec![])
    }
    async fn delete_snapshots(&self, ids: &[String]) -> Result<()> {
        for s in self.snaps.lock().unwrap().iter_mut() {
            if ids.contains(&s.0.id) {
                s.2 = true;
            }
        }
        Ok(())
    }
    async fn prune_estimate(&self, without: &[String]) -> Result<u64> {
        Ok(self
            .snaps
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.2 || without.contains(&s.0.id))
            .map(|s| s.1)
            .sum())
    }
    async fn prune(&self) -> Result<u64> {
        let mut snaps = self.snaps.lock().unwrap();
        let freed = snaps.iter().filter(|s| s.2).map(|s| s.1).sum();
        snaps.retain(|s| !s.2);
        Ok(freed)
    }
    async fn check(&self) -> Result<()> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_limit_keeps_the_floor_and_stops_on_a_mass_backup() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Fotos");
    std::fs::create_dir(&data).unwrap();
    let path = data.display().to_string();
    let now = db::now();
    // 30 daily states, 40 to 11 days old, 300 bytes each: 9000 of 10000.
    let old: Vec<_> = (11..=40)
        .map(|d| {
            (
                Snapshot {
                    id: format!("old{d:02}"),
                    time: now - d * DAY,
                    hostname: "nas".into(),
                    paths: vec![path.clone()],
                    total_bytes_processed: Some(300),
                },
                300,
                false,
            )
        })
        .collect();
    let fake = Arc::new(Fake {
        snaps: Mutex::new(old),
        next_size: Mutex::new(10),
        path: path.clone(),
    });
    let rustic = common::rustic_config("/nonexistent", "x", dir.path());
    let state = common::state_with(dir.path(), rustic, fake.clone(), Some(10_000)).await;
    add_source(&state, "Fotos", &data).await;
    let shutdown = CancellationToken::new();
    tokio::spawn(state.queue.clone().run(shutdown.clone()));

    // Usual backups, limit off: history of ~10 bytes per run.
    state
        .settings
        .update(|s| s.storage_limit = false)
        .await
        .unwrap();
    for _ in 0..4 {
        state.queue.backup_all().await.unwrap();
        wait_idle(&state).await;
    }
    assert_eq!(fake.live().len(), 34);

    // A mass backup (as if everything were encrypted): nothing is deleted.
    state
        .settings
        .update(|s| s.storage_limit = true)
        .await
        .unwrap();
    *fake.next_size.lock().unwrap() = 1000;
    state.queue.backup_all().await.unwrap();
    wait_idle(&state).await;
    assert_eq!(fake.live().len(), 35, "nothing deleted after a mass backup");
    let limit = rollover::load(&state.db).await.unwrap();
    assert!(limit.blocked && limit.last.is_none());
    let f = ha::Facts::collect(&state).await.unwrap();
    let codes: Vec<_> = ha::problems(&f, &state.settings.get().ha.rules)
        .into_iter()
        .map(|r| r.code)
        .collect();
    assert!(codes.contains(&"rollover_blocked"), "{codes:?}");

    // The next usual backup: the oldest states go until about 75 %.
    *fake.next_size.lock().unwrap() = 10;
    state.queue.backup_all().await.unwrap();
    wait_idle(&state).await;
    let limit = rollover::load(&state.db).await.unwrap();
    assert!(!limit.blocked);
    let last = limit.last.expect("limit ran");
    // 10050 stored, down to 7500: 9 states of 300.
    assert_eq!(last.removed, 9);
    assert_eq!(last.freed_bytes, 2700);
    let left = fake.live();
    for d in 32..=40 {
        assert!(
            !left.iter().any(|s| s.id == format!("old{d:02}")),
            "old{d} deleted"
        );
    }
    for d in 11..=31 {
        assert!(
            left.iter().any(|s| s.id == format!("old{d:02}")),
            "old{d} kept"
        );
    }
    let stored: u64 = fake.stats().await.unwrap().stored_bytes;
    assert!(stored <= 7_500, "{stored}");
    let entities = ha::entities::states(&f, &[]);
    assert!(
        entities
            .iter()
            .any(|(t, _)| t == "rustic/storage/attributes")
    );

    // Quota too small: everything left is younger than 14 days.
    {
        let mut snaps = fake.snaps.lock().unwrap();
        snaps.retain(|s| now - s.0.time < 14 * DAY);
        snaps.push((
            Snapshot {
                id: "big".into(),
                time: now - DAY,
                hostname: "nas".into(),
                paths: vec![path.clone()],
                total_bytes_processed: Some(9_000),
            },
            9_000,
            false,
        ));
    }
    let before = fake.live().len();
    state.queue.backup_all().await.unwrap();
    wait_idle(&state).await;
    assert_eq!(fake.live().len(), before + 1, "the floor stays");
    let limit = rollover::load(&state.db).await.unwrap();
    assert!(limit.too_small, "{limit:?}");
    shutdown.cancel();
}

// ---------------------------------------------------------------------------
// Excludes for all sources and per source

#[tokio::test(flavor = "multi_thread")]
async fn global_and_source_excludes() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let rustic = common::rustic_config(repo.to_str().unwrap(), "pw", &dir.path().join("cache"));
    let state = common::state(dir.path(), rustic).await;
    let shutdown = CancellationToken::new();
    tokio::spawn(state.queue.clone().run(shutdown.clone()));
    state
        .queue
        .enqueue(jobs::KIND_INIT, "Speicherziel")
        .await
        .unwrap();
    wait_idle(&state).await;

    // Two snapshots; the newer one is backed up.
    let snaps = dir.path().join("@snapshots");
    for (name, file) in [("2026-12-08", "alt.txt"), ("2026-12-09", "echt.txt")] {
        let d = snaps.join(name).join("Ordner");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(file), b"x").unwrap();
        std::fs::write(d.join(".DS_Store"), b"x").unwrap();
        std::fs::write(d.join("notiz.tmp"), b"x").unwrap();
    }
    db::sources::save(
        &state.db,
        &Source {
            id: 0,
            name: "Snap".into(),
            path: snaps.display().to_string(),
            description: String::new(),
            excludes: "*.tmp".into(),
            enabled: true,
            snapshot_mode: true,
            subpath: String::new(),
            kind: String::new(),
        },
    )
    .await
    .unwrap();
    state.queue.backup_all().await.unwrap();
    wait_idle(&state).await;
    let job = &jobs::recent(&state.db, jobs::KIND_BACKUP, 1).await.unwrap()[0];
    assert_eq!(job.status, "ok", "{:?}", job.error);

    let snap = job.snapshot_id.clone().unwrap();
    let names: Vec<String> = state
        .queue
        .engine()
        .walk(&snap)
        .await
        .unwrap()
        .iter()
        .map(|e| e.name().to_string())
        .collect();
    assert!(names.contains(&"echt.txt".to_string()), "{names:?}");
    assert!(
        !names.contains(&"alt.txt".to_string()),
        "only the newest snapshot"
    );
    assert!(
        !names.contains(&".DS_Store".to_string()),
        "global exclude, any depth"
    );
    assert!(!names.contains(&"notiz.tmp".to_string()), "source exclude");
    shutdown.cancel();
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_limit_stops_above_twenty_states() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Fotos");
    std::fs::create_dir(&data).unwrap();
    let path = data.display().to_string();
    let now = db::now();
    // 40 old states of 100 bytes, quota 1000: far more than 20 would have to go.
    let old: Vec<_> = (15..55)
        .map(|d| {
            (
                Snapshot {
                    id: format!("old{d:02}"),
                    time: now - d * DAY,
                    hostname: "nas".into(),
                    paths: vec![path.clone()],
                    total_bytes_processed: Some(100),
                },
                100,
                false,
            )
        })
        .collect();
    let fake = Arc::new(Fake {
        snaps: Mutex::new(old),
        next_size: Mutex::new(10),
        path: path.clone(),
    });
    let rustic = common::rustic_config("/nonexistent", "x", dir.path());
    let state = common::state_with(dir.path(), rustic, fake.clone(), Some(1_000)).await;
    add_source(&state, "Fotos", &data).await;
    let shutdown = CancellationToken::new();
    tokio::spawn(state.queue.clone().run(shutdown.clone()));
    state.queue.backup_all().await.unwrap();
    wait_idle(&state).await;

    assert_eq!(fake.live().len(), 41, "nothing deleted");
    let limit = rollover::load(&state.db).await.unwrap();
    assert!(limit.too_many && limit.last.is_none());
    let f = ha::Facts::collect(&state).await.unwrap();
    let codes: Vec<_> = ha::problems(&f, &state.settings.get().ha.rules)
        .into_iter()
        .map(|r| r.code)
        .collect();
    assert!(codes.contains(&"rollover_too_many"), "{codes:?}");
    shutdown.cancel();
}
