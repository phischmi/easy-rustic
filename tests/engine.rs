//! Against rustic_core: a local repository always, S3 when
//! EASY_RUSTIC_TEST_S3_REPOSITORY is set (CI starts an S3 server, see
//! tests/compose.yml for local runs). If restic is installed, it must be able
//! to read the result: the emergency restore must not depend on this tool.

mod common;

use std::{path::Path, time::Duration};

use easy_rustic::{
    config::{RusticConfig, Secret},
    db::{self, jobs},
    engine::{
        BackupEngine, BackupSource, EngineError, ErrorKind, RepoState, Retention, RusticEngine,
    },
    queue::Queue,
};

fn restic_reads(cfg: &RusticConfig, restore_to: &Path) {
    if !common::restic_available() {
        eprintln!("restic not installed, skipping the compatibility check");
        return;
    }
    let run = |args: &[&str]| {
        let mut c = std::process::Command::new("restic");
        c.args(args)
            .env("RESTIC_REPOSITORY", &cfg.repository.0)
            .env("RESTIC_PASSWORD", &cfg.password.0)
            .env("RESTIC_CACHE_DIR", cfg.cache_dir.join("restic"));
        let out = c.output().unwrap();
        assert!(
            out.status.success(),
            "restic {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["check", "--read-data"]);
    run(&[
        "restore",
        "latest",
        "--target",
        &restore_to.display().to_string(),
    ]);
}

async fn exercise(repo: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("a.txt"), "hallo").unwrap();
    std::fs::write(src.join("skip.tmp"), "weg").unwrap();
    std::fs::write(src.join("sub/b.bin"), vec![7u8; 2_000_000]).unwrap();
    let cfg = common::rustic_config(repo, "test-password", &tmp.path().join("cache"));
    let engine = RusticEngine::new(Some(cfg.clone()));

    assert!(matches!(engine.status().await, RepoState::Missing));
    engine.init().await.unwrap();
    assert!(matches!(engine.status().await, RepoState::Ready));

    let (tx, rx) = tokio::sync::watch::channel(None);
    let src_cfg = BackupSource {
        path: src.clone(),
        as_path: None,
        excludes: vec!["*.tmp".into()],
    };
    let summary = engine.backup(&src_cfg, &tx).await.unwrap();
    assert_eq!(summary.total_files_processed, 2);
    assert!(summary.data_added > 0);
    assert_eq!(summary.snapshot_id.len(), 64);
    let p = rx.borrow().clone().expect("progress reported");
    assert_eq!(p.bytes_done, p.total_bytes);

    let second = engine.backup(&src_cfg, &tx).await.unwrap();
    assert_eq!(second.files_new + second.files_changed, 0, "parent found");

    let snaps = engine.snapshots().await.unwrap();
    assert_eq!(snaps.len(), 2);
    assert_eq!(snaps[0].hostname, "test");
    let stats = engine.stats().await.unwrap();
    assert!(stats.stored_bytes > 0);

    let missing = BackupSource {
        path: tmp.path().join("gibt-es-nicht"),
        as_path: None,
        excludes: vec![],
    };
    let err = engine.backup(&missing, &tx).await.unwrap_err();
    let err = err.downcast::<EngineError>().unwrap();
    assert_eq!(err.kind, ErrorKind::SourceMissing, "{err:?}");

    let mut wrong = cfg.clone();
    wrong.password = Secret("falsch".into());
    match RusticEngine::new(Some(wrong)).status().await {
        RepoState::Error(e) => assert_eq!(e.kind, ErrorKind::WrongPassword, "{e:?}"),
        other => panic!("expected wrong password, got {other:?}"),
    }

    let restored = tmp.path().join("restored");
    restic_reads(&cfg, &restored);
    if common::restic_available() {
        let src = src.canonicalize().unwrap();
        let back = restored.join(src.strip_prefix("/").unwrap());
        assert_eq!(std::fs::read(back.join("a.txt")).unwrap(), b"hallo");
        assert!(!back.join("skip.tmp").exists());
    }

    browse_restore_and_clean_up(&engine, tmp.path()).await;
}

/// M3: list, search index, restore, download, retention, prune, check.
async fn browse_restore_and_clean_up(engine: &RusticEngine, tmp: &Path) {
    let snaps = engine.snapshots().await.unwrap();
    let snap = &snaps.iter().max_by_key(|s| s.time).unwrap().id;
    let base = snaps[0].paths[0].clone();

    let names: Vec<String> = engine
        .list(snap, &base)
        .await
        .unwrap()
        .iter()
        .map(|e| e.name().to_string())
        .collect();
    assert_eq!(names, ["a.txt", "sub"]);
    let all = engine.walk(snap).await.unwrap();
    let big = all
        .iter()
        .find(|e| e.path == format!("{base}/sub/b.bin"))
        .expect("walk finds nested file");
    assert_eq!(big.size, 2_000_000);
    assert!(!big.is_dir && big.mtime.is_some());

    let dest = tmp.join("restore");
    let (tx, _rx) = tokio::sync::watch::channel(None);
    let paths = [format!("{base}/a.txt"), format!("{base}/sub")];
    let r = engine.restore(snap, &paths, &dest, &tx).await.unwrap();
    assert_eq!(r.files, 2);
    let back = dest.join(base.trim_start_matches('/'));
    assert_eq!(std::fs::read(back.join("a.txt")).unwrap(), b"hallo");
    assert_eq!(
        std::fs::metadata(back.join("sub/b.bin")).unwrap().len(),
        2_000_000
    );

    let file = download(engine, snap, &format!("{base}/a.txt"), false).await;
    assert_eq!(file, b"hallo");
    let zip = download(engine, snap, &base, true).await;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    let root = base.rsplit('/').next().unwrap();
    let mut b = z.by_name(&format!("{root}/sub/b.bin")).unwrap();
    let mut data = Vec::new();
    std::io::Read::read_to_end(&mut b, &mut data).unwrap();
    assert_eq!(data.len(), 2_000_000);
    drop(b);

    // Both snapshots are from today: one daily state keeps the newer one.
    let keep = Retention {
        daily: 1,
        ..Default::default()
    };
    let gone = engine.forget_plan(keep).await.unwrap();
    assert_eq!(gone.len(), 1);
    assert!(
        engine
            .forget_plan(Retention::default())
            .await
            .unwrap()
            .is_empty()
    );
    // Same data in both: dropping one frees nothing.
    assert_eq!(engine.prune_estimate(&gone).await.unwrap(), 0);
    engine.delete_snapshots(&gone).await.unwrap();
    assert_eq!(engine.snapshots().await.unwrap().len(), 1);

    // Prune waits while a download is still reading.
    struct Gate(std::sync::mpsc::Receiver<()>);
    impl std::io::Write for Gate {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let (release, gate) = std::sync::mpsc::channel();
    let file = format!("{base}/a.txt");
    let kept = engine.snapshots().await.unwrap()[0].id.clone();
    tokio::task::block_in_place(|| {
        std::thread::scope(|sc| {
            sc.spawn(|| engine.download(&kept, &file, false, Box::new(Gate(gate))));
            std::thread::sleep(std::time::Duration::from_millis(500));
            let rt = tokio::runtime::Handle::current();
            let waited = rt.block_on(tokio::time::timeout(
                std::time::Duration::from_secs(2),
                engine.prune(),
            ));
            for _ in 0..1000 {
                let _ = release.send(());
            }
            assert!(waited.is_err(), "prune must wait for the download");
        });
    });
    engine.prune().await.unwrap();
    engine.check().await.unwrap();
}

async fn download(engine: &RusticEngine, snap: &str, path: &str, zip: bool) -> Vec<u8> {
    let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    struct W(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for W {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let w = Box::new(W(buf.clone()));
    tokio::task::block_in_place(|| engine.download(snap, path, zip, w)).unwrap();
    std::mem::take(&mut *buf.lock().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn local_repository() {
    let tmp = tempfile::tempdir().unwrap();
    exercise(&tmp.path().join("repo").display().to_string()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn s3_repository() {
    let Ok(repo) = std::env::var("EASY_RUSTIC_TEST_S3_REPOSITORY") else {
        eprintln!("EASY_RUSTIC_TEST_S3_REPOSITORY not set, skipping");
        return;
    };
    exercise(&format!("{repo}/engine")).await;
}

/// A missing bucket looks like an empty repository; setting up creates it.
#[tokio::test(flavor = "multi_thread")]
async fn s3_creates_the_bucket() {
    let Ok(repo) = std::env::var("EASY_RUSTIC_TEST_S3_REPOSITORY") else {
        return;
    };
    let (base, run) = repo.rsplit_once('/').unwrap();
    let (endpoint, _) = base.rsplit_once('/').unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = common::rustic_config(
        &format!("{endpoint}/easy-rustic-new-{run}/x"),
        "pw",
        tmp.path(),
    );
    let engine = RusticEngine::new(Some(cfg));
    assert!(matches!(engine.status().await, RepoState::Missing));
    engine.init().await.unwrap();
    assert!(matches!(engine.status().await, RepoState::Ready));
}

/// The queue end to end: init, backup, figures, history.
#[tokio::test]
async fn queue_runs_jobs_one_after_another() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("daten");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("x.txt"), "x").unwrap();
    let repo = tmp.path().join("repo").display().to_string();
    let cfg = common::rustic_config(&repo, "pw", &tmp.path().join("cache"));
    let s = common::state(tmp.path(), cfg).await;
    db::sources::ensure_default(&s.db, &src).await.unwrap();

    let shutdown = tokio_util::sync::CancellationToken::new();
    let mut live = s.queue.subscribe();
    tokio::spawn(s.queue.clone().run(shutdown.clone()));

    let q: &Queue = &s.queue;
    assert!(q.enqueue(jobs::KIND_INIT, "Speicherziel").await.unwrap());
    assert_eq!(q.backup_all().await.unwrap(), 1);
    assert_eq!(
        q.backup_all().await.unwrap(),
        0,
        "no duplicate while queued"
    );

    tokio::time::timeout(Duration::from_secs(120), async {
        while live.borrow().finished < 2 {
            live.changed().await.unwrap();
        }
    })
    .await
    .expect("jobs finish");

    let runs = jobs::recent(&s.db, jobs::KIND_BACKUP, 5).await.unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, "ok", "{:?}", runs[0].error);
    assert!(runs[0].snapshot_id.is_some());
    let stats = db::stats::latest(&s.db).await.unwrap().unwrap();
    assert_eq!(stats.snapshot_count, 1);
    assert!(matches!(q.repo_state(), RepoState::Ready));
    shutdown.cancel();
}

/// The second copy: creates the target repository on first use, copies only
/// what is missing, and the copy restores like the original.
#[tokio::test]
async fn copy_to_second_target() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.txt"), "hallo").unwrap();
    let cache = tmp.path().join("cache");
    let repo = tmp.path().join("repo").display().to_string();
    let copy = tmp.path().join("copy").display().to_string();
    let cfg = common::rustic_config(&repo, "test-password", &cache);
    let dest = common::rustic_config(&copy, "test-password", &cache);
    let engine = RusticEngine::new(Some(cfg));
    engine.init().await.unwrap();
    let (tx, _rx) = tokio::sync::watch::channel(None);
    let src_cfg = BackupSource {
        path: src.clone(),
        as_path: None,
        excludes: vec![],
    };
    engine.backup(&src_cfg, &tx).await.unwrap();

    let first = engine.copy_to(&dest).await.unwrap();
    assert!(first.created);
    assert_eq!((first.copied, first.snapshots), (1, 1));

    std::fs::write(src.join("b.txt"), "neu").unwrap();
    engine.backup(&src_cfg, &tx).await.unwrap();
    let second = engine.copy_to(&dest).await.unwrap();
    assert!(!second.created);
    assert_eq!((second.copied, second.snapshots), (1, 2));
    let again = engine.copy_to(&dest).await.unwrap();
    assert_eq!((again.copied, again.snapshots), (0, 2));

    let copy_engine = RusticEngine::new(Some(dest.clone()));
    assert!(matches!(copy_engine.status().await, RepoState::Ready));
    let snaps = copy_engine.snapshots().await.unwrap();
    let newest = snaps.iter().max_by_key(|s| s.time).unwrap();
    let out = tmp.path().join("out");
    copy_engine
        .restore(
            &newest.id,
            &[src.join("b.txt").display().to_string()],
            &out,
            &tx,
        )
        .await
        .unwrap();
    let restored = out.join(src.join("b.txt").strip_prefix("/").unwrap());
    assert_eq!(std::fs::read_to_string(restored).unwrap(), "neu");
    restic_reads(&dest, &tmp.path().join("restic-out"));
}
