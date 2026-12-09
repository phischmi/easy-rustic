//! Login for the single user. The password hash (argon2) comes from the
//! environment; sessions are random cookies stored as SHA-256 in SQLite,
//! `HttpOnly`, `SameSite=Strict` and `Secure` whenever the page is served
//! over HTTPS (see [`secure`]).

use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier},
};
use askama::Template;
use axum::{
    Form,
    extract::{Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};
use serde::Deserialize;

use crate::{
    app::AppState,
    config::APP,
    db,
    error::{AppError, AppResult},
    web::theme::Theme,
};

const MAX_FAILURES: usize = 10;
const WINDOW: Duration = Duration::from_secs(15 * 60);
const FAIL_DELAY: Duration = Duration::from_millis(700);

pub fn cookie_name() -> String {
    format!("{}_session", APP.replace('-', "_"))
}

/// Failed attempts (global: there is one user).
#[derive(Default)]
pub struct LoginGuard {
    failures: Mutex<VecDeque<Instant>>,
}

impl LoginGuard {
    fn locked_for(&self) -> Option<u64> {
        let mut f = self.failures.lock().unwrap();
        while f.front().is_some_and(|t| t.elapsed() >= WINDOW) {
            f.pop_front();
        }
        (f.len() >= MAX_FAILURES).then(|| WINDOW.saturating_sub(f[0].elapsed()).as_secs() + 1)
    }

    fn record_failure(&self) {
        self.failures.lock().unwrap().push_back(Instant::now());
    }

    fn reset(&self) {
        self.failures.lock().unwrap().clear();
    }
}

pub fn hash_password(pw: &str) -> Result<String> {
    let mut salt = [0u8; 16];
    rand::fill(&mut salt[..]);
    Ok(Argon2::default()
        .hash_password_with_salt(pw.as_bytes(), &salt)
        .map_err(|e| anyhow!("hashing password: {e}"))?
        .to_string())
}

fn verify(pw: &str, phc: &str) -> bool {
    Argon2::default()
        .verify_password(pw.as_bytes(), phc)
        .is_ok()
}

pub fn session_cookie(h: &HeaderMap) -> Option<String> {
    let name = cookie_name();
    crate::web::cookie(h, &name).filter(|v| !v.is_empty())
}

/// Whether the session cookie gets `Secure`. A public URL decides; without
/// one, the request does: behind a TLS proxy (Traefik sets
/// `X-Forwarded-Proto: https`) yes, a direct `http://` request in the LAN no,
/// since browsers drop `Secure` cookies there and login would loop.
fn secure(s: &AppState, h: &HeaderMap) -> bool {
    s.cfg.secure_cookies.unwrap_or_else(|| {
        h.get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"))
    })
}

fn set_cookie(resp: &mut Response, secure: bool, value: &str, max_age: i64) {
    let secure = if secure { "; Secure" } else { "" };
    let c = format!(
        "{}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Strict{secure}",
        cookie_name()
    );
    if let Ok(v) = HeaderValue::from_str(&c) {
        resp.headers_mut().append(header::SET_COOKIE, v);
    }
}

/// Local path to continue to after login; never another origin.
fn safe_next(next: Option<&str>) -> String {
    next.filter(|p| {
        p.starts_with('/')
            && !p.starts_with("//")
            && !p.contains('\\')
            && p.len() < 2048
            && !p.starts_with("/login")
            && !p.starts_with("/logout")
    })
    .unwrap_or("/")
    .to_string()
}

pub async fn require_login(State(s): State<AppState>, req: Request, next: Next) -> Response {
    if let Some(token) = session_cookie(req.headers()) {
        match db::sessions::validate(&s.db, &token).await {
            Ok(Some(refreshed)) => {
                let secure = secure(&s, req.headers());
                let mut resp = next.run(req).await;
                if refreshed {
                    set_cookie(&mut resp, secure, &token, db::sessions::IDLE_SECS);
                }
                return resp;
            }
            Ok(None) => {}
            Err(e) => return AppError::Internal(e).into_response(),
        }
    }
    let h = req.headers();
    let is_get = req.method() == Method::GET;
    // A link from another site (e.g. Home Assistant) arrives without the
    // SameSite=Strict cookie. Reloading the page from here sends it.
    if is_get
        && h.get("sec-fetch-site").and_then(|v| v.to_str().ok()) == Some("cross-site")
        && h.get("sec-fetch-mode").and_then(|v| v.to_str().ok()) == Some("navigate")
    {
        return Html(
            "<!doctype html><meta charset=utf-8><meta http-equiv=refresh content=0><title>…</title>",
        )
        .into_response();
    }
    if !is_get || h.contains_key("hx-request") {
        let mut resp = StatusCode::UNAUTHORIZED.into_response();
        resp.headers_mut()
            .insert("hx-redirect", HeaderValue::from_static("/login"));
        return resp;
    }
    let path = req.uri().path_and_query().map(|p| p.as_str());
    let next = safe_next(path);
    if next == "/" {
        Redirect::to("/login").into_response()
    } else {
        let q: String = form_urlencoded(&next);
        Redirect::to(&format!("/login?next={q}")).into_response()
    }
}

fn form_urlencoded(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Template)]
#[template(path = "login.html")]
struct LoginPage {
    t: &'static crate::i18n::Tr,
    lang: crate::i18n::Lang,
    theme: Theme,
    error: Option<String>,
    next: String,
}

fn render(
    theme: Theme,
    error: Option<String>,
    next: String,
    status: StatusCode,
) -> AppResult<Response> {
    let html = LoginPage {
        t: crate::i18n::t(),
        lang: crate::i18n::lang(),
        theme,
        error,
        next,
    }
    .render()?;
    Ok((status, Html(html)).into_response())
}

#[derive(Debug, Deserialize)]
pub struct NextQuery {
    next: Option<String>,
}

pub async fn login_get(
    State(s): State<AppState>,
    theme: Theme,
    headers: HeaderMap,
    Query(q): Query<NextQuery>,
) -> AppResult<Response> {
    let next = safe_next(q.next.as_deref());
    if let Some(t) = session_cookie(&headers)
        && db::sessions::validate(&s.db, &t).await?.is_some()
    {
        return Ok(Redirect::to(&next).into_response());
    }
    render(theme, None, next, StatusCode::OK)
}

#[derive(Debug, Deserialize)]
pub struct LoginForm {
    #[serde(default)]
    password: String,
    next: Option<String>,
}

pub async fn login_post(
    State(s): State<AppState>,
    theme: Theme,
    headers: HeaderMap,
    Form(f): Form<LoginForm>,
) -> AppResult<Response> {
    let next = safe_next(f.next.as_deref());
    if let Some(secs) = s.login.locked_for() {
        let msg = (crate::i18n::t().login_locked)(secs.div_ceil(60));
        return render(theme, Some(msg), next, StatusCode::TOO_MANY_REQUESTS);
    }
    let phc = s.cfg.admin_password_hash.0.clone();
    let ok = tokio::task::spawn_blocking(move || verify(&f.password, &phc))
        .await
        .map_err(anyhow::Error::from)?;
    if !ok {
        s.login.record_failure();
        tracing::warn!("failed login");
        tokio::time::sleep(FAIL_DELAY).await;
        let msg = crate::i18n::t().login_failed.to_string();
        return render(theme, Some(msg), next, StatusCode::UNAUTHORIZED);
    }
    s.login.reset();
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let token = db::sessions::create(&s.db, ua).await?;
    let mut resp = Redirect::to(&next).into_response();
    set_cookie(
        &mut resp,
        secure(&s, &headers),
        &token,
        db::sessions::IDLE_SECS,
    );
    Ok(resp)
}

pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    if let Some(t) = session_cookie(&headers) {
        db::sessions::delete(&s.db, &t).await?;
    }
    let mut resp = Redirect::to("/login").into_response();
    set_cookie(&mut resp, secure(&s, &headers), "", 0);
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_roundtrip() {
        let h = hash_password("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify("correct horse battery", &h));
        assert!(!verify("correct horse batterie", &h));
        assert!(!verify("x", "not a hash"));
    }

    #[test]
    fn next_is_local_only() {
        assert_eq!(safe_next(Some("/x?a=1")), "/x?a=1");
        assert_eq!(safe_next(Some("//evil.example")), "/");
        assert_eq!(safe_next(Some("https://evil.example")), "/");
        assert_eq!(safe_next(Some("/\\evil")), "/");
        assert_eq!(safe_next(None), "/");
    }

    #[test]
    fn lockout_after_failures() {
        let g = LoginGuard::default();
        for _ in 0..MAX_FAILURES {
            g.record_failure();
        }
        assert!(g.locked_for().is_some());
        g.reset();
        assert!(g.locked_for().is_none());
    }
}
