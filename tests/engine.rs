//! Against rustic_core: a local repository always, S3 when
//! EASY_RUSTIC_TEST_S3_REPOSITORY is set (CI starts an S3 server, see
//! tests/compose.yml for local runs). If restic is installed, it must be able
//! to read the result: the emergency restore must not depend on this tool.

mod common;

use std::{path::Path, time::Duration};

use easy_rustic::{
    config::{RusticConfig, Secret},
    db::{self, jobs},
    engine::{BackupEngine, BackupSource, EngineError, ErrorKind, RepoState, RusticEngine},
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
    let engine = RusticEngine::new(cfg.clone());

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
    match RusticEngine::new(wrong).status().await {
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
}

#[tokio::test]
async fn local_repository() {
    let tmp = tempfile::tempdir().unwrap();
    exercise(&tmp.path().join("repo").display().to_string()).await;
}

#[tokio::test]
async fn s3_repository() {
    let Ok(repo) = std::env::var("EASY_RUSTIC_TEST_S3_REPOSITORY") else {
        eprintln!("EASY_RUSTIC_TEST_S3_REPOSITORY not set, skipping");
        return;
    };
    exercise(&format!("{repo}/engine")).await;
}

/// A missing bucket looks like an empty one; setting up the repository then
/// fails with a message that points at the address.
#[tokio::test]
async fn s3_without_bucket() {
    let Ok(repo) = std::env::var("EASY_RUSTIC_TEST_S3_REPOSITORY") else {
        return;
    };
    let (base, _) = repo.rsplit_once('/').unwrap();
    let (endpoint, _) = base.rsplit_once('/').unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = common::rustic_config(&format!("{endpoint}/gibt-es-nicht/x"), "pw", tmp.path());
    let engine = RusticEngine::new(cfg);
    let started = std::time::Instant::now();
    match engine.status().await {
        RepoState::Missing => {
            let err = engine.init().await.unwrap_err();
            let err = err.downcast::<EngineError>().unwrap();
            assert_eq!(err.kind, ErrorKind::Unreachable, "{err:?}");
        }
        RepoState::Error(e) => assert_eq!(e.kind, ErrorKind::Unreachable, "{e:?}"),
        RepoState::Ready | RepoState::Unknown => panic!("bucket does not exist"),
    }
    assert!(started.elapsed() < Duration::from_secs(150));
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
