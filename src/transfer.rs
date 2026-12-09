//! Export and import of the configuration as TOML: sources, schedules,
//! retention, Home Assistant rules and the gap paths. Never the MQTT
//! settings (they hold the password) and nothing secret.

use std::path::{Component, Path};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{
    db::{self, Db, sources::Source},
    engine::Retention,
    scheduler,
    settings::{HaSettings, SettingsStore},
};

pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub schedule: String,
    pub cleanup_schedule: String,
    pub storage_limit: bool,
    #[serde(default)]
    pub gap_paths: Vec<String>,
    #[serde(default)]
    pub global_excludes: Vec<String>,
    pub retention: Retention,
    pub ha: HaSettings,
    #[serde(default)]
    pub sources: Vec<SourceEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceEntry {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub excludes: Vec<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub snapshot_mode: bool,
    #[serde(default)]
    pub subpath: String,
    #[serde(default)]
    pub snapshot_pattern: String,
}

fn yes() -> bool {
    true
}

pub async fn export(db: &Db, settings: &SettingsStore, stamp: &str) -> Result<String> {
    let s = settings.get();
    let c = Config {
        version: VERSION,
        schedule: s.schedule,
        cleanup_schedule: s.cleanup_schedule,
        storage_limit: s.storage_limit,
        gap_paths: s.gap_paths,
        global_excludes: s.global_excludes,
        retention: s.retention,
        ha: s.ha,
        sources: db::sources::all(db)
            .await?
            .into_iter()
            .map(|s| SourceEntry {
                excludes: s.exclude_list(),
                name: s.name,
                path: s.path,
                description: s.description,
                enabled: s.enabled,
                snapshot_mode: s.snapshot_mode,
                subpath: s.subpath,
                snapshot_pattern: s.snapshot_pattern,
            })
            .collect(),
    };
    Ok(format!(
        "# easy-rustic {} – Konfiguration vom {stamp}\n\
         # Ohne Passwörter und ohne MQTT-Zugang.\n\n{}",
        env!("CARGO_PKG_VERSION"),
        toml::to_string_pretty(&c)?
    ))
}

/// A checked import. `warnings` are shown but do not stop it.
#[derive(Debug)]
pub struct Checked {
    pub config: Config,
    pub warnings: Vec<String>,
}

/// Parses and checks; errors are German and meant for the user.
pub fn check(text: &str, root: &Path) -> Result<Checked, String> {
    let c: Config = toml::from_str(text).map_err(|e| {
        format!(
            "Die Datei ist keine gültige easy-rustic-Konfiguration: {}",
            e.message()
        )
    })?;
    if c.version != VERSION {
        return Err(format!(
            "Die Datei hat Version {}, diese easy-rustic-Version versteht nur Version {VERSION}.",
            c.version
        ));
    }
    for (what, expr) in [
        ("Backup-Zeitplan", &c.schedule),
        ("Aufräum-Zeitplan", &c.cleanup_schedule),
    ] {
        if scheduler::parse(expr).is_none() {
            return Err(format!(
                "Der {what} „{expr}“ ist kein gültiger Cron-Ausdruck."
            ));
        }
    }
    if c.retention.daily == 0 {
        return Err("Die Aufbewahrung muss mindestens einen täglichen Stand behalten.".into());
    }
    let mut names = Vec::new();
    let mut warnings = Vec::new();
    for s in &c.sources {
        let name = s.name.trim();
        if name.is_empty() {
            return Err("Eine Quelle hat keinen Namen.".into());
        }
        if names.contains(&name) {
            return Err(format!("Die Quelle „{name}“ kommt doppelt vor."));
        }
        names.push(name);
        let p = Path::new(&s.path);
        let clean = p.is_absolute() && !p.components().any(|c| c == Component::ParentDir);
        if !clean || !p.starts_with(root) {
            return Err(format!(
                "Der Ordner von „{name}“ ({}) liegt außerhalb von {}.",
                s.path,
                root.display()
            ));
        }
        let pat = s.snapshot_pattern.trim();
        if !pat.is_empty() && regex::Regex::new(pat).is_err() {
            return Err(format!(
                "Das Snapshot-Muster von „{name}“ ist kein gültiger regulärer Ausdruck: {pat}"
            ));
        }
        if s.subpath.split('/').any(|p| p == "..") {
            return Err(format!(
                "Der Unterordner von „{name}“ führt mit „..“ nach oben."
            ));
        }
        if !p.is_dir() {
            warnings.push(format!(
                "Den Ordner von „{name}“ gibt es hier nicht: {}. Die Quelle wird übernommen, ihre Backups schlagen aber fehl, bis der Ordner da ist.",
                s.path
            ));
        }
    }
    Ok(Checked {
        config: c,
        warnings,
    })
}

/// Replaces sources and settings. Sources with the same name keep their id
/// and so their history.
pub async fn apply(db: &Db, settings: &SettingsStore, c: Config) -> Result<()> {
    let old = db::sources::all(db).await?;
    for s in &old {
        if !c.sources.iter().any(|n| n.name.trim() == s.name) {
            db::sources::delete(db, s.id).await?;
        }
    }
    for n in &c.sources {
        let id = old
            .iter()
            .find(|s| s.name == n.name.trim())
            .map_or(0, |s| s.id);
        db::sources::save(
            db,
            &Source {
                id,
                name: n.name.trim().to_string(),
                path: n.path.clone(),
                description: n.description.clone(),
                excludes: n.excludes.join("\n"),
                enabled: n.enabled,
                snapshot_mode: n.snapshot_mode,
                subpath: n.subpath.trim_matches('/').to_string(),
                snapshot_pattern: n.snapshot_pattern.trim().to_string(),
            },
        )
        .await?;
    }
    settings
        .update(|s| {
            s.schedule = c.schedule;
            s.cleanup_schedule = c.cleanup_schedule;
            s.storage_limit = c.storage_limit;
            s.gap_paths = c.gap_paths;
            s.global_excludes = c.global_excludes;
            s.retention = c.retention;
            s.ha = c.ha;
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(path: &str) -> String {
        format!(
            r#"
version = 1
schedule = "0 2 * * *"
cleanup_schedule = "0 4 * * 0"
storage_limit = true
[retention]
daily = 14
weekly = 8
monthly = 12
yearly = 0
[ha]
disabled = []
[ha.rules]
no_backup_hours = 24
[[sources]]
name = "Fotos"
path = "{path}"
excludes = ["*.tmp"]
"#
        )
    }

    #[test]
    fn checks_paths_and_reads_defaults() {
        let root = std::env::temp_dir();
        let ok = check(&config(&root.join("nirgends").display().to_string()), &root).unwrap();
        assert_eq!(ok.config.ha.rules.no_backup_hours, 24);
        assert!(ok.config.ha.rules.backup_failed);
        assert!(ok.config.sources[0].enabled);
        assert_eq!(ok.warnings.len(), 1);
        assert!(check(&config("/etc"), &root).is_err());
        let up = root.join("..").join("etc").display().to_string();
        assert!(check(&config(&up), &root).is_err());
        assert!(check("version = 1", &root).is_err());
        assert!(check(&config("/x").replace("version = 1", "version = 2"), &root).is_err());
    }
}
