//! Verlauf: every job with its result.

use askama::Template;
use axum::{
    Router,
    extract::State,
    response::{Html, IntoResponse, Response},
    routing::get,
};

use super::{fmt, pages::Layout, theme::Theme};
use crate::{
    app::AppState,
    db::{self, jobs},
    error::AppResult,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/verlauf", get(page))
}

pub struct Row {
    pub when: String,
    pub what: String,
    pub dur: String,
    pub result: String,
    pub tone: &'static str,
    pub error: Option<String>,
    pub details: Option<String>,
}

#[derive(Template)]
#[template(path = "history.html")]
struct Page {
    layout: Layout,
    rows: Vec<Row>,
}

async fn page(State(s): State<AppState>, theme: Theme) -> AppResult<Response> {
    let now = db::now();
    let rows = jobs::history(&s.db, 200)
        .await?
        .into_iter()
        .map(|j| {
            let what = match j.kind.as_str() {
                jobs::KIND_BACKUP => format!("Backup – {}", j.label),
                jobs::KIND_INIT => "Speicherziel einrichten".into(),
                jobs::KIND_RESTORE => format!("Zurückholen – {}", j.label),
                jobs::KIND_CLEANUP => "Aufräumen".into(),
                jobs::KIND_ROLLOVER => "Speichergrenze".into(),
                _ => "Kennzahlen aktualisieren".into(),
            };
            let (result, tone) = match j.status.as_str() {
                "ok" if j.result.is_some() => (j.result.clone().unwrap_or_default(), "ok"),
                "ok" => (
                    j.data_added.map_or("erfolgreich".into(), |a| {
                        format!("+{} neue Daten", fmt::bytes(a as u64))
                    }),
                    "ok",
                ),
                "failed" => ("fehlgeschlagen".to_string(), "error"),
                "running" => ("läuft".to_string(), "info"),
                _ => ("wartet".to_string(), "muted"),
            };
            Row {
                when: fmt::when(j.started_at.unwrap_or(j.queued_at), now),
                what,
                dur: j
                    .duration_secs()
                    .map(|d| fmt::duration(d as u64))
                    .unwrap_or_default(),
                result,
                tone,
                error: j.error.clone(),
                details: j.stderr.clone().filter(|s| !s.is_empty()),
            }
        })
        .collect();
    let page = Page {
        layout: Layout::new(&s, theme, "history").await?,
        rows,
    };
    Ok(Html(page.render()?).into_response())
}
