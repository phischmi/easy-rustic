//! Engine failures, classified so the UI can name the cause and the next step.

use super::json::stderr_message;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    RepoMissing,
    WrongPassword,
    Locked,
    Incomplete,
    SourceMissing,
    Unreachable,
    AccessDenied,
    StorageFull,
    NotInstalled,
    Other,
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("restic failed (exit code {exit_code:?}): {message}")]
pub struct EngineError {
    pub kind: ErrorKind,
    pub exit_code: Option<i32>,
    /// restic's own message, for the expert view.
    pub message: String,
    pub stderr: String,
}

impl EngineError {
    pub fn from_exit(exit_code: Option<i32>, stderr: &str) -> Self {
        let message = stderr_message(stderr);
        Self {
            kind: classify(exit_code, stderr),
            exit_code,
            message,
            stderr: crate::util::tail(stderr, 16 * 1024),
        }
    }

    pub fn not_installed(e: &std::io::Error) -> Self {
        Self {
            kind: ErrorKind::NotInstalled,
            exit_code: None,
            message: e.to_string(),
            stderr: String::new(),
        }
    }

    /// restic did not answer in time; almost always a backend that does not respond.
    pub fn timed_out(command: &str, after: std::time::Duration) -> Self {
        Self {
            kind: ErrorKind::Unreachable,
            exit_code: None,
            message: format!(
                "restic {command} gave no answer within {} s",
                after.as_secs()
            ),
            stderr: String::new(),
        }
    }

    /// Problem and next step in plain German.
    pub fn friendly(&self) -> String {
        let (problem, next) = match self.kind {
            ErrorKind::RepoMissing => (
                "Das Speicherziel ist noch nicht eingerichtet.",
                "Richte es in der Übersicht mit „Speicherziel einrichten“ ein.",
            ),
            ErrorKind::WrongPassword => (
                "Das Passwort für das Speicherziel passt nicht.",
                "Prüfe das Secret hinter RESTIC_PASSWORD_FILE und starte den Container neu.",
            ),
            ErrorKind::Locked => (
                "Das Speicherziel ist gerade gesperrt, vermutlich durch einen anderen oder abgebrochenen Vorgang.",
                "Warte ein paar Minuten und versuche es erneut.",
            ),
            ErrorKind::Incomplete => (
                "Einige Dateien konnten nicht gelesen werden; der Rest ist gesichert.",
                "Sieh in den Details nach, welche Dateien betroffen sind, und prüfe deren Zugriffsrechte.",
            ),
            ErrorKind::SourceMissing => (
                "Der zu sichernde Ordner wurde nicht gefunden.",
                "Prüfe, ob der Ordner in compose.yml unter volumes eingebunden ist.",
            ),
            ErrorKind::Unreachable => (
                "Das Speicherziel ist nicht erreichbar.",
                "Prüfe die Internetverbindung der NAS und die Adresse in RESTIC_REPOSITORY.",
            ),
            ErrorKind::AccessDenied => (
                "Das Speicherziel verweigert den Zugriff.",
                "Prüfe die S3-Zugangsdaten (AWS_ACCESS_KEY_ID_FILE, AWS_SECRET_ACCESS_KEY_FILE).",
            ),
            ErrorKind::StorageFull => (
                "Das Speicherziel ist voll.",
                "Erhöhe das Kontingent beim Anbieter oder räume alte Stände auf.",
            ),
            ErrorKind::NotInstalled => (
                "Das Programm restic wurde nicht gefunden.",
                "Nutze das offizielle Image; dort ist restic enthalten.",
            ),
            ErrorKind::Other => (
                "restic hat einen Fehler gemeldet.",
                "Die Details unten nennen die Ursache. Versuche es danach erneut.",
            ),
        };
        format!("{problem} {next}")
    }
}

fn classify(exit_code: Option<i32>, stderr: &str) -> ErrorKind {
    match exit_code {
        Some(10) => return ErrorKind::RepoMissing,
        Some(11) => return ErrorKind::Locked,
        Some(12) => return ErrorKind::WrongPassword,
        Some(3) => return ErrorKind::Incomplete,
        _ => {}
    }
    let s = stderr.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| s.contains(n));
    if has(&[
        "quotaexceeded",
        "quota exceeded",
        "no space left",
        "storage quota",
    ]) {
        ErrorKind::StorageFull
    } else if has(&[
        "accessdenied",
        "access denied",
        "invalidaccesskeyid",
        "signaturedoesnotmatch",
        "403 forbidden",
    ]) {
        ErrorKind::AccessDenied
    } else if has(&["do not exist", "does not exist, skipping"]) {
        ErrorKind::SourceMissing
    } else if has(&[
        "no such host",
        "connection refused",
        "i/o timeout",
        "network is unreachable",
        "dial tcp",
        "tls handshake",
    ]) {
        ErrorKind::Unreachable
    } else if has(&["repository does not exist", "is there a repository"]) {
        ErrorKind::RepoMissing
    } else if has(&["unable to create lock", "repository is already locked"]) {
        ErrorKind::Locked
    } else {
        ErrorKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/restic/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn classifies_recorded_failures() {
        let k = |code, f: &str| EngineError::from_exit(Some(code), &fixture(f)).kind;
        assert_eq!(k(10, "cat_config_missing.stderr"), ErrorKind::RepoMissing);
        assert_eq!(k(12, "wrong_password.stderr"), ErrorKind::WrongPassword);
        assert_eq!(k(3, "backup_unreadable.stderr"), ErrorKind::Incomplete);
        assert_eq!(k(1, "backup_missing_path.stderr"), ErrorKind::SourceMissing);
    }

    #[test]
    fn classifies_by_text() {
        let k = |s: &str| classify(Some(1), s);
        assert_eq!(
            k("dial tcp: lookup s3.example: no such host"),
            ErrorKind::Unreachable
        );
        assert_eq!(k("Access Denied (403)"), ErrorKind::AccessDenied);
        assert_eq!(k("QuotaExceeded: bucket full"), ErrorKind::StorageFull);
        assert_eq!(k("something else"), ErrorKind::Other);
    }
}
