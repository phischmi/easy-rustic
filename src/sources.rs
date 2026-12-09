//! Paths of sources: the folder browser (limited to the mounted sources) and
//! picking the newest NAS snapshot.

use std::path::{Path, PathBuf};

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

/// The newest snapshot folder in `parent`, by name in natural order
/// (`2026-12-09_0100`, `snap-10` after `snap-9`). File times don't help:
/// a btrfs snapshot's root folder keeps the times of the original.
pub fn newest_snapshot(
    parent: &Path,
    pattern: Option<&regex::Regex>,
) -> std::io::Result<Option<PathBuf>> {
    Ok(std::fs::read_dir(parent)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| pattern.is_none_or(|re| re.is_match(&e.file_name().to_string_lossy())))
        .map(|e| e.path())
        .max_by(|a, b| natural(&a.to_string_lossy(), &b.to_string_lossy())))
}

/// Compare with digit runs as numbers.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn chunks(s: &str) -> Vec<(bool, &str)> {
        let mut out = Vec::new();
        let mut start = 0;
        let bytes = s.as_bytes();
        for i in 1..=bytes.len() {
            if i == bytes.len() || bytes[i].is_ascii_digit() != bytes[start].is_ascii_digit() {
                out.push((bytes[start].is_ascii_digit(), &s[start..i]));
                start = i;
            }
        }
        out
    }
    let (ca, cb) = (chunks(a), chunks(b));
    for (x, y) in ca.iter().zip(&cb) {
        let o = match (x, y) {
            ((true, x), (true, y)) => {
                let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                x.len().cmp(&y.len()).then(x.cmp(y))
            }
            ((_, x), (_, y)) => x.cmp(y),
        };
        if o.is_ne() {
            return o;
        }
    }
    ca.len().cmp(&cb.len())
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
        for d in ["2026-12-09", "2026-12-08", "2026-12-10", "manuell"] {
            std::fs::create_dir(tmp.path().join(d)).unwrap();
        }
        let newest = |re: Option<&str>| {
            let re = re.map(|r| regex::Regex::new(r).unwrap());
            newest_snapshot(tmp.path(), re.as_ref())
                .unwrap()
                .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        };
        assert_eq!(newest(None).as_deref(), Some("manuell"));
        assert_eq!(
            newest(Some(r"^\d{4}-\d{2}-\d{2}$")).as_deref(),
            Some("2026-12-10")
        );
        assert_eq!(newest(Some("^nichts")), None);
    }

    #[test]
    fn natural_order() {
        use std::cmp::Ordering::*;
        assert_eq!(natural("snap-10", "snap-9"), Greater);
        assert_eq!(natural("2026-12-09_0100", "2026-12-09_0200"), Less);
        assert_eq!(natural("a", "a1"), Less);
    }
}
