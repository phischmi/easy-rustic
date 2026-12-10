//! Einstellungen: storage target, MQTT broker, schedule and the paths of
//! the gap banner.

use askama::Template;
use axum::{
    Form, Router,
    extract::{Multipart, Query, State},
    http::{HeaderValue, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;

use super::{fmt, pages::Layout, theme::Theme};
use crate::{
    app::AppState,
    config::env_prefix,
    db,
    engine::RepoState,
    error::AppResult,
    ha::Connection,
    i18n::t,
    scheduler,
    settings::{DEFAULT_SCHEDULE, Settings},
    transfer,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/einstellungen", get(page))
        .route("/einstellungen/speicherziel", post(save_storage))
        .route("/einstellungen/zweitkopie", post(save_copy))
        .route("/einstellungen/mqtt", post(save_mqtt))
        .route("/einstellungen/zeitplan", post(save_schedule))
        .route("/einstellungen/restore-test", post(save_restore_test))
        .route("/einstellungen/restore-test/jetzt", post(restore_test_now))
        .route("/einstellungen/luecken", post(save_gaps))
        .route("/einstellungen/ausnahmen", post(save_excludes))
        .route("/einstellungen/bandbreite", post(save_bandwidth))
        .route("/einstellungen/export", get(export))
        .route("/einstellungen/import", post(import_preview))
        .route("/einstellungen/import/anwenden", post(import_apply))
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
    target: Target,
    main_form: TargetForm,
    copy_form: TargetForm,
    /// Pill of the second copy: last result or "off".
    copy_state: (String, &'static str),
    copy_on: bool,
    daily_time: String,
    custom: bool,
    next_run: String,
    /// Last result (text, tone) and the next automatic run.
    test_last: Option<(String, &'static str)>,
    test_next: String,
    gaps: String,
    excludes: String,
}

/// What the storage card shows besides the stored values.
struct Target {
    state: (&'static str, &'static str),
    repo_env: bool,
    password_env: bool,
    password_set: bool,
}

/// The fields of one storage target (main or second copy).
struct TargetForm {
    st: crate::settings::StorageSettings,
    key_env: bool,
    secret_env: bool,
    secret_set: bool,
    rest_password_set: bool,
}

impl TargetForm {
    fn new(st: &crate::settings::StorageSettings, key_env: bool, secret_env: bool) -> Self {
        Self {
            secret_set: st.secret_access_key.is_some(),
            rest_password_set: st.rest_password.is_some(),
            st: st.clone(),
            key_env,
            secret_env,
        }
    }
}

impl Target {
    fn new(st: &AppState, s: &Settings) -> Self {
        let t = t();
        let e = &st.cfg.env_target;
        Self {
            state: match st.queue.repo_state() {
                RepoState::NotConfigured => (t.not_set_up, "muted"),
                RepoState::Unknown => (t.tg_checking, "info"),
                RepoState::Missing => (t.tg_missing, "info"),
                RepoState::Ready => (t.tg_ready, "ok"),
                RepoState::Error(_) => (t.tg_error, "error"),
            },
            repo_env: e.repository.is_some(),
            password_env: e.password.is_some(),
            password_set: s.storage.password.is_some(),
        }
    }
}

#[derive(Deserialize)]
struct PageQuery {
    gespeichert: Option<String>,
    fehler: Option<String>,
}

pub fn connection_text(c: &Connection) -> (String, &'static str) {
    let t = crate::i18n::t();
    match c {
        Connection::NotConfigured => (t.mq_not_set_up.into(), "muted"),
        Connection::Connecting => (t.mq_connecting.into(), "info"),
        Connection::Connected => (t.mq_connected.into(), "ok"),
        Connection::Failed(e) => ((t.mq_failed)(e), "error"),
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
        Some(at) => (t().set_next)(&fmt::when(at.timestamp(), now.timestamp())),
        None => t().set_schedule_invalid.into(),
    };
    let test_last = crate::db::jobs::last_done(&st.db, crate::db::jobs::KIND_RESTORE_TEST)
        .await?
        .map(|j| {
            let when = fmt::when(j.finished_at.unwrap_or(j.queued_at), now.timestamp());
            if j.status == "ok" {
                (format!("{} · {when}", t().m_test_passed), "ok")
            } else {
                (format!("{} · {when}", t().failed), "error")
            }
        });
    let test_next = match scheduler::next_run(&s.restore_test_schedule, st.cfg.timezone, now) {
        Some(at) => (t().m_next_test)(&fmt::when(at.timestamp(), now.timestamp())),
        None => t().m_test_off.into(),
    };
    let e = &st.cfg.env_target;
    let copy_on = st.queue.copy_engine().config().is_some();
    let copy_state = if !s.copy.enabled {
        (t().cp_off.to_string(), "muted")
    } else {
        match crate::db::jobs::last_done(&st.db, crate::db::jobs::KIND_COPY).await? {
            None => (t().cp_none.to_string(), "muted"),
            Some(j) if j.status == "ok" => (
                (t().cp_last)(&fmt::when_lower(
                    j.finished_at.unwrap_or(j.queued_at),
                    now.timestamp(),
                )),
                "ok",
            ),
            Some(_) => (t().tg_error.to_string(), "error"),
        }
    };
    let page = Page {
        layout: Layout::new(&st, theme, "settings").await?,
        main_form: TargetForm::new(
            &s.storage,
            e.s3.access_key_id.is_some(),
            e.s3.secret_access_key.is_some(),
        ),
        copy_form: TargetForm::new(&s.copy.target, false, false),
        copy_state,
        copy_on,
        test_last,
        test_next,
        saved: q.gespeichert,
        error: q.fehler.as_deref().and_then(error_text),
        password_set: st.settings.mqtt_password().is_some(),
        password_env: st
            .settings
            .mqtt_password_from_env()
            .then(|| format!("{}MQTT_PASSWORD_FILE", env_prefix())),
        connection: connection_text(&st.ha.connection()),
        target: Target::new(&st, &s),
        custom: daily.is_none(),
        daily_time: daily.unwrap_or_else(|| "02:00".into()),
        next_run,
        gaps: s.gap_paths.join("\n"),
        excludes: s.global_excludes.join("\n"),
        s,
    };
    Ok(Html(page.render()?).into_response())
}

fn back(saved: &str) -> Response {
    Redirect::to(&format!("/einstellungen?gespeichert={saved}")).into_response()
}

fn failed(code: &str) -> Response {
    Redirect::to(&format!("/einstellungen?fehler={code}")).into_response()
}

fn error_text(code: &str) -> Option<String> {
    let t = t();
    let text = match code {
        "port" => t.set_err_port,
        "bandbreite" => t.set_err_bandwidth,
        "host" => t.set_err_host,
        "cron" | "testplan" => t.set_err_cron,
        "endpoint" => t.tg_err_endpoint,
        "bucket" => t.tg_err_bucket,
        "pfad" => t.tg_err_path,
        "ordner" => t.tg_err_local,
        "kopie-gleich" => t.cp_err_same,
        "kopie-unvollstaendig" => t.cp_err_incomplete,
        "kopie-haupt" => t.cp_err_main,
        "rest" => t.tg_err_rest,
        "passwort" => t.tg_err_pw,
        _ => return None,
    };
    Some(text.into())
}

#[derive(Deserialize)]
struct StorageForm {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    endpoint: String,
    #[serde(default)]
    bucket: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    region: String,
    #[serde(default)]
    access_key_id: String,
    #[serde(default)]
    secret_access_key: String,
    #[serde(default)]
    local_path: String,
    #[serde(default)]
    rest_url: String,
    #[serde(default)]
    rest_user: String,
    #[serde(default)]
    rest_password: String,
    #[serde(default)]
    password: String,
}

#[derive(Template)]
#[template(path = "storage_password.html")]
struct PasswordPage {
    layout: Layout,
    password: String,
}

/// `s3.example.com` or `https://s3.example.com/` → `https://s3.example.com`.
fn endpoint(input: &str) -> Option<String> {
    let e = input.trim().trim_end_matches('/');
    let (scheme, host) = e.split_once("://").unwrap_or(("https", e));
    let ok = matches!(scheme, "http" | "https")
        && !host.is_empty()
        && !host.contains(['/', ' ', '@', '?', '#']);
    ok.then(|| format!("{scheme}://{host}"))
}

/// An absolute folder in the container without `..`; trailing slashes go.
fn local_path(input: &str) -> Option<String> {
    let p = input.trim();
    let ok = p.starts_with('/') && !p.split('/').any(|c| c == "..");
    let p = p.trim_end_matches('/');
    (ok && !p.is_empty()).then(|| p.to_string())
}

/// `nas:8000/repo` or `https://nas:8000/repo/` → `http(s)://nas:8000/repo`.
/// Credentials belong in their own fields, not in the address.
fn rest_url(input: &str) -> Option<String> {
    let u = input.trim().trim_end_matches('/');
    let (scheme, rest) = u.split_once("://").unwrap_or(("http", u));
    let host = rest.split('/').next().unwrap_or("");
    let ok = matches!(scheme, "http" | "https")
        && !host.is_empty()
        && !rest.contains([' ', '@', '?', '#'])
        && !rest.split('/').any(|c| c == "..");
    ok.then(|| format!("{scheme}://{rest}"))
}

/// S3 bucket naming rules: 3–63 lowercase letters, digits, dots and
/// hyphens, starting and ending with a letter or digit.
fn bucket_ok(b: &str) -> bool {
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    (3..=63).contains(&b.len())
        && b.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-'))
        && edge(b.chars().next())
        && edge(b.chars().last())
}

/// Checks the form and writes the target fields (all kinds) into `t`;
/// the repository password is handled by the caller. Returns the error code.
fn apply_target(
    f: &StorageForm,
    t: &mut crate::settings::StorageSettings,
) -> Result<(), &'static str> {
    let endpoint = match f.endpoint.trim() {
        "" => String::new(),
        x => endpoint(x).ok_or("endpoint")?,
    };
    let bucket = f.bucket.trim();
    if !bucket.is_empty() && !bucket_ok(bucket) {
        return Err("bucket");
    }
    let path = f.path.trim().trim_matches('/').to_string();
    if path.split('/').any(|p| p == "..") {
        return Err("pfad");
    }
    let local = match f.local_path.trim() {
        "" => String::new(),
        x => local_path(x).ok_or("ordner")?,
    };
    let rest = match f.rest_url.trim() {
        "" => String::new(),
        x => rest_url(x).ok_or("rest")?,
    };
    t.kind = crate::settings::TargetKind::parse(&f.kind).unwrap_or_default();
    t.local_path = local;
    t.rest_url = rest;
    t.rest_user = f.rest_user.trim().to_string();
    if !f.rest_password.is_empty() {
        t.rest_password = Some(f.rest_password.clone());
    }
    t.endpoint = endpoint;
    t.bucket = bucket.to_string();
    t.path = path;
    t.region = f.region.trim().to_string();
    let key = f.access_key_id.trim();
    t.access_key_id = (!key.is_empty()).then(|| key.to_string());
    if !f.secret_access_key.trim().is_empty() {
        t.secret_access_key = Some(f.secret_access_key.trim().to_string());
    }
    Ok(())
}

async fn save_storage(
    State(st): State<AppState>,
    theme: Theme,
    Form(f): Form<StorageForm>,
) -> AppResult<Response> {
    let e = &st.cfg.env_target;
    if !f.password.is_empty() && f.password.chars().count() < 10 {
        return Ok(failed("passwort"));
    }
    let mut target = st.settings.get().storage;
    if let Err(code) = apply_target(&f, &mut target) {
        return Ok(failed(code));
    }
    let mut generated = None;
    st.settings
        .update(|s| {
            let password = s.storage.password.take();
            s.storage = target;
            let t = &mut s.storage;
            if !f.password.is_empty() {
                t.password = Some(f.password);
            } else if password.is_none() && e.password.is_none() && t.repository().is_some() {
                let pw = crate::util::random_token(24);
                t.password = Some(pw.clone());
                generated = Some(pw);
            } else {
                t.password = password;
            }
        })
        .await?;
    let Some(password) = generated else {
        return Ok(back("speicherziel"));
    };
    tracing::info!("repository password generated");
    let page = PasswordPage {
        layout: Layout::new(&st, theme, "settings").await?,
        password,
    };
    let mut resp = Html(page.render()?).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[derive(Deserialize)]
struct CopyForm {
    enabled: Option<String>,
    #[serde(flatten)]
    target: StorageForm,
}

async fn save_copy(State(st): State<AppState>, Form(f): Form<CopyForm>) -> AppResult<Response> {
    let s = st.settings.get();
    let mut target = s.copy.target.clone();
    if let Err(code) = apply_target(&f.target, &mut target) {
        return Ok(Redirect::to(&format!("/einstellungen?fehler={code}")).into_response());
    }
    let enabled = f.enabled.is_some();
    let err = |code: &str| Redirect::to(&format!("/einstellungen?fehler={code}")).into_response();
    if enabled {
        let Some(repo) = target.repository() else {
            return Ok(err("kopie-unvollstaendig"));
        };
        let Some(main) = st.cfg.rustic(&s.storage) else {
            return Ok(err("kopie-haupt"));
        };
        if repo == main.repository.0 {
            return Ok(err("kopie-gleich"));
        }
    }
    let first = enabled && !s.copy.enabled;
    st.settings
        .update(|s| {
            s.copy.enabled = enabled;
            s.copy.target = target;
        })
        .await?;
    if first {
        // Wait for the watcher to configure the engine, then copy at once.
        let q = st.queue.clone();
        tokio::spawn(async move {
            for _ in 0..20 {
                if q.copy_engine().config().is_some() {
                    let _ = q.copy().await;
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        });
    }
    Ok(Redirect::to("/einstellungen?gespeichert=zweitkopie#zweitkopie").into_response())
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
    #[serde(default)]
    ha_lang: String,
}

async fn save_mqtt(State(st): State<AppState>, Form(f): Form<MqttForm>) -> AppResult<Response> {
    let port = if f.port.trim().is_empty() {
        1883
    } else {
        match f.port.trim().parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => {
                return Ok(failed("port"));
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
        return Ok(failed("host"));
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
            if let Some(l) = crate::i18n::Lang::parse(&f.ha_lang) {
                s.ha.lang = l;
            }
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
        return Ok(failed("cron"));
    }
    st.settings.update(|s| s.schedule = expr).await?;
    Ok(back("zeitplan"))
}

#[derive(Deserialize)]
struct RestoreTestForm {
    #[serde(default)]
    cron: String,
}

async fn save_restore_test(
    State(st): State<AppState>,
    Form(f): Form<RestoreTestForm>,
) -> AppResult<Response> {
    let expr = f.cron.trim().to_string();
    if !expr.is_empty() && scheduler::parse(&expr).is_none() {
        return Ok(failed("testplan"));
    }
    st.settings
        .update(|s| s.restore_test_schedule = expr)
        .await?;
    Ok(back("restore-test"))
}

async fn restore_test_now(State(st): State<AppState>) -> AppResult<Response> {
    st.queue.restore_test().await?;
    Ok(Redirect::to("/verlauf").into_response())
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

#[derive(Deserialize)]
struct BandwidthForm {
    #[serde(default)]
    mbit: String,
}

async fn save_bandwidth(
    State(st): State<AppState>,
    Form(f): Form<BandwidthForm>,
) -> AppResult<Response> {
    let v = f.mbit.trim();
    let mbit = if v.is_empty() {
        0
    } else {
        match v.parse::<u32>() {
            Ok(n) if n <= 100_000 => n,
            _ => return Ok(failed("bandbreite")),
        }
    };
    st.settings.update(|s| s.bandwidth_mbit = mbit).await?;
    Ok(back("bandbreite"))
}

#[derive(Deserialize)]
struct ExcludesForm {
    #[serde(default)]
    excludes: String,
}

async fn save_excludes(
    State(st): State<AppState>,
    Form(f): Form<ExcludesForm>,
) -> AppResult<Response> {
    let list = f
        .excludes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    st.settings.update(|s| s.global_excludes = list).await?;
    Ok(back("ausnahmen"))
}

async fn export(State(st): State<AppState>) -> AppResult<Response> {
    let now = db::now();
    let text = transfer::export(&st.db, &st.settings, &fmt::stamp(now)).await?;
    let name = format!("easy-rustic-{}.toml", fmt::day_key(now));
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/toml; charset=utf-8".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        text,
    )
        .into_response())
}

#[derive(Template)]
#[template(path = "import_preview.html")]
struct ImportPage {
    layout: Layout,
    error: Option<String>,
    warnings: Vec<String>,
    /// name, path, what happens, tone
    sources: Vec<(String, String, &'static str, &'static str)>,
    removed: Vec<String>,
    settings: Vec<(&'static str, String)>,
    toml: String,
}

/// Larger files are not configurations.
const MAX_IMPORT: usize = 512 * 1024;

async fn import_preview(
    State(st): State<AppState>,
    theme: Theme,
    mut form: Multipart,
) -> AppResult<Response> {
    let mut text = None;
    while let Ok(Some(field)) = form.next_field().await {
        if field.name() == Some("datei") {
            text = field.bytes().await.ok();
        }
    }
    let mut page = ImportPage {
        layout: Layout::new(&st, theme, "settings").await?,
        error: None,
        warnings: vec![],
        sources: vec![],
        removed: vec![],
        settings: vec![],
        toml: String::new(),
    };
    let text = match text {
        Some(b) if b.len() <= MAX_IMPORT => String::from_utf8(b.to_vec()).ok(),
        _ => None,
    };
    let Some(text) = text else {
        page.error = Some(t().imp_unreadable.into());
        return Ok(Html(page.render()?).into_response());
    };
    match transfer::check(&text, &st.cfg.sources_root) {
        Err(e) => page.error = Some(e),
        Ok(c) => {
            let old = db::sources::all(&st.db).await?;
            let cfg = &c.config;
            page.sources = cfg
                .sources
                .iter()
                .map(|n| {
                    let (what, tone) = if old.iter().any(|o| o.name == n.name.trim()) {
                        (t().imp_replaced, "info")
                    } else {
                        (t().imp_new, "ok")
                    };
                    (n.name.trim().to_string(), n.path.clone(), what, tone)
                })
                .collect();
            page.removed = old
                .into_iter()
                .filter(|o| !cfg.sources.iter().any(|n| n.name.trim() == o.name))
                .map(|o| o.name)
                .collect();
            let r = cfg.retention;
            let t = t();
            let list = |v: &[String]| {
                if v.is_empty() {
                    t.imp_none.to_string()
                } else {
                    v.join(", ")
                }
            };
            page.settings = vec![
                ("Backup", scheduler::describe(&cfg.schedule)),
                (t.h_cleanup, scheduler::describe(&cfg.cleanup_schedule)),
                (
                    t.nav_retention,
                    [(0, r.daily), (1, r.weekly), (2, r.monthly), (3, r.yearly)]
                        .map(|(i, n)| (t.ret_amount)(i, n))
                        .join(", "),
                ),
                (
                    t.h_rollover,
                    if cfg.storage_limit { t.ha_on } else { t.ha_off }.into(),
                ),
                (t.imp_gaps, list(&cfg.gap_paths)),
                (
                    t.set_bandwidth_short,
                    if cfg.bandwidth_mbit == 0 {
                        t.set_unlimited.into()
                    } else {
                        format!("{} MBit/s", cfg.bandwidth_mbit)
                    },
                ),
                (t.set_excludes, list(&cfg.global_excludes)),
                ("Home Assistant", t.imp_ha.into()),
            ];
            page.warnings = c.warnings;
            page.toml = text;
        }
    }
    Ok(Html(page.render()?).into_response())
}

#[derive(Deserialize)]
struct ApplyForm {
    toml: String,
}

async fn import_apply(State(st): State<AppState>, Form(f): Form<ApplyForm>) -> AppResult<Response> {
    match transfer::check(&f.toml, &st.cfg.sources_root) {
        Ok(c) => {
            transfer::apply(&st.db, &st.settings, c.config).await?;
            tracing::info!("configuration imported");
            st.ha.republish.notify_one();
            Ok(back("import"))
        }
        Err(_) => Ok(Redirect::to("/einstellungen#konfiguration").into_response()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_and_rest_addresses() {
        assert_eq!(local_path("/backup/nas/").as_deref(), Some("/backup/nas"));
        assert_eq!(local_path("backup"), None);
        assert_eq!(local_path("/backup/../etc"), None);
        assert_eq!(local_path("/"), None);
        assert_eq!(
            rest_url("nas:8000/repo/").as_deref(),
            Some("http://nas:8000/repo")
        );
        assert_eq!(
            rest_url("https://nas.local:8000").as_deref(),
            Some("https://nas.local:8000")
        );
        assert_eq!(rest_url("https://u:p@nas:8000/"), None);
        assert_eq!(rest_url("ftp://nas"), None);
    }

    #[test]
    fn daily_times() {
        assert_eq!(daily_time("0 2 * * *").as_deref(), Some("02:00"));
        assert_eq!(daily_time("5 23 * * *").as_deref(), Some("23:05"));
        assert_eq!(daily_time("0 2 * * 0"), None);
    }
}
