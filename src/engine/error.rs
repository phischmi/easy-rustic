//! Engine failures, classified so the UI can name the cause and the next step.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    RepoMissing,
    WrongPassword,
    Incomplete,
    SourceMissing,
    Unreachable,
    AccessDenied,
    StorageFull,
    BadConfig,
    /// The repository check found errors.
    Damaged,
    Other,
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct EngineError {
    pub kind: ErrorKind,
    /// rustic's own message, for the expert view.
    pub message: String,
    pub details: String,
}

impl EngineError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            details: String::new(),
        }
    }

    pub fn from_rustic(e: &rustic_core::RusticError) -> Self {
        let details = e.display_log();
        let kind = if e.is_incorrect_password() {
            ErrorKind::WrongPassword
        } else {
            classify(&details)
        };
        Self {
            kind,
            message: e.to_string().lines().next().unwrap_or_default().to_string(),
            details: crate::util::tail(&details, 16 * 1024),
        }
    }

    /// No answer in time; almost always a backend that does not respond.
    pub fn timed_out(what: &str, after: Duration) -> Self {
        Self::new(
            ErrorKind::Unreachable,
            format!("{what}: no answer within {} s", after.as_secs()),
        )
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
                "Prüfe das Secret hinter RUSTIC_PASSWORD_FILE und starte den Container neu.",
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
                "Prüfe die Internetverbindung der NAS und die Adresse (samt Bucket) in RUSTIC_REPOSITORY.",
            ),
            ErrorKind::AccessDenied => (
                "Das Speicherziel verweigert den Zugriff.",
                "Prüfe die S3-Zugangsdaten (AWS_ACCESS_KEY_ID_FILE, AWS_SECRET_ACCESS_KEY_FILE).",
            ),
            ErrorKind::StorageFull => (
                "Das Speicherziel ist voll.",
                "Erhöhe das Kontingent beim Anbieter oder räume alte Stände auf.",
            ),
            ErrorKind::BadConfig => (
                "Die Adresse des Speicherziels ist ungültig.",
                "Prüfe RUSTIC_REPOSITORY, z. B. s3:https://s3.example.com/bucket/pfad.",
            ),
            ErrorKind::Damaged => (
                "Die Prüfung hat Fehler im Speicherziel gefunden.",
                "Die Details nennen sie. Sichere sofort neu und prüfe das Speicherziel mit restic check.",
            ),
            ErrorKind::Other => (
                "rustic hat einen Fehler gemeldet.",
                "Die Details unten nennen die Ursache. Versuche es danach erneut.",
            ),
        };
        format!("{problem} {next}")
    }
}

fn classify(text: &str) -> ErrorKind {
    let s = text.to_ascii_lowercase();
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
        "permissiondenied",
        "403 forbidden",
    ]) {
        ErrorKind::AccessDenied
    } else if has(&[
        "nosuchbucket",
        "dns error",
        "connection refused",
        "connect error",
        "error sending request",
        "timed out",
        "network is unreachable",
        "tls",
    ]) {
        ErrorKind::Unreachable
    } else if has(&["not supported", "could not load the backend"]) {
        ErrorKind::BadConfig
    } else {
        ErrorKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_by_text() {
        assert_eq!(
            classify("error sending request: dns error: no such host"),
            ErrorKind::Unreachable
        );
        assert_eq!(
            classify("PermissionDenied (persistent) at list"),
            ErrorKind::AccessDenied
        );
        assert_eq!(classify("NoSuchBucket"), ErrorKind::Unreachable);
        assert_eq!(
            classify("QuotaExceeded: bucket full"),
            ErrorKind::StorageFull
        );
        assert_eq!(classify("something else"), ErrorKind::Other);
    }
}
