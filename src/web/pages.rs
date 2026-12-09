//! Pages behind the login: overview, live status (SSE) and actions.

use std::{convert::Infallible, time::Duration};

use askama::Template;
use axum::{
    Router,
    extract::State,
    http::HeaderMap,
    response::{
        Html, IntoResponse, Redirect, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use futures_util::{Stream, stream};

use super::{fmt, theme::Theme};
use crate::{
    app::AppState,
    config::APP,
    db::{self, jobs},
    engine::RepoState,
    error::AppResult,
    queue::Live,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(overview))
        .route("/overview/details", get(details))
        .route("/events", get(events))
        .route("/backup", post(backup_now))
        .route("/repo/init", post(repo_init))
        .route("/aufbewahrung", get(|s, t| soon(s, t, "retention")))
        .route("/fragmente/speicher", get(storage_box))
}

/// Frame around every page: navigation and storage summary.
pub struct Layout {
    pub app: &'static str,
    pub theme: Theme,
    pub nav: &'static str,
    pub target_name: String,
    pub storage_pct: Option<u8>,
    pub storage_text: String,
}

impl Layout {
    pub async fn new(s: &AppState, theme: Theme, nav: &'static str) -> AppResult<Self> {
        let stats = db::stats::latest(&s.db).await?;
        let quota = s.cfg.storage_quota_bytes;
        let (storage_pct, storage_text) = match (&stats, quota) {
            (Some(st), Some(q)) => (
                Some(percent(st.stored_bytes as u64, q)),
                format!(
                    "{} von {} belegt",
                    fmt::bytes(st.stored_bytes as u64),
                    fmt::bytes(q)
                ),
            ),
            (Some(st), None) => (
                None,
                format!("{} belegt", fmt::bytes(st.stored_bytes as u64)),
            ),
            (None, _) => (None, "Noch keine Daten".into()),
        };
        Ok(Self {
            app: APP,
            theme,
            nav,
            target_name: s.cfg.target_name.clone(),
            storage_pct,
            storage_text,
        })
    }
}

pub fn percent(part: u64, whole: u64) -> u8 {
    if whole == 0 {
        return 0;
    }
    ((part as f64 / whole as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8
}

// ---------------------------------------------------------------------------
// Status card

pub struct StatusView {
    /// ok | running | error | info
    pub tone: &'static str,
    pub title: String,
    pub text: String,
    pub eta: String,
    pub progress: Option<u8>,
    pub details: Option<String>,
    /// (button label, form action)
    pub action: Option<(&'static str, &'static str)>,
}

impl StatusView {
    fn new(tone: &'static str, title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            tone,
            title: title.into(),
            text: text.into(),
            eta: String::new(),
            progress: None,
            details: None,
            action: None,
        }
    }
}

async fn status_view(s: &AppState, live: &Live) -> AppResult<StatusView> {
    let now = db::now();
    if let Some(r) = &live.running {
        let title = match r.kind.as_str() {
            jobs::KIND_BACKUP => format!("Backup läuft – {}", r.label),
            jobs::KIND_INIT => "Speicherziel wird eingerichtet".into(),
            jobs::KIND_RESTORE => format!("{} wird zurückgeholt", r.label),
            jobs::KIND_CLEANUP => "Alte Stände werden aufgeräumt".into(),
            jobs::KIND_ROLLOVER => "Speichergrenze wird geprüft".into(),
            _ => "Kennzahlen werden aktualisiert".into(),
        };
        let mut v = StatusView::new("running", title, "Wird vorbereitet …");
        let verb = if r.kind == jobs::KIND_RESTORE {
            "zurückgeholt"
        } else {
            "geprüft"
        };
        if let Some(p) = &r.progress {
            let elapsed = (now - r.started_at).max(1) as u64;
            let speed = p.bytes_done / elapsed;
            if p.total_bytes == 0 {
                v.progress = Some(0);
                v.text = format!(
                    "Umfang wird ermittelt … · {} {verb}",
                    fmt::bytes(p.bytes_done)
                );
            } else {
                let pct = (p.fraction() * 100.0).floor() as u8;
                v.progress = Some(pct);
                v.text = format!(
                    "{pct} % · {} von {} {verb} · {}/s",
                    fmt::bytes(p.bytes_done),
                    fmt::bytes(p.total_bytes),
                    fmt::bytes(speed),
                );
                if speed > 0 && elapsed >= 10 {
                    let rem = p.total_bytes.saturating_sub(p.bytes_done) / speed;
                    v.eta = format!("noch ca. {}", fmt::duration(rem.max(60)));
                }
            }
        } else if r.kind == jobs::KIND_BACKUP {
            v.progress = Some(0);
        }
        let queued = jobs::queued_count(&s.db).await?;
        if queued > 0 {
            v.text.push_str(&format!(" · danach noch {queued} weitere"));
        }
        return Ok(v);
    }

    match s.queue.repo_state() {
        RepoState::Missing => {
            let mut v = StatusView::new(
                "info",
                "Speicherziel einrichten",
                format!(
                    "Am Speicherziel ({}) gibt es noch kein Backup-Repository. Lege es einmalig an; danach kannst du sichern.",
                    s.cfg.target_name
                ),
            );
            v.action = Some(("Speicherziel einrichten", "/repo/init"));
            return Ok(v);
        }
        RepoState::Error(e) => {
            let mut v = StatusView::new("error", "Speicherziel nicht erreichbar", e.friendly());
            v.details = Some(e.message);
            v.action = Some(("Erneut versuchen", "/backup"));
            return Ok(v);
        }
        RepoState::Unknown | RepoState::Ready => {}
    }

    let last = jobs::recent(&s.db, jobs::KIND_BACKUP, 1).await?.pop();
    let sources = db::sources::enabled(&s.db).await?;
    let Some(last) = last else {
        if sources.is_empty() {
            return Ok(StatusView::new(
                "info",
                "Noch nichts zum Sichern",
                "Lege unter „Was wird gesichert?“ fest, welche Ordner gesichert werden.",
            ));
        }
        return Ok(StatusView::new(
            "info",
            "Noch kein Backup vorhanden",
            "Starte das erste Backup mit „Jetzt sichern“. Es dauert beim ersten Mal am längsten.",
        ));
    };

    if let Some(last) = jobs::failing(&s.db).await?.into_iter().next() {
        let ok = jobs::last_ok(&s.db, jobs::KIND_BACKUP).await?;
        let since = match ok.and_then(|j| j.finished_at) {
            Some(t) => format!(" Letztes erfolgreiches Backup: {}.", fmt::ago(t, now)),
            None => " Es gibt noch kein erfolgreiches Backup.".into(),
        };
        let mut v = StatusView::new(
            "error",
            format!("Backup von „{}“ fehlgeschlagen", last.label),
            format!("{}{since}", last.error.clone().unwrap_or_default()),
        );
        v.details = last.stderr.clone().filter(|s| !s.is_empty());
        v.action = Some(("Erneut versuchen", "/backup"));
        return Ok(v);
    }

    let at = last.finished_at.unwrap_or(last.queued_at);
    let mut parts = vec![format!("Letztes Backup {}", fmt::when_lower(at, now))];
    if let Some(d) = last.duration_secs() {
        parts.push(fmt::duration(d as u64));
    }
    if let Some(a) = last.data_added {
        parts.push(format!("{} neue Daten", fmt::bytes(a as u64)));
    }
    Ok(StatusView::new("ok", "Alles gesichert", parts.join(" · ")))
}

#[derive(Template)]
#[template(path = "_status.html")]
struct StatusCard {
    status: StatusView,
}

// ---------------------------------------------------------------------------
// Overview details: figures, recent runs, Home Assistant

pub struct Metric {
    pub label: &'static str,
    pub value: String,
    pub sub: String,
    pub tone: &'static str,
}

pub struct RunRow {
    pub when: String,
    pub dur: String,
    pub size: String,
    pub tone: &'static str,
}

pub struct Details {
    pub metrics: Vec<Metric>,
    pub runs: Vec<RunRow>,
    pub ha: super::ha::HaSummary,
}

async fn details_view(s: &AppState) -> AppResult<Details> {
    let now = db::now();
    let stats = db::stats::latest(&s.db).await?;
    let sources = db::sources::enabled(&s.db).await?.len();
    let history = db::stats::stored_since(&s.db, now - 30 * 86_400).await?;
    let quota = s.cfg.storage_quota_bytes;
    let dash = || "–".to_string();

    let protected = Metric {
        label: "Gesicherte Daten",
        value: stats
            .as_ref()
            .map_or_else(dash, |st| fmt::bytes(st.protected_bytes as u64)),
        sub: match sources {
            1 => "in 1 Quelle".into(),
            n => format!("in {n} Quellen"),
        },
        tone: "",
    };
    let storage = match (&stats, quota) {
        (Some(st), Some(q)) => Metric {
            label: "Speicher belegt",
            value: format!("{} %", percent(st.stored_bytes as u64, q)),
            sub: forecast(&history, q),
            tone: if percent(st.stored_bytes as u64, q) >= 80 {
                "warn"
            } else {
                ""
            },
        },
        (Some(st), None) => Metric {
            label: "Speicher belegt",
            value: fmt::bytes(st.stored_bytes as u64),
            sub: format!(
                "Kein Kontingent eingestellt ({}STORAGE_QUOTA_GB)",
                crate::config::env_prefix()
            ),
            tone: "",
        },
        (None, _) => Metric {
            label: "Speicher belegt",
            value: dash(),
            sub: "noch keine Daten".into(),
            tone: "",
        },
    };
    let points = Metric {
        label: "Wiederherstellungspunkte",
        value: stats
            .as_ref()
            .map_or_else(dash, |st| fmt::int(st.snapshot_count as u64)),
        sub: match stats.as_ref().and_then(|st| st.oldest_snapshot) {
            Some(t) => format!("ältester vom {}", fmt::date(t, now)),
            None => "noch keine".into(),
        },
        tone: "",
    };
    let restore_test = Metric {
        label: "Letzter Restore-Test",
        value: "Noch nie".into(),
        sub: "automatische Tests folgen".into(),
        tone: "muted",
    };

    let runs = jobs::recent(&s.db, jobs::KIND_BACKUP, 5)
        .await?
        .into_iter()
        .map(|j| RunRow {
            when: fmt::when(j.started_at.unwrap_or(j.queued_at), now),
            dur: j
                .duration_secs()
                .map(|d| fmt::duration(d as u64))
                .unwrap_or_default(),
            size: match (j.status.as_str(), j.data_added) {
                ("ok", Some(a)) => format!("+{}", fmt::bytes(a as u64)),
                ("failed", _) => "fehlgeschlagen".into(),
                _ => String::new(),
            },
            tone: if j.status == "ok" { "ok" } else { "error" },
        })
        .collect();

    Ok(Details {
        metrics: vec![protected, storage, points, restore_test],
        runs,
        ha: super::ha::summary(s).await?,
    })
}

/// Linear projection of the stored size over the last 30 days.
pub fn forecast(history: &[(i64, i64)], quota: u64) -> String {
    let (Some(first), Some(last)) = (history.first(), history.last()) else {
        return "Prognose ab 7 Tagen Verlauf".into();
    };
    if last.1 as u64 >= quota {
        return "Kontingent ist ausgeschöpft".into();
    }
    if last.0 - first.0 < 7 * 86_400 {
        return "Prognose ab 7 Tagen Verlauf".into();
    }
    let n = history.len() as f64;
    let mx = history.iter().map(|p| p.0 as f64).sum::<f64>() / n;
    let my = history.iter().map(|p| p.1 as f64).sum::<f64>() / n;
    let (mut num, mut den) = (0.0, 0.0);
    for (x, y) in history {
        num += (*x as f64 - mx) * (*y as f64 - my);
        den += (*x as f64 - mx).powi(2);
    }
    let per_sec = if den > 0.0 { num / den } else { 0.0 };
    if per_sec <= 0.0 {
        return "Speicherbedarf wächst derzeit nicht".into();
    }
    let months = (quota - last.1 as u64) as f64 / per_sec / (30.44 * 86_400.0);
    match months {
        m if m >= 60.0 => "reicht noch über 5 Jahre".into(),
        m if m < 1.0 => "reicht nur noch wenige Wochen".into(),
        m if m < 1.5 => "reicht noch ca. 1 Monat".into(),
        m => format!("reicht noch ca. {} Monate", m.round() as u64),
    }
}

#[derive(Template)]
#[template(path = "_details.html")]
struct DetailsFragment {
    details: Details,
}

// ---------------------------------------------------------------------------
// Handlers

#[derive(Template)]
#[template(path = "overview.html")]
struct OverviewPage {
    layout: Layout,
    greeting: String,
    status: StatusView,
    details: Details,
}

async fn overview(State(s): State<AppState>, theme: Theme) -> AppResult<Response> {
    let now = db::now();
    let greeting = match &s.cfg.user_name {
        Some(n) => format!("{}, {n}", fmt::greeting(now)),
        None => fmt::greeting(now).to_string(),
    };
    let page = OverviewPage {
        layout: Layout::new(&s, theme, "overview").await?,
        greeting,
        status: status_view(&s, &s.queue.live()).await?,
        details: details_view(&s).await?,
    };
    Ok(Html(page.render()?).into_response())
}

async fn details(State(s): State<AppState>) -> AppResult<Response> {
    let html = DetailsFragment {
        details: details_view(&s).await?,
    }
    .render()?;
    Ok(Html(html).into_response())
}

/// Live status: a `status` event with the card's HTML whenever the running
/// job changes (at most once a second), and `done` when a job finished.
async fn events(State(s): State<AppState>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = s.queue.subscribe();
    let finished = rx.borrow().finished;
    let stream = stream::unfold(
        (s, rx, finished, true),
        |(s, mut rx, mut finished, first)| async move {
            if !first {
                tokio::time::sleep(Duration::from_secs(1)).await;
                rx.changed().await.ok()?;
            }
            let live = rx.borrow_and_update().clone();
            let mut events = Vec::new();
            match status_view(&s, &live).await {
                Ok(v) => match (StatusCard { status: v }).render() {
                    Ok(html) => events.push(Ok(Event::default().event("status").data(html))),
                    Err(e) => tracing::error!(error = ?e, "rendering status"),
                },
                Err(e) => tracing::error!(error = ?e, "status for SSE"),
            }
            if live.finished != finished {
                finished = live.finished;
                events.push(Ok(Event::default().event("done").data("1")));
            }
            Some((stream::iter(events), (s, rx, finished, false)))
        },
    );
    Sse::new(futures_util::StreamExt::flatten(stream)).keep_alive(KeepAlive::default())
}

fn back_home(headers: &HeaderMap) -> Response {
    if headers.contains_key("hx-request") {
        axum::http::StatusCode::NO_CONTENT.into_response()
    } else {
        Redirect::to("/").into_response()
    }
}

async fn backup_now(State(s): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    if matches!(s.queue.repo_state(), RepoState::Error(_)) {
        // "Try again" on a repository error: check it once more first.
        s.queue.enqueue(jobs::KIND_REFRESH, "Kennzahlen").await?;
    }
    let n = s.queue.backup_all().await?;
    tracing::info!(queued = n, "backup requested");
    Ok(back_home(&headers))
}

async fn repo_init(State(s): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    if matches!(s.queue.repo_state(), RepoState::Missing) {
        s.queue.enqueue(jobs::KIND_INIT, "Speicherziel").await?;
    }
    Ok(back_home(&headers))
}

#[derive(Template)]
#[template(path = "soon.html")]
struct SoonPage {
    layout: Layout,
    title: &'static str,
    text: &'static str,
    milestone: u8,
}

async fn soon(State(s): State<AppState>, theme: Theme, nav: &'static str) -> AppResult<Response> {
    let (title, text, milestone) = match nav {
        "restore" => (
            "Datei zurückholen",
            "Hier wählst du bald einen Zeitpunkt, suchst die Datei und holst sie mit einem Klick zurück.",
            3,
        ),
        _ => (
            "Aufbewahrung",
            "Hier legst du bald fest, wie lange alte Stände aufgehoben werden.",
            3,
        ),
    };
    let page = SoonPage {
        layout: Layout::new(&s, theme, nav).await?,
        title,
        text,
        milestone,
    };
    Ok(Html(page.render()?).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    #[test]
    fn forecast_needs_a_week() {
        assert_eq!(forecast(&[], 100), "Prognose ab 7 Tagen Verlauf");
        assert_eq!(
            forecast(&[(0, 10), (3 * DAY, 11)], 100),
            "Prognose ab 7 Tagen Verlauf"
        );
    }

    #[test]
    fn forecast_linear() {
        // 1 GB per day, 300 GB free → about 10 months.
        let h: Vec<(i64, i64)> = (0..=10)
            .map(|d| (d * DAY, 200_000_000_000 + d * 1_000_000_000))
            .collect();
        assert_eq!(forecast(&h, 510_000_000_000), "reicht noch ca. 10 Monate");
        let flat: Vec<(i64, i64)> = (0..=10).map(|d| (d * DAY, 5)).collect();
        assert_eq!(forecast(&flat, 100), "Speicherbedarf wächst derzeit nicht");
        assert_eq!(
            forecast(&[(0, 100), (8 * DAY, 120)], 110),
            "Kontingent ist ausgeschöpft"
        );
    }

    #[test]
    fn percent_rounds_and_clamps() {
        assert_eq!(percent(231, 500), 46);
        assert_eq!(percent(600, 500), 100);
        assert_eq!(percent(1, 0), 0);
    }
}

#[derive(Template)]
#[template(path = "_storage.html")]
struct StorageBox {
    layout: Layout,
}

/// Sidebar storage box, refreshed every minute.
async fn storage_box(State(s): State<AppState>, theme: Theme) -> AppResult<Response> {
    let html = StorageBox {
        layout: Layout::new(&s, theme, "").await?,
    }
    .render()?;
    Ok(Html(html).into_response())
}
