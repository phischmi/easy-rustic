//! HTTP routing, security headers, static assets and health check.
//!
//! The UI rejects cross-site form posts (`Sec-Fetch-Site` / `Origin` check);
//! together with the SameSite=Strict session cookie that is the CSRF guard.

pub mod fmt;
mod ha;
mod history;
mod pages;
mod restore;
mod retention;
mod settings;
mod sources;
mod stats;
pub mod theme;

use axum::{
    Router,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use tower_http::{
    limit::RequestBodyLimitLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer,
};

use crate::{app::AppState, auth};

/// Cache-busting token for static assets.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Cache key for the static files: changes with their content, not only with
/// the version (test images share a version number).
pub static ASSET_VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in [
        &include_bytes!("../../static/app.css")[..],
        include_bytes!("../../static/app.js"),
        include_bytes!("../../static/nav.js"),
        include_bytes!("../../static/favicon.svg"),
        include_bytes!("../../static/apple-touch-icon.png"),
        include_bytes!("../../static/icon-192.png"),
        include_bytes!("../../static/icon-512.png"),
        include_bytes!("../../static/icon-maskable-512.png"),
    ]
    .concat()
    {
        h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    format!("{h:x}")
});
pub const SOURCE_URL: &str = env!("CARGO_PKG_REPOSITORY");

pub fn router(state: AppState) -> Router {
    let protected = pages::routes()
        .merge(sources::routes())
        .merge(settings::routes())
        .merge(ha::routes())
        .merge(history::routes())
        .merge(restore::routes())
        .merge(retention::routes())
        .merge(stats::routes())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_login,
        ));
    let ui = protected
        .route("/login", get(auth::login_get).post(auth::login_post))
        .route("/logout", post(auth::logout))
        .route("/theme", post(theme::set))
        .route("/lang", post(crate::i18n::set))
        .layer(RequestBodyLimitLayer::new(64 * 1024))
        .layer(middleware::from_fn(csrf_guard))
        .layer(middleware::from_fn(crate::i18n::scope))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; \
                 frame-ancestors 'none'; form-action 'self'; base-uri 'none'",
            ),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("same-origin"),
        ));

    Router::new()
        .merge(ui)
        .route("/healthz", get(healthz))
        .route("/static/{file}", get(static_file))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Value of a cookie by name.
pub fn cookie(h: &HeaderMap, name: &str) -> Option<String> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

/// Path of the referring page if it is on this site.
pub fn referer_path(h: &HeaderMap) -> Option<String> {
    let r = h.get(header::REFERER)?.to_str().ok()?;
    let host = h.get(header::HOST)?.to_str().ok()?;
    let rest = r.split_once("://")?.1;
    let (rhost, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    (rhost == host && path.starts_with('/') && !path.starts_with("//")).then(|| path.to_string())
}

async fn csrf_guard(req: Request, next: Next) -> Response {
    if !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        let h = req.headers();
        let cross = match h.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
            Some(v) => !matches!(v, "same-origin" | "none"),
            None => match (
                h.get(header::ORIGIN).and_then(|v| v.to_str().ok()),
                h.get(header::HOST).and_then(|v| v.to_str().ok()),
            ) {
                (Some(origin), Some(host)) => {
                    origin.split_once("://").map(|(_, o)| o) != Some(host)
                }
                _ => false,
            },
        };
        if cross {
            tracing::warn!(path = %req.uri().path(), "blocked cross-site request");
            return (StatusCode::FORBIDDEN, "cross-site request blocked").into_response();
        }
    }
    next.run(req).await
}

async fn healthz(State(s): State<AppState>) -> Response {
    match sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&s.db)
        .await
    {
        Ok(_) => axum::Json(serde_json::json!({
            "status": "ok",
            "version": env!("CARGO_PKG_VERSION"),
        }))
        .into_response(),
        Err(e) => {
            tracing::error!(error = ?e, "health check failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The web app manifest with `?v=<version>` on its icon URLs, so an
/// installed app and the browser fetch new icons after an update (the icons
/// themselves are cached for good).
fn manifest() -> String {
    let icon = |file: &str| format!("/static/{file}?v={}\"", ASSET_VERSION.as_str());
    include_str!("../../static/manifest.webmanifest")
        .replace("/static/icon-192.png\"", &icon("icon-192.png"))
        .replace("/static/icon-512.png\"", &icon("icon-512.png"))
        .replace(
            "/static/icon-maskable-512.png\"",
            &icon("icon-maskable-512.png"),
        )
        .replace("/static/favicon.svg\"", &icon("favicon.svg"))
}

async fn static_file(Path(name): Path<String>) -> Response {
    if name == "manifest.webmanifest" {
        // A fixed URL that Chrome re-reads to update an installed app, so it
        // must be revalidated.
        return (
            [
                (header::CONTENT_TYPE, "application/manifest+json"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            manifest(),
        )
            .into_response();
    }
    let (body, ctype): (&'static [u8], &str) = match name.as_str() {
        "app.css" => (
            include_bytes!("../../static/app.css"),
            "text/css; charset=utf-8",
        ),
        "app.js" => (
            include_bytes!("../../static/app.js"),
            "text/javascript; charset=utf-8",
        ),
        "nav.js" => (
            include_bytes!("../../static/nav.js"),
            "text/javascript; charset=utf-8",
        ),
        "htmx.min.js" => (
            include_bytes!("../../static/htmx.min.js"),
            "text/javascript; charset=utf-8",
        ),
        "sse.min.js" => (
            include_bytes!("../../static/sse.min.js"),
            "text/javascript; charset=utf-8",
        ),
        "inter.woff2" => (include_bytes!("../../static/inter.woff2"), "font/woff2"),
        "favicon.svg" => (include_bytes!("../../static/favicon.svg"), "image/svg+xml"),
        "apple-touch-icon.png" => (
            include_bytes!("../../static/apple-touch-icon.png"),
            "image/png",
        ),
        "icon-192.png" => (include_bytes!("../../static/icon-192.png"), "image/png"),
        "icon-512.png" => (include_bytes!("../../static/icon-512.png"), "image/png"),
        "icon-maskable-512.png" => (
            include_bytes!("../../static/icon-maskable-512.png"),
            "image/png",
        ),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    (
        [
            (header::CONTENT_TYPE, ctype),
            (header::CACHE_CONTROL, "public, max-age=604800, immutable"),
        ],
        body,
    )
        .into_response()
}
