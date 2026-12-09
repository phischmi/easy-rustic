//! Home Assistant page: connection, entities, problem rules, test message.

use askama::Template;
use axum::{
    Form, Router,
    extract::State,
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;

use super::{fmt, pages::Layout, settings::connection_text, theme::Theme};
use crate::{
    app::AppState,
    config::APP,
    db,
    error::AppResult,
    ha::{self, Connection, Facts, entities},
    settings::Settings,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/home-assistant", get(page))
        .route("/home-assistant/test", post(test))
        .route("/home-assistant/entitaet", post(toggle))
        .route("/home-assistant/regeln", post(save_rules))
}

pub struct EntityRow {
    pub id: &'static str,
    pub label: &'static str,
    pub entity_id: String,
    pub value: String,
    pub on: bool,
}

pub struct RuleRow {
    pub key: &'static str,
    pub on: bool,
    /// Text before and after the threshold input; no input when `unit` is empty.
    pub before: &'static str,
    pub value: u32,
    pub unit: &'static str,
    pub later: Option<&'static str>,
}

#[derive(Template)]
#[template(path = "ha.html")]
struct Page {
    layout: Layout,
    app: &'static str,
    connection: (String, &'static str),
    broker: String,
    last_publish: String,
    configured: bool,
    entities: Vec<EntityRow>,
    active: usize,
    rules: Vec<RuleRow>,
    problem_ids: String,
    preview_status: String,
    preview_storage: String,
    reasons: Vec<String>,
    automation: String,
    test_active: bool,
}

fn status_word(f: &Facts) -> &'static str {
    match f.status() {
        "running" => "läuft",
        "error" => "Fehler",
        _ => "ok",
    }
}

pub fn rule_rows(s: &Settings) -> Vec<RuleRow> {
    let r = &s.ha.rules;
    let row = |key, on, before, value, unit, later| RuleRow {
        key,
        on,
        before,
        value,
        unit,
        later,
    };
    vec![
        row(
            "no_backup",
            r.no_backup,
            "Kein erfolgreiches Backup seit",
            r.no_backup_hours,
            "Stunden",
            None,
        ),
        row(
            "backup_failed",
            r.backup_failed,
            "Ein Backup ist fehlgeschlagen",
            0,
            "",
            None,
        ),
        row(
            "storage",
            r.storage,
            "Speicher zu mehr als",
            u32::from(r.storage_pct),
            "% belegt",
            None,
        ),
        row(
            "restore_test_failed",
            r.restore_test_failed,
            "Restore-Test fehlgeschlagen",
            0,
            "",
            Some("ab Meilenstein 4"),
        ),
        row(
            "prune_overdue",
            r.prune_overdue,
            "Aufräumen nicht gelaufen seit",
            r.prune_days,
            "Tagen",
            None,
        ),
        row(
            "rollover_triggered",
            r.rollover_triggered,
            "Speichergrenze hat alte Stände gelöscht",
            0,
            "",
            None,
        ),
        row(
            "rollover_blocked",
            r.rollover_blocked,
            "Speichergrenze wegen auffällig großem Backup ausgesetzt",
            0,
            "",
            None,
        ),
        row(
            "quota_too_small",
            r.quota_too_small,
            "Kontingent reicht trotz Speichergrenze nicht",
            0,
            "",
            None,
        ),
    ]
}

async fn page(State(st): State<AppState>, theme: Theme) -> AppResult<Response> {
    let s = st.settings.get();
    let f = Facts::collect(&st).await?;
    let reasons = ha::problems(&f, &s.ha.rules);
    let now = f.now;
    let storage = f
        .storage_pct()
        .map_or("–".into(), |p| format!("{} %", p.round() as u64));
    let entities: Vec<EntityRow> = entities::ENTITIES
        .iter()
        .map(|e| {
            let value = match e.id {
                "status" => status_word(&f).into(),
                "problem" => if reasons.is_empty() { "aus" } else { "an" }.into(),
                "letztes_backup" => f
                    .last_ok_at
                    .map_or("noch keins".into(), |t| fmt::when_lower(t, now)),
                "speicher_belegt" => storage.clone(),
                "fortschritt" => f.progress_pct.map_or("–".into(), |p| format!("{p} %")),
                "restore_test" => "noch nie".into(),
                "backup_starten" => "Taste".into(),
                "ransomware_verdacht" => if f.rollover_blocked { "an" } else { "aus" }.into(),
                "kontingent_zu_klein" => if f.quota_too_small { "an" } else { "aus" }.into(),
                _ => "aus".into(),
            };
            EntityRow {
                id: e.id,
                label: e.name,
                entity_id: e.entity_id(),
                value,
                on: !s.ha.disabled.iter().any(|d| d == e.id),
            }
        })
        .collect();
    let last_publish = match *st.ha.last_publish.lock().unwrap() {
        Some(t) => format!("letzte Meldung {}", fmt::ago(t, now)),
        None => "noch keine Meldung gesendet".into(),
    };
    let page = Page {
        layout: Layout::new(&st, theme, "ha").await?,
        app: APP,
        connection: connection_text(&st.ha.connection()),
        broker: format!("{}:{}", s.mqtt.host, s.mqtt.port),
        last_publish,
        configured: s.mqtt.configured(),
        active: entities.iter().filter(|e| e.on).count(),
        entities,
        rules: rule_rows(&s),
        problem_ids: format!("binary_sensor.{}_problem", crate::config::HA_KEY),
        preview_status: match f.status() {
            "running" => "Backup läuft".into(),
            "error" => "Fehler".into(),
            _ => match f.last_ok_at {
                Some(t) => format!("Gesichert · {}", fmt::when_lower(t, now)),
                None => "Noch kein Backup".into(),
            },
        },
        preview_storage: storage,
        reasons: reasons.into_iter().map(|r| r.text).collect(),
        automation: entities::example_automation(),
        test_active: st.ha.test_active(now),
    };
    Ok(Html(page.render()?).into_response())
}

async fn test(State(st): State<AppState>) -> AppResult<Response> {
    st.ha.start_test(db::now());
    // Switch it off again after the test period.
    let ha = st.ha.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(ha::TEST_SECONDS as u64 + 1)).await;
        ha.republish.notify_one();
    });
    Ok(Redirect::to("/home-assistant").into_response())
}

#[derive(Deserialize)]
struct ToggleForm {
    id: String,
}

async fn toggle(State(st): State<AppState>, Form(f): Form<ToggleForm>) -> AppResult<Response> {
    if entities::ENTITIES.iter().any(|e| e.id == f.id) {
        st.settings
            .update(|s| {
                if let Some(i) = s.ha.disabled.iter().position(|d| *d == f.id) {
                    s.ha.disabled.remove(i);
                } else {
                    s.ha.disabled.push(f.id);
                }
            })
            .await?;
    }
    Ok(Redirect::to("/home-assistant#entitaeten").into_response())
}

#[derive(Deserialize)]
struct RulesForm {
    no_backup: Option<String>,
    #[serde(default)]
    no_backup_hours: String,
    backup_failed: Option<String>,
    storage: Option<String>,
    #[serde(default)]
    storage_pct: String,
    restore_test_failed: Option<String>,
    prune_overdue: Option<String>,
    #[serde(default)]
    prune_days: String,
    rollover_triggered: Option<String>,
    rollover_blocked: Option<String>,
    quota_too_small: Option<String>,
}

fn num(v: &str, old: u32) -> u32 {
    v.trim().parse().unwrap_or(old)
}

async fn save_rules(State(st): State<AppState>, Form(f): Form<RulesForm>) -> AppResult<Response> {
    st.settings
        .update(|s| {
            let r = &mut s.ha.rules;
            r.no_backup = f.no_backup.is_some();
            r.no_backup_hours = num(&f.no_backup_hours, r.no_backup_hours).clamp(1, 24 * 60);
            r.backup_failed = f.backup_failed.is_some();
            r.storage = f.storage.is_some();
            r.storage_pct = num(&f.storage_pct, u32::from(r.storage_pct)).clamp(1, 100) as u8;
            r.restore_test_failed = f.restore_test_failed.is_some();
            r.prune_overdue = f.prune_overdue.is_some();
            r.prune_days = num(&f.prune_days, r.prune_days).clamp(1, 365);
            r.rollover_triggered = f.rollover_triggered.is_some();
            r.rollover_blocked = f.rollover_blocked.is_some();
            r.quota_too_small = f.quota_too_small.is_some();
        })
        .await?;
    Ok(Redirect::to("/home-assistant#regeln").into_response())
}

/// Short status for the overview card.
pub struct HaSummary {
    pub text: String,
    pub tone: &'static str,
    pub problem: Option<String>,
}

pub async fn summary(st: &AppState) -> AppResult<HaSummary> {
    let s = st.settings.get();
    let f = Facts::collect(st).await?;
    let reasons = ha::problems(&f, &s.ha.rules);
    let (text, tone) = match st.ha.connection() {
        Connection::Connected => ("Verbunden über MQTT".to_string(), "ok"),
        other => connection_text(&other),
    };
    Ok(HaSummary {
        text,
        tone,
        problem: (!reasons.is_empty()).then(|| {
            reasons
                .into_iter()
                .map(|r| r.text)
                .collect::<Vec<_>>()
                .join(" · ")
        }),
    })
}
