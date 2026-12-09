//! Against real restic: a local repository always (when restic is
//! installed), S3 when EASY_RESTIC_TEST_S3_REPOSITORY is set (CI starts an
//! S3 server, see tests/compose.yml for local runs).

mod common;

use std::time::Duration;

use easy_restic::{
    db::{self, jobs},
    engine::{BackupEngine, BackupSource, EngineError, ErrorKind, RepoState, ResticCli},
    queue::Queue,
};

async fn exercise(repo: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("a.txt"), "hallo").unwrap();
    std::fs::write(src.join("sub/b.bin"), vec![7u8; 2_000_000]).unwrap();
    let restic = common::restic_config(repo, "test-password", &tmp.path().join("cache"));
    let engine = ResticCli::new(restic.clone());

    assert!(matches!(engine.status().await, RepoState::Missing));
    engine.init().await.unwrap();
    assert!(matches!(engine.status().await, RepoState::Ready));

    let (tx, rx) = tokio::sync::watch::channel(None);
    let src_cfg = BackupSource {
        path: src.clone(),
        excludes: vec!["*.tmp".into()],
    };
    let summary = engine.backup(&src_cfg, &tx).await.unwrap();
    assert_eq!(summary.total_files_processed, 2);
    assert!(summary.data_added > 0);
    drop(rx);

    let snaps = engine.snapshots().await.unwrap();
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].hostname, "test");
    let stats = engine.stats().await.unwrap();
    assert_eq!(stats.snapshots_count, 1);

    let missing = BackupSource {
        path: tmp.path().join("gibt-es-nicht"),
        excludes: vec![],
    };
    let err = engine.backup(&missing, &tx).await.unwrap_err();
    let err = err.downcast::<EngineError>().unwrap();
    assert_eq!(err.kind, ErrorKind::SourceMissing, "{err:?}");

    let mut wrong = restic.clone();
    wrong.env.insert(
        "RESTIC_PASSWORD".into(),
        easy_restic::config::Secret("falsch".into()),
    );
    match ResticCli::new(wrong).status().await {
        RepoState::Error(e) => assert_eq!(e.kind, ErrorKind::WrongPassword),
        other => panic!("expected wrong password, got {other:?}"),
    }
}

#[tokio::test]
async fn local_repository() {
    if !common::restic_available() {
        eprintln!("restic not installed, skipping");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    exercise(&tmp.path().join("repo").display().to_string()).await;
}

#[tokio::test]
async fn s3_repository() {
    let Ok(repo) = std::env::var("EASY_RESTIC_TEST_S3_REPOSITORY") else {
        eprintln!("EASY_RESTIC_TEST_S3_REPOSITORY not set, skipping");
        return;
    };
    exercise(&format!("{repo}/engine")).await;
}

/// The queue end to end: init, backup, figures, history.
#[tokio::test]
async fn queue_runs_jobs_one_after_another() {
    if !common::restic_available() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("daten");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("x.txt"), "x").unwrap();
    let repo = tmp.path().join("repo").display().to_string();
    let restic = common::restic_config(&repo, "pw", &tmp.path().join("cache"));
    let s = common::state(tmp.path(), restic).await;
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
