//! Einstellungen: MQTT broker, schedule and the paths of the gap banner.

use askama::Template;
use axum::{
    Form, Router,
    extract::{Query, State},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;

use super::{fmt, pages::Layout, theme::Theme};
use crate::{
    app::AppState,
    config::env_prefix,
    error::AppResult,
    ha::Connection,
    scheduler,
    settings::{DEFAULT_SCHEDULE, Settings},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/einstellungen", get(page))
        .route("/einstellungen/mqtt", post(save_mqtt))
        .route("/einstellungen/zeitplan", post(save_schedule))
        .route("/einstellungen/luecken", post(save_gaps))
}

#[derive(Template)]
#[template(path = "settings.html")]
struct Page {
    layout: Layout,
    s: Settings,
    saved: Option<String>,
    error: Option<String>,
    password_set: bool,
    password_env: Option<String>,
    connection: (String, &'static str),
    daily_time: String,
    custom: bool,
    next_run: String,
    gaps: String,
}

#[derive(Deserialize)]
struct PageQuery {
    gespeichert: Option<String>,
    fehler: Option<String>,
}

pub fn connection_text(c: &Connection) -> (String, &'static str) {
    match c {
        Connection::NotConfigured => ("Noch nicht eingerichtet".into(), "muted"),
        Connection::Connecting => ("Verbindung wird aufgebaut …".into(), "info"),
        Connection::Connected => ("Verbunden".into(), "ok"),
        Connection::Failed(e) => (format!("Nicht verbunden: {e}"), "error"),
    }
}

/// "HH:MM" for a daily "M H * * *" schedule.
fn daily_time(expr: &str) -> Option<String> {
    let f: Vec<&str> = expr.split_whitespace().collect();
    match f.as_slice() {
        [m, h, "*", "*", "*"] => {
            let (m, h) = (m.parse::<u32>().ok()?, h.parse::<u32>().ok()?);
            (m < 60 && h < 24).then(|| format!("{h:02}:{m:02}"))
        }
        _ => None,
    }
}

async fn page(
    State(st): State<AppState>,
    theme: Theme,
    Query(q): Query<PageQuery>,
) -> AppResult<Response> {
    let s = st.settings.get();
    let now = chrono::Utc::now();
    let daily = daily_time(&s.schedule);
    let next_run = match scheduler::next_run(&s.schedule, st.cfg.timezone, now) {
        Some(t) => format!(
            "Nächstes Backup: {}",
            fmt::when(t.timestamp(), now.timestamp())
        ),
        None => "Der Zeitplan ist ungültig; es laufen keine automatischen Backups.".into(),
    };
    let page = Page {
        layout: Layout::new(&st, theme, "settings").await?,
        saved: q.gespeichert,
        error: q.fehler,
        password_set: st.settings.mqtt_password().is_some(),
        password_env: st
            .settings
            .mqtt_password_from_env()
            .then(|| format!("{}MQTT_PASSWORD_FILE", env_prefix())),
        connection: connection_text(&st.ha.connection()),
        custom: daily.is_none(),
        daily_time: daily.unwrap_or_else(|| "02:00".into()),
        next_run,
        gaps: s.gap_paths.join("\n"),
        s,
    };
    Ok(Html(page.render()?).into_response())
}

fn back(saved: &str) -> Response {
    Redirect::to(&format!("/einstellungen?gespeichert={saved}")).into_response()
}

fn failed(msg: &str) -> Response {
    let q: String = url_escape(msg);
    Redirect::to(&format!("/einstellungen?fehler={q}")).into_response()
}

fn url_escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Deserialize)]
struct MqttForm {
    #[serde(default)]
    host: String,
    #[serde(default)]
    port: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    clear_password: Option<String>,
    #[serde(default)]
    discovery_prefix: String,
}

async fn save_mqtt(State(st): State<AppState>, Form(f): Form<MqttForm>) -> AppResult<Response> {
    let port = if f.port.trim().is_empty() {
        1883
    } else {
        match f.port.trim().parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => {
                return Ok(failed(
                    "Der Port muss eine Zahl zwischen 1 und 65535 sein, meist 1883.",
                ));
            }
        }
    };
    let host = f
        .host
        .trim()
        .trim_start_matches("mqtt://")
        .trim_end_matches('/')
        .to_string();
    if host.contains(['/', ' ']) {
        return Ok(failed(
            "Gib beim Broker nur den Namen oder die IP-Adresse an, z. B. 192.168.1.10.",
        ));
    }
    st.settings
        .update(|s| {
            s.mqtt.host = host;
            s.mqtt.port = port;
            s.mqtt.username = f.username.trim().to_string();
            if f.clear_password.is_some() {
                s.mqtt.password = None;
            } else if !f.password.is_empty() {
                s.mqtt.password = Some(f.password);
            }
            let prefix = f.discovery_prefix.trim().trim_matches('/');
            s.mqtt.discovery_prefix = if prefix.is_empty() {
                "homeassistant".into()
            } else {
                prefix.to_string()
            };
        })
        .await?;
    Ok(back("mqtt"))
}

#[derive(Deserialize)]
struct ScheduleForm {
    #[serde(default)]
    mode: String,
    #[serde(default)]
    time: String,
    #[serde(default)]
    cron: String,
}

async fn save_schedule(
    State(st): State<AppState>,
    Form(f): Form<ScheduleForm>,
) -> AppResult<Response> {
    let expr =
        if f.mode == "custom" {
            f.cron.trim().to_string()
        } else {
            match f.time.split_once(':').and_then(|(h, m)| {
                Some((h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?))
            }) {
                Some((h, m)) if h < 24 && m < 60 => format!("{m} {h} * * *"),
                _ => DEFAULT_SCHEDULE.into(),
            }
        };
    if scheduler::parse(&expr).is_none() {
        return Ok(failed(
            "Der Cron-Ausdruck ist ungültig. Beispiel: „0 2 * * *“ für jede Nacht um 02:00 Uhr.",
        ));
    }
    st.settings.update(|s| s.schedule = expr).await?;
    Ok(back("zeitplan"))
}

#[derive(Deserialize)]
struct GapsForm {
    #[serde(default)]
    gaps: String,
}

async fn save_gaps(State(st): State<AppState>, Form(f): Form<GapsForm>) -> AppResult<Response> {
    let paths = f
        .gaps
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    st.settings.update(|s| s.gap_paths = paths).await?;
    Ok(back("luecken"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_times() {
        assert_eq!(daily_time("0 2 * * *").as_deref(), Some("02:00"));
        assert_eq!(daily_time("5 23 * * *").as_deref(), Some("23:05"));
        assert_eq!(daily_time("0 2 * * 0"), None);
        assert_eq!(url_escape("a b/ä"), "a%20b%2F%C3%A4");
    }
}
