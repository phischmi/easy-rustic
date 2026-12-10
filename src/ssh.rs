//! The SSH key for SFTP targets. easy-rustic makes one key pair under
//! `/data/ssh` on first use; the user adds its public half at the server.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Where the private key lives below the data folder.
pub fn key_path(data_dir: &Path) -> PathBuf {
    data_dir.join("ssh").join("id_ed25519")
}

/// The public key (one line, `ssh-ed25519 … easy-rustic`); creates the key
/// pair with `ssh-keygen` when there is none yet.
pub fn public_key(key: &Path) -> Result<String> {
    let public = key.with_extension("pub");
    if !key.exists() {
        let dir = key.parent().context("key path has no folder")?;
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let out = std::process::Command::new("ssh-keygen")
            .args([
                "-q",
                "-t",
                "ed25519",
                "-N",
                "",
                "-C",
                crate::config::APP,
                "-f",
            ])
            .arg(key)
            .output()
            .context("ssh-keygen not found")?;
        if !out.status.success() {
            bail!(
                "ssh-keygen: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        tracing::info!(path = %key.display(), "SSH key created");
    }
    Ok(std::fs::read_to_string(&public)
        .with_context(|| format!("reading {}", public.display()))?
        .trim()
        .to_string())
}

/// The files the server keys may be kept in: the one the image's SSH
/// configuration names below the data folder, and the user's own.
fn known_hosts_files(data_dir: &Path) -> Vec<PathBuf> {
    let mut v = vec![data_dir.join("ssh").join("known_hosts")];
    if let Some(home) = std::env::var_os("HOME") {
        v.push(PathBuf::from(home).join(".ssh").join("known_hosts"));
    }
    v
}

/// Forgets the remembered key of `host` (`name` or `name:port`), so the
/// next connection trusts the server's current key.
pub fn forget_host(data_dir: &Path, host: &str) -> Result<()> {
    let entry = match host.rsplit_once(':') {
        Some((name, port)) if port != "22" => format!("[{name}]:{port}"),
        Some((name, _)) => name.to_string(),
        None => host.to_string(),
    };
    for file in known_hosts_files(data_dir)
        .into_iter()
        .filter(|f| f.exists())
    {
        let out = std::process::Command::new("ssh-keygen")
            .arg("-R")
            .arg(&entry)
            .arg("-f")
            .arg(&file)
            .output()
            .context("ssh-keygen not found")?;
        if !out.status.success() {
            bail!(
                "ssh-keygen: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        let _ = std::fs::remove_file(file.with_extension("old"));
    }
    tracing::info!(host = %entry, "SSH host key forgotten");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_the_key_once() {
        if std::process::Command::new("ssh-keygen")
            .arg("-?")
            .output()
            .is_err()
        {
            eprintln!("ssh-keygen not installed, skipping");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let key = key_path(tmp.path());
        let first = public_key(&key).unwrap();
        assert!(first.starts_with("ssh-ed25519 ") && first.ends_with(" easy-rustic"));
        assert_eq!(public_key(&key).unwrap(), first);
    }
}
