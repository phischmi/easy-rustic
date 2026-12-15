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
    i18n::{Lang, Tr, t},
    queue::Live,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(overview))
        .route("/overview/details", get(details))
        .route("/events", get(events))
        .route("/backup", post(backup_now))
        .route("/repo/init", post(repo_init))
}

/// Frame around every page: navigation, theme and language.
pub struct Layout {
    pub t: &'static Tr,
    pub lang: Lang,
    pub app: &'static str,
    pub theme: Theme,
    pub nav: &'static str,
}

impl Layout {
    pub async fn new(_s: &AppState, theme: Theme, nav: &'static str) -> AppResult<Self> {
        Ok(Self {
            t: t(),
            lang: crate::i18n::lang(),
            app: APP,
            theme,
            nav,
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
    /// (button label, link)
    pub link: Option<(&'static str, &'static str)>,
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
            link: None,
        }
    }
}

async fn status_view(s: &AppState, live: &Live) -> AppResult<StatusView> {
    let now = db::now();
    let t = t();
    if let Some(r) = &live.running {
        let title = match r.kind.as_str() {
            jobs::KIND_BACKUP => (t.st_backup_running)(&r.label),
            jobs::KIND_INIT => t.st_init_running.into(),
            jobs::KIND_RESTORE => (t.st_restore_running)(&r.label),
            jobs::KIND_CLEANUP => t.st_cleanup_running.into(),
            jobs::KIND_ROLLOVER => t.st_rollover_running.into(),
            _ => t.st_refresh_running.into(),
        };
        let mut v = StatusView::new("running", title, t.st_preparing);
        let restoring = r.kind == jobs::KIND_RESTORE;
        if let Some(p) = &r.progress {
            let elapsed = (now - r.started_at).max(1) as u64;
            let speed = p.bytes_done / elapsed;
            if p.total_bytes == 0 {
                v.progress = Some(0);
                v.text = (t.st_measuring)(&fmt::bytes(p.bytes_done), restoring);
            } else {
                let pct = (p.fraction() * 100.0).floor() as u8;
                v.progress = Some(pct);
                v.text = (t.st_progress)(
                    pct,
                    &fmt::bytes(p.bytes_done),
                    &fmt::bytes(p.total_bytes),
                    &fmt::bytes(speed),
                    restoring,
                );
                if speed > 0 && elapsed >= 10 {
                    let rem = p.total_bytes.saturating_sub(p.bytes_done) / speed;
                    v.eta = (t.st_eta)(&fmt::duration(rem.max(60)));
                }
            }
        } else if r.kind == jobs::KIND_BACKUP {
            v.progress = Some(0);
        }
        let queued = jobs::queued_count(&s.db).await?;
        if queued > 0 {
            v.text.push_str(&(t.st_queued)(queued));
        }
        return Ok(v);
    }

    match s.queue.repo_state() {
        RepoState::NotConfigured => {
            let mut v = StatusView::new("info", t.st_no_target, t.st_no_target_text);
            v.link = Some((t.st_enter_target, "/settings#storage"));
            return Ok(v);
        }
        RepoState::Missing => {
            let mut v = StatusView::new("info", t.st_setup, (t.st_setup_text)(&s.target_name()));
            v.action = Some((t.st_setup, "/repo/init"));
            return Ok(v);
        }
        RepoState::Error(e) => {
            let mut v = StatusView::new("error", t.st_unreachable, e.friendly());
            v.details = Some(e.message);
            v.action = Some((t.retry, "/backup"));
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
                t.st_no_sources,
                t.st_no_sources_text,
            ));
        }
        return Ok(StatusView::new("info", t.st_no_backup, t.st_no_backup_text));
    };

    if let Some(last) = jobs::failing(&s.db).await?.into_iter().next() {
        let ok = jobs::last_ok(&s.db, jobs::KIND_BACKUP).await?;
        let since = match ok.and_then(|j| j.finished_at) {
            Some(at) => (t.st_last_ok)(&fmt::ago(at, now)),
            None => t.st_no_ok_yet.into(),
        };
        let error = last.error.as_deref().map(jobs::text).unwrap_or_default();
        let mut v = StatusView::new(
            "error",
            (t.st_failed)(&last.label),
            format!("{error} {since}"),
        );
        v.details = last.stderr.clone().filter(|s| !s.is_empty());
        v.action = Some((t.retry, "/backup"));
        return Ok(v);
    }

    Ok(StatusView::new(
        "ok",
        t.st_all_safe,
        run_summary(&jobs::last_run(&s.db).await?, &last, now),
    ))
}

/// "Last backup today at 03:11 · 6 sources · 12 min · 21 MB new data" over
/// all backups of the last run; `last` stands in when the run is empty.
fn run_summary(run: &[jobs::Job], last: &jobs::Job, now: i64) -> String {
    let t = t();
    let run = if run.is_empty() {
        std::slice::from_ref(last)
    } else {
        run
    };
    let at = run
        .iter()
        .map(|j| j.finished_at.unwrap_or(j.queued_at))
        .max()
        .unwrap_or(last.queued_at);
    let mut parts = vec![(t.st_last_backup)(&fmt::when_lower(at, now))];
    let mut sources: Vec<i64> = run.iter().filter_map(|j| j.source_id).collect();
    sources.sort_unstable();
    sources.dedup();
    if sources.len() > 1 {
        parts.push((t.st_sources)(sources.len()));
    }
    let durations: Vec<i64> = run.iter().filter_map(jobs::Job::duration_secs).collect();
    if !durations.is_empty() {
        parts.push(fmt::duration(durations.iter().sum::<i64>().max(0) as u64));
    }
    let added: Vec<i64> = run.iter().filter_map(|j| j.data_added).collect();
    if !added.is_empty() {
        parts.push((t.new_data)(&fmt::bytes(
            added.iter().sum::<i64>().max(0) as u64
        )));
    }
    parts.join(" · ")
}

#[derive(Template)]
#[template(path = "_status.html")]
struct StatusCard {
    t: &'static Tr,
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
    /// The source's name.
    pub name: String,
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
    let t = t();

    let protected = Metric {
        label: t.m_protected,
        value: stats
            .as_ref()
            .map_or_else(dash, |st| fmt::bytes(st.protected_bytes as u64)),
        sub: (t.m_in_sources)(sources),
        tone: "",
    };
    let storage = match (&stats, quota) {
        (Some(st), Some(q)) => Metric {
            label: t.storage_used,
            value: format!("{} %", percent(st.stored_bytes as u64, q)),
            sub: forecast(&history, q),
            tone: if percent(st.stored_bytes as u64, q) >= 80 {
                "warn"
            } else {
                ""
            },
        },
        (Some(st), None) => Metric {
            label: t.storage_used,
            value: fmt::bytes(st.stored_bytes as u64),
            sub: (t.m_no_quota)(&format!("{}STORAGE_QUOTA_GB", crate::config::env_prefix())),
            tone: "",
        },
        (None, _) => Metric {
            label: t.storage_used,
            value: dash(),
            sub: t.m_no_data.into(),
            tone: "",
        },
    };
    let points = Metric {
        label: t.m_points,
        value: stats
            .as_ref()
            .map_or_else(dash, |st| fmt::int(st.snapshot_count as u64)),
        sub: match stats.as_ref().and_then(|st| st.oldest_snapshot) {
            Some(at) => (t.m_oldest)(&fmt::date(at, now)),
            None => t.m_none_yet.into(),
        },
        tone: "",
    };
    let set = s.settings.get();
    let next_test = crate::scheduler::next_run(
        &set.restore_test_schedule,
        s.cfg.timezone,
        chrono::Utc::now(),
    )
    .map(|d| (t.m_next_test)(&fmt::date(d.timestamp(), now)));
    let restore_test = match jobs::last_done(&s.db, jobs::KIND_RESTORE_TEST).await? {
        Some(j) => Metric {
            label: t.m_restore_test,
            value: if j.status == "ok" {
                t.m_test_passed
            } else {
                t.failed
            }
            .into(),
            sub: fmt::when(j.finished_at.unwrap_or(j.queued_at), now),
            tone: if j.status == "ok" { "ok" } else { "error" },
        },
        None => Metric {
            label: t.m_restore_test,
            value: t.never.into(),
            sub: next_test.unwrap_or_else(|| t.m_test_off.into()),
            tone: "muted",
        },
    };

    let runs = jobs::recent(&s.db, jobs::KIND_BACKUP, 5)
        .await?
        .into_iter()
        .map(|j| RunRow {
            when: fmt::when(j.started_at.unwrap_or(j.queued_at), now),
            name: j.label.clone(),
            dur: j
                .duration_secs()
                .map(|d| fmt::duration(d as u64))
                .unwrap_or_default(),
            size: match (j.status.as_str(), j.data_added) {
                ("ok", Some(a)) => format!("+{}", fmt::bytes(a as u64)),
                ("failed", _) => t.failed.into(),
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
    let t = t();
    let (Some(first), Some(last)) = (history.first(), history.last()) else {
        return t.fc_needs_week.into();
    };
    if last.1 as u64 >= quota {
        return t.fc_exhausted.into();
    }
    if last.0 - first.0 < 7 * 86_400 {
        return t.fc_needs_week.into();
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
        return t.fc_not_growing.into();
    }
    let months = (quota - last.1 as u64) as f64 / per_sec / (30.44 * 86_400.0);
    match months {
        m if m >= 60.0 => t.fc_years.into(),
        m if m < 1.0 => t.fc_weeks.into(),
        m => (t.fc_months)(m.round() as u64),
    }
}

#[derive(Template)]
#[template(path = "_details.html")]
struct DetailsFragment {
    t: &'static Tr,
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
        t: t(),
        details: details_view(&s).await?,
    }
    .render()?;
    Ok(Html(html).into_response())
}

/// Live status: a `status` event with the card's HTML whenever the running
/// job changes (at most once a second), and `done` when a job finished.
async fn events(
    State(s): State<AppState>,
    lang: Lang,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = s.queue.subscribe();
    let finished = rx.borrow().finished;
    let stream = stream::unfold(
        (s, rx, finished, true),
        move |(s, mut rx, mut finished, first)| async move {
            if !first {
                tokio::time::sleep(Duration::from_secs(1)).await;
                rx.changed().await.ok()?;
            }
            let live = rx.borrow_and_update().clone();
            let mut events = Vec::new();
            // The stream runs after the request, outside its language scope.
            let card = lang
                .scope(async {
                    let status = status_view(&s, &live).await?;
                    Ok::<_, anyhow::Error>(StatusCard { t: t(), status }.render()?)
                })
                .await;
            match card {
                Ok(html) => events.push(Ok(Event::default().event("status").data(html))),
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
    if matches!(s.queue.repo_state(), RepoState::NotConfigured) {
        return Ok(if headers.contains_key("hx-request") {
            let mut r = axum::http::StatusCode::NO_CONTENT.into_response();
            r.headers_mut().insert(
                "hx-redirect",
                axum::http::HeaderValue::from_static("/settings#storage"),
            );
            r
        } else {
            Redirect::to("/settings#storage").into_response()
        });
    }
    if matches!(s.queue.repo_state(), RepoState::Error(_)) {
        // "Try again" on a repository error: check it once more first.
        s.queue.enqueue(jobs::KIND_REFRESH, "figures").await?;
    }
    let n = s.queue.backup_all().await?;
    tracing::info!(queued = n, "backup requested");
    Ok(back_home(&headers))
}

async fn repo_init(State(s): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    if matches!(s.queue.repo_state(), RepoState::Missing) {
        s.queue.enqueue(jobs::KIND_INIT, "storage target").await?;
    }
    Ok(back_home(&headers))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    #[test]
    fn forecast_needs_a_week() {
        // Checks the German texts; the default language is English.
        crate::i18n::Lang::De.with(|| {
            assert_eq!(forecast(&[], 100), "Prognose ab 7 Tagen Verlauf");
            assert_eq!(
                forecast(&[(0, 10), (3 * DAY, 11)], 100),
                "Prognose ab 7 Tagen Verlauf"
            );
        })
    }

    #[test]
    fn forecast_linear() {
        // Checks the German texts; the default language is English.
        crate::i18n::Lang::De.with(|| {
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
        })
    }

    #[test]
    fn summary_covers_the_whole_run() {
        let job = |id, source, started, finished, added| jobs::Job {
            id,
            kind: jobs::KIND_BACKUP.into(),
            source_id: Some(source),
            label: String::new(),
            status: "ok".into(),
            queued_at: 0,
            started_at: Some(started),
            finished_at: Some(finished),
            snapshot_id: None,
            files_processed: None,
            bytes_processed: None,
            data_added: Some(added),
            error: None,
            stderr: None,
            payload: None,
            result: None,
        };
        let run = [
            job(1, 1, 0, 120, 1_000_000),
            job(2, 2, 120, 300, 20_000_000),
            job(3, 3, 300, 360, 0),
        ];
        crate::i18n::Lang::De.with(|| {
            let s = run_summary(&run, &run[2], 400);
            assert!(
                s.ends_with(" · 3 Quellen · 6 Min · 21 MB neue Daten"),
                "{s}"
            );
            let one = run_summary(&[], &run[0], 400);
            assert!(one.ends_with(" · 2 Min · 1,0 MB neue Daten"), "{one}");
        })
    }

    #[test]
    fn percent_rounds_and_clamps() {
        assert_eq!(percent(231, 500), 46);
        assert_eq!(percent(600, 500), 100);
        assert_eq!(percent(1, 0), 0);
    }
}
