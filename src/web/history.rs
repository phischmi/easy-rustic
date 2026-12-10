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
    let t = crate::i18n::t();
    let rows = jobs::history(&s.db, 200)
        .await?
        .into_iter()
        .map(|j| {
            let what = match j.kind.as_str() {
                jobs::KIND_BACKUP => format!("{} – {}", t.h_backup, j.label),
                jobs::KIND_INIT => t.st_setup.into(),
                jobs::KIND_RESTORE => format!("{} – {}", t.h_restore, j.label),
                jobs::KIND_CLEANUP => t.h_cleanup.into(),
                jobs::KIND_ROLLOVER => t.h_rollover.into(),
                jobs::KIND_RESTORE_TEST => t.h_restore_test.into(),
                jobs::KIND_COPY => t.h_copy.into(),
                jobs::KIND_COPY_CLEANUP => t.h_copy_cleanup.into(),
                _ => t.h_refresh.into(),
            };
            let (result, tone) = match (j.status.as_str(), &j.result) {
                ("ok", Some(r)) => (jobs::text(r), "ok"),
                ("ok", None) => (
                    j.data_added.map_or(t.h_ok.into(), |a| {
                        format!("+{}", (t.new_data)(&fmt::bytes(a as u64)))
                    }),
                    "ok",
                ),
                ("failed", _) => (t.failed.to_string(), "error"),
                ("running", _) => (t.h_running.to_string(), "info"),
                _ => (t.h_waiting.to_string(), "muted"),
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
                error: j.error.as_deref().map(jobs::text),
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
