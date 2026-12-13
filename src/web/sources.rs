//! "What is backed up?": source cards, the source form with a folder
//! browser limited to the mounted sources, and removing a source.

use std::path::Path as FsPath;

use askama::Template;
use axum::{
    Form, Router,
    extract::{Path, Query, State},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;

use super::{fmt, pages::Layout, theme::Theme};
use crate::i18n::Tr;
use crate::{
    app::AppState,
    db::{self, jobs, sources::Source},
    error::{AppError, AppResult},
    scheduler,
    sources::{inside, newest_snapshot, subdirs},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sources", get(list))
        .route("/sources/new", get(new_form).post(save))
        .route("/sources/folders", get(browse))
        .route("/sources/{id}", get(edit_form).post(save_existing))
        .route("/sources/{id}/remove", get(confirm_delete).post(delete))
        .route("/sources/{id}/backup", post(backup_one))
}

pub struct Card {
    pub id: i64,
    /// Icon: `folder`, `snapshot` or `database`.
    pub icon: &'static str,
    /// What the icon shows, for screen readers and as tooltip.
    pub icon_label: &'static str,
    pub name: String,
    pub path: String,
    pub description: String,
    pub size: String,
    pub last: String,
    /// Third fact: label and value (exclude patterns, or databases).
    pub third: (&'static str, String),
    pub state: &'static str,
    pub tone: &'static str,
}

#[derive(Template)]
#[template(path = "sources.html")]
struct ListPage {
    layout: Layout,
    summary: String,
    gaps: Vec<String>,
    cards: Vec<Card>,
}

/// The card's icon and its label for a source.
fn icon(src: &Source, t: &Tr) -> (&'static str, &'static str) {
    if src.is_postgres() {
        ("database", t.src_type_database)
    } else if src.snapshot_mode {
        ("snapshot", t.src_type_snapshot)
    } else {
        ("folder", t.src_type_folder)
    }
}

async fn list(State(s): State<AppState>, theme: Theme) -> AppResult<Response> {
    let now = db::now();
    let t = crate::i18n::t();
    let all = db::sources::all(&s.db).await?;
    let mut cards = Vec::new();
    let mut total = 0u64;
    for src in &all {
        let last = jobs::last_for_source(&s.db, src.id, false).await?;
        let last_ok = jobs::last_for_source(&s.db, src.id, true).await?;
        let size = last_ok
            .as_ref()
            .and_then(|j| j.bytes_processed)
            .map(|b| b as u64);
        if src.enabled {
            total += size.unwrap_or(0);
        }
        let (state, tone) = match (&last, src.enabled) {
            (_, false) => (t.src_paused, "muted"),
            (None, _) => (t.src_never, "muted"),
            (Some(j), _) if j.status == "failed" => (t.src_failed, "error"),
            _ => (t.src_ok, "ok"),
        };
        let n = src.exclude_list().len();
        let (path, third) = if src.is_postgres() {
            let (text, count) = databases_text(&s).await;
            (text, (t.src_databases, count))
        } else if src.snapshot_mode {
            (
                (t.src_newest_in)(&src.stable_path()),
                (t.src_excludes, (t.src_patterns)(n)),
            )
        } else {
            (src.path.clone(), (t.src_excludes, (t.src_patterns)(n)))
        };
        cards.push(Card {
            id: src.id,
            icon: icon(src, t).0,
            icon_label: icon(src, t).1,
            name: src.name.clone(),
            path,
            description: src.description.clone(),
            size: size.map_or("–".into(), fmt::bytes),
            last: last
                .and_then(|j| j.finished_at)
                .map_or("–".into(), |at| fmt::when(at, now)),
            third,
            state,
            tone,
        });
    }
    let enabled = all.iter().filter(|s| s.enabled).count();
    let settings = s.settings.get();
    let summary = (t.src_summary)(
        enabled,
        &fmt::bytes(total),
        &scheduler::describe(&settings.schedule),
    );
    let gaps = settings
        .gap_paths
        .iter()
        .filter(|g| {
            !all.iter()
                .filter(|s| s.enabled)
                .any(|s| FsPath::new(g.as_str()).starts_with(s.stable_path()))
        })
        .cloned()
        .collect();
    let page = ListPage {
        layout: Layout::new(&s, theme, "sources").await?,
        summary,
        gaps,
        cards,
    };
    Ok(Html(page.render()?).into_response())
}

/// The labelled databases for the card of the database source, and their
/// number; says what is missing when one cannot be reached.
async fn databases_text(s: &AppState) -> (String, String) {
    let t = crate::i18n::t();
    let Some(docker) = s.queue.docker() else {
        return (t.db_no_docker.into(), "–".into());
    };
    let dbs = match docker.databases().await {
        Ok(d) => d,
        Err(m) => return ((t.msg)(&m), "–".into()),
    };
    if dbs.is_empty() {
        return (t.db_none.into(), "0".into());
    }
    let own = docker.own_networks().await;
    let names: Vec<String> = dbs
        .iter()
        .map(|d| match &own {
            Some(own) if !d.networks.iter().any(|n| own.contains(n)) => {
                (t.db_other_network)(&d.label(), d.networks.first().map_or("", String::as_str))
            }
            _ => d.label(),
        })
        .collect();
    (names.join(", "), dbs.len().to_string())
}

// ---------------------------------------------------------------------------
// Form

#[derive(Debug, Default, Deserialize)]
pub struct SourceForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    excludes: String,
    #[serde(default)]
    subpath: String,
    snapshot_mode: Option<String>,
    enabled: Option<String>,
}

#[derive(Template)]
#[template(path = "source_form.html")]
struct FormPage {
    layout: Layout,
    source: Source,
    error: Option<String>,
    root: String,
    newest: Option<String>,
    global_excludes: String,
}

async fn render_form(
    s: &AppState,
    theme: Theme,
    source: Source,
    error: Option<String>,
) -> AppResult<Response> {
    let newest = if source.snapshot_mode && !source.path.is_empty() {
        newest_snapshot(FsPath::new(&source.path))
            .ok()
            .flatten()
            .map(|p| p.display().to_string())
    } else {
        None
    };
    let page = FormPage {
        layout: Layout::new(s, theme, "sources").await?,
        source,
        error,
        root: s.cfg.sources_root.display().to_string(),
        newest,
        global_excludes: s.settings.get().global_excludes.join("  "),
    };
    Ok(Html(page.render()?).into_response())
}

#[derive(Deserialize)]
struct NewQuery {
    path: Option<String>,
}

async fn new_form(
    State(s): State<AppState>,
    theme: Theme,
    Query(q): Query<NewQuery>,
) -> AppResult<Response> {
    let path = q.path.unwrap_or_default();
    let name = FsPath::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let source = Source {
        name,
        path,
        enabled: true,
        ..Default::default()
    };
    render_form(&s, theme, source, None).await
}

async fn edit_form(
    State(s): State<AppState>,
    theme: Theme,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let source = db::sources::get(&s.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    render_form(&s, theme, source, None).await
}

fn validate(s: &AppState, f: &SourceForm) -> Result<String, String> {
    let t = crate::i18n::t();
    if f.name.trim().is_empty() {
        return Err(t.src_err_name.into());
    }
    let Some(path) = inside(&s.cfg.sources_root, f.path.trim()) else {
        return Err((t.src_err_path)(&s.cfg.sources_root.display().to_string()));
    };
    if f.subpath.split('/').any(|p| p == "..") {
        return Err(t.src_err_subpath.into());
    }
    Ok(path.display().to_string())
}

async fn save_source(s: &AppState, theme: Theme, id: i64, f: SourceForm) -> AppResult<Response> {
    let mut source = Source {
        id,
        name: f.name.trim().to_string(),
        path: f.path.trim().to_string(),
        description: f.description.trim().to_string(),
        excludes: f.excludes.trim().to_string(),
        enabled: f.enabled.is_some(),
        snapshot_mode: f.snapshot_mode.is_some(),
        subpath: f.subpath.trim().trim_matches('/').to_string(),
        kind: String::new(),
    };
    match validate(s, &f) {
        Ok(path) => source.path = path,
        Err(e) => return render_form(s, theme, source, Some(e)).await,
    }
    db::sources::save(&s.db, &source).await?;
    s.ha.republish.notify_one();
    Ok(Redirect::to("/sources").into_response())
}

async fn save(
    State(s): State<AppState>,
    theme: Theme,
    Form(f): Form<SourceForm>,
) -> AppResult<Response> {
    save_source(&s, theme, 0, f).await
}

async fn save_existing(
    State(s): State<AppState>,
    theme: Theme,
    Path(id): Path<i64>,
    Form(f): Form<SourceForm>,
) -> AppResult<Response> {
    let old = db::sources::get(&s.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    if old.is_postgres() {
        // Path and kind are fixed; only name, note and switch change.
        let name = f.name.trim();
        let source = Source {
            name: if name.is_empty() {
                old.name.clone()
            } else {
                name.to_string()
            },
            description: f.description.trim().to_string(),
            enabled: f.enabled.is_some(),
            ..old
        };
        db::sources::save(&s.db, &source).await?;
        s.ha.republish.notify_one();
        return Ok(Redirect::to("/sources").into_response());
    }
    save_source(&s, theme, id, f).await
}

// ---------------------------------------------------------------------------
// Folder browser (htmx fragment)

#[derive(Deserialize)]
struct BrowseQuery {
    path: Option<String>,
}

pub struct Crumb {
    pub name: String,
    pub path: String,
}

#[derive(Template)]
#[template(path = "_browser.html")]
struct Browser {
    t: &'static Tr,
    current: String,
    crumbs: Vec<Crumb>,
    dirs: Vec<Crumb>,
    error: Option<String>,
}

async fn browse(State(s): State<AppState>, Query(q): Query<BrowseQuery>) -> AppResult<Response> {
    let root = &s.cfg.sources_root;
    let dir = inside(root, q.path.as_deref().unwrap_or("")).or_else(|| inside(root, ""));
    let Some(dir) = dir else {
        let b = Browser {
            t: crate::i18n::t(),
            current: String::new(),
            crumbs: vec![],
            dirs: vec![],
            error: Some((crate::i18n::t().src_err_root)(&root.display().to_string())),
        };
        return Ok(Html(b.render()?).into_response());
    };
    let root = root.canonicalize().map_err(anyhow::Error::from)?;
    let mut crumbs = vec![Crumb {
        name: root.display().to_string(),
        path: root.display().to_string(),
    }];
    let mut acc = root.clone();
    if let Ok(rest) = dir.strip_prefix(&root) {
        for part in rest.components() {
            acc.push(part);
            crumbs.push(Crumb {
                name: part.as_os_str().to_string_lossy().into_owned(),
                path: acc.display().to_string(),
            });
        }
    }
    let (dirs, error) = match subdirs(&dir) {
        Ok(d) => (
            d.into_iter()
                .map(|n| Crumb {
                    path: dir.join(&n).display().to_string(),
                    name: n,
                })
                .collect(),
            None,
        ),
        Err(e) => (
            vec![],
            Some((crate::i18n::t().src_err_read)(&e.to_string())),
        ),
    };
    let b = Browser {
        t: crate::i18n::t(),
        current: dir.display().to_string(),
        crumbs,
        dirs,
        error,
    };
    Ok(Html(b.render()?).into_response())
}

// ---------------------------------------------------------------------------
// Remove

#[derive(Template)]
#[template(path = "source_delete.html")]
struct DeletePage {
    layout: Layout,
    source: Source,
}

async fn confirm_delete(
    State(s): State<AppState>,
    theme: Theme,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let source = db::sources::get(&s.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    let page = DeletePage {
        layout: Layout::new(&s, theme, "sources").await?,
        source,
    };
    Ok(Html(page.render()?).into_response())
}

async fn backup_one(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Response> {
    if matches!(
        s.queue.repo_state(),
        crate::engine::RepoState::NotConfigured
    ) {
        return Ok(Redirect::to("/settings#storage").into_response());
    }
    let source = db::sources::get(&s.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    s.queue.backup_one(&source).await?;
    Ok(Redirect::to("/sources").into_response())
}

async fn delete(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Response> {
    db::sources::delete(&s.db, id).await?;
    s.ha.republish.notify_one();
    Ok(Redirect::to("/sources").into_response())
}
