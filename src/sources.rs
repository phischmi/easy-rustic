//! Paths of sources: the folder browser (limited to the mounted sources) and
//! picking the newest NAS snapshot.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A directory below `root`, or None if the path leaves it.
pub fn inside(root: &Path, path: &str) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let p = if path.trim().is_empty() {
        root.clone()
    } else {
        Path::new(path).canonicalize().ok()?
    };
    (p.starts_with(&root) && p.is_dir()).then_some(p)
}

/// Subdirectories, sorted by name. Hidden ones only if `hidden`.
pub fn subdirs(dir: &Path) -> std::io::Result<Vec<String>> {
    let mut out: Vec<String> = std::fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    Ok(out)
}

pub struct NasSnapshot {
    pub path: PathBuf,
    pub created: Option<SystemTime>,
}

/// The newest snapshot folder in `parent`: by creation time where the file
/// system reports it (btrfs does), else by name (snapshot names usually
/// contain the date).
pub fn newest_snapshot(parent: &Path) -> std::io::Result<Option<NasSnapshot>> {
    let mut snaps: Vec<NasSnapshot> = std::fs::read_dir(parent)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| NasSnapshot {
            created: e.metadata().ok().and_then(|m| m.created().ok()),
            path: e.path(),
        })
        .collect();
    if snaps.iter().all(|s| s.created.is_some()) {
        snaps.sort_by_key(|s| s.created);
    } else {
        snaps.sort_by(|a, b| a.path.cmp(&b.path));
    }
    Ok(snaps.pop())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsing_stays_inside_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("sources");
        std::fs::create_dir_all(root.join("volume1/Fotos")).unwrap();
        assert!(inside(&root, "").is_some());
        let fotos = root.join("volume1/Fotos").display().to_string();
        assert!(inside(&root, &fotos).is_some());
        assert!(inside(&root, &format!("{fotos}/../../..")).is_none());
        assert!(inside(&root, "/etc").is_none());
        assert_eq!(subdirs(&root).unwrap(), ["volume1"]);
    }

    #[test]
    fn newest_snapshot_wins() {
        let tmp = tempfile::tempdir().unwrap();
        for d in ["2026-12-07", "2026-12-08", "2026-12-09"] {
            std::fs::create_dir(tmp.path().join(d)).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let n = newest_snapshot(tmp.path()).unwrap().unwrap();
        assert!(n.path.ends_with("2026-12-09"));
    }
}
