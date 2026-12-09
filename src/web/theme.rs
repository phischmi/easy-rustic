//! Light/dark theme: "system" follows the device; the choice is a cookie so
//! the server can set `data-theme` on `<html>` and nothing flickers.

use axum::{
    Form,
    extract::FromRequestParts,
    http::{HeaderMap, HeaderValue, header, request::Parts},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;

pub const COOKIE: &str = "theme";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    fn parse(s: &str) -> Self {
        match s {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    /// Value for `data-theme`, if the user picked one.
    pub fn attr(self) -> Option<&'static str> {
        (self != Theme::System).then(|| self.as_str())
    }

    /// Next step of the toggle without JavaScript, where the device
    /// scheme is unknown.
    pub fn next(self) -> Self {
        match self {
            Theme::System => Theme::Light,
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::System,
        }
    }
}

impl crate::i18n::Tr {
    pub fn theme_name(&self, th: &Theme) -> &'static str {
        match th {
            Theme::System => self.theme_system,
            Theme::Light => self.theme_light,
            Theme::Dark => self.theme_dark,
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Theme {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(super::cookie(&parts.headers, COOKIE)
            .map(|v| Theme::parse(&v))
            .unwrap_or(Theme::System))
    }
}

#[derive(Deserialize)]
pub struct ThemeForm {
    theme: String,
}

/// Fallback without JavaScript: store the choice and go back.
pub async fn set(headers: HeaderMap, Form(f): Form<ThemeForm>) -> Response {
    let t = Theme::parse(&f.theme);
    let back = super::referer_path(&headers).unwrap_or_else(|| "/".into());
    let mut resp = Redirect::to(&back).into_response();
    let c = format!(
        "{COOKIE}={}; Path=/; Max-Age=31536000; SameSite=Strict",
        t.as_str()
    );
    if let Ok(v) = HeaderValue::from_str(&c) {
        resp.headers_mut().append(header::SET_COOKIE, v);
    }
    resp
}
