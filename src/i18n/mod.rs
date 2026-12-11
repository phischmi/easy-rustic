//! UI languages. Every language is one file with a complete [`Tr`] table, so
//! a missing text is a compile error. To add one: copy `en.rs`, translate
//! it, and add a variant to [`Lang`].
//!
//! The language of a request is kept in a task-local, so formatting helpers
//! and views need no extra parameter. Outside a request (jobs, MQTT) the
//! caller picks the language with [`Lang::scope`]; without one it is English.

mod de;
mod en;
mod tr;

use std::future::Future;

use axum::{
    Form,
    extract::{FromRequestParts, Request},
    http::{HeaderMap, HeaderValue, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};
use serde::{Deserialize, Serialize};

pub use tr::{Msg, Tr};

pub const COOKIE: &str = "lang";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    De,
    #[default]
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::De, Lang::En];

    pub fn code(self) -> &'static str {
        match self {
            Lang::De => "de",
            Lang::En => "en",
        }
    }

    /// The language's own name, for the switch.
    /// The language the toggle switches to.
    pub fn other(self) -> Lang {
        match self {
            Lang::De => Lang::En,
            Lang::En => Lang::De,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::De => "Deutsch",
            Lang::En => "English",
        }
    }

    pub fn tr(self) -> &'static Tr {
        match self {
            Lang::De => &de::TR,
            Lang::En => &en::TR,
        }
    }

    pub fn parse(s: &str) -> Option<Lang> {
        let s = s.trim().to_ascii_lowercase();
        Lang::ALL
            .into_iter()
            .find(|l| s == l.code() || s.starts_with(&format!("{}-", l.code())))
    }

    /// Cookie first, then the browser's preference, else English.
    pub fn from_headers(h: &HeaderMap) -> Lang {
        crate::web::cookie(h, COOKIE)
            .and_then(|v| Lang::parse(&v))
            .or_else(|| {
                h.get(header::ACCEPT_LANGUAGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(from_accept_language)
            })
            .unwrap_or_default()
    }

    /// Run `f` with this language.
    pub fn scope<F: Future>(self, f: F) -> impl Future<Output = F::Output> {
        LANG.scope(self, f)
    }
}

tokio::task_local! {
    static LANG: Lang;
}

#[cfg(test)]
impl Lang {
    /// Run `f` with this language, for synchronous tests.
    pub fn with<R>(self, f: impl FnOnce() -> R) -> R {
        LANG.sync_scope(self, f)
    }
}

/// Language of the current request or job.
pub fn lang() -> Lang {
    LANG.try_with(|l| *l).unwrap_or_default()
}

/// Texts in the current language.
pub fn t() -> &'static Tr {
    lang().tr()
}

/// First supported language in an Accept-Language header, by q-value.
fn from_accept_language(v: &str) -> Option<Lang> {
    let mut best: Option<(f32, Lang)> = None;
    for part in v.split(',') {
        let mut it = part.split(';');
        let tag = it.next().unwrap_or("");
        let q = it
            .find_map(|p| p.trim().strip_prefix("q="))
            .and_then(|q| q.parse::<f32>().ok())
            .unwrap_or(1.0);
        if let Some(l) = Lang::parse(tag)
            && q > 0.0
            && best.is_none_or(|(bq, _)| q > bq)
        {
            best = Some((q, l));
        }
    }
    best.map(|(_, l)| l)
}

impl<S: Send + Sync> FromRequestParts<S> for Lang {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Lang::from_headers(&parts.headers))
    }
}

/// Middleware: handle the request in the browser's language.
pub async fn scope(req: Request, next: Next) -> Response {
    Lang::from_headers(req.headers()).scope(next.run(req)).await
}

#[derive(Deserialize)]
pub struct LangForm {
    lang: String,
}

/// `POST /lang`: remember the choice and go back.
pub async fn set(headers: HeaderMap, Form(f): Form<LangForm>) -> Response {
    let l = Lang::parse(&f.lang).unwrap_or_default();
    let back = crate::web::referer_path(&headers).unwrap_or_else(|| "/".into());
    let mut resp = Redirect::to(&back).into_response();
    let c = format!(
        "{COOKIE}={}; Path=/; Max-Age=31536000; SameSite=Strict",
        l.code()
    );
    if let Ok(v) = HeaderValue::from_str(&c) {
        resp.headers_mut().append(header::SET_COOKIE, v);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_language() {
        assert_eq!(
            from_accept_language("en-US,en;q=0.9,de;q=0.8"),
            Some(Lang::En)
        );
        assert_eq!(
            from_accept_language("fr-FR, de;q=0.7, en;q=0.5"),
            Some(Lang::De)
        );
        assert_eq!(from_accept_language("en;q=0.4, de-AT"), Some(Lang::De));
        assert_eq!(from_accept_language("fr"), None);
        assert_eq!(Lang::parse("english"), None);
    }

    #[tokio::test]
    async fn scope_sets_the_language() {
        assert_eq!(lang(), Lang::En);
        assert_eq!(Lang::De.scope(async { lang() }).await, Lang::De);
    }
}
