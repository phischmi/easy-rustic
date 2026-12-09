//! Error type for HTTP handlers.

use axum::{
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        AppError::Internal(e.into())
    }
}

impl From<askama::Error> for AppError {
    fn from(e: askama::Error) -> Self {
        AppError::Internal(e.into())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let t = crate::i18n::t();
        let (status, title, hint) = match &self {
            AppError::NotFound => (StatusCode::NOT_FOUND, t.err_not_found, t.err_not_found_hint),
            AppError::Internal(e) => {
                tracing::error!(error = ?e, "request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    t.err_internal,
                    t.err_internal_hint,
                )
            }
        };
        let body = format!(
            "<!doctype html><html lang={}><meta charset=utf-8><title>{title}</title>\
             <body style=\"font-family:system-ui;padding:2rem\"><h1>{title}</h1><p>{hint}</p>\
             <p><a href=\"/\">{}</a></p></body>",
            crate::i18n::lang().code(),
            t.to_overview
        );
        (status, Html(body)).into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;
