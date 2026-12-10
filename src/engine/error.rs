//! Engine failures, classified so the UI can name the cause and the next step.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// No storage target entered yet.
    NotConfigured,
    RepoMissing,
    WrongPassword,
    Incomplete,
    SourceMissing,
    Unreachable,
    /// The connection broke off during a transfer.
    ConnectionLost,
    AccessDenied,
    StorageFull,
    BadConfig,
    /// The repository check found errors.
    Damaged,
    /// No SSH session to an SFTP target: wrong host, user or key, or the
    /// server's host key changed.
    SshFailed,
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

    /// Problem and next step in plain language.
    pub fn friendly(&self) -> String {
        (crate::i18n::t().engine_error)(self.kind)
    }
}

pub(super) fn classify(text: &str) -> ErrorKind {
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
    } else if has(&["ssh error"]) {
        ErrorKind::SshFailed
    } else if has(&["nosuchbucket"]) {
        ErrorKind::RepoMissing
    } else if has(&[
        "dns error",
        "connection refused",
        "connect error",
        "network is unreachable",
        "tls",
    ]) {
        ErrorKind::Unreachable
    } else if has(&[
        "error sending request",
        "connection reset",
        "broken pipe",
        "timed out",
    ]) {
        ErrorKind::ConnectionLost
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
        assert_eq!(
            classify(
                "Unexpected (persistent) at write, context: { written: 38296629 } => send http request, source: error sending request"
            ),
            ErrorKind::ConnectionLost
        );
        assert_eq!(classify("NoSuchBucket"), ErrorKind::RepoMissing);
        assert_eq!(
            classify("QuotaExceeded: bucket full"),
            ErrorKind::StorageFull
        );
        assert_eq!(classify("something else"), ErrorKind::Other);
    }
}
