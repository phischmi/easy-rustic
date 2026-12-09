//! "Was wird gesichert?": source cards, the source form with a folder
//! browser limited to the mounted sources, and removing a source.

use std::path::Path as FsPath;

use askama::Template;
use axum::{
    Form, Router,
    extract::{Path, Query, State},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use serde::Deserialize;

use super::{fmt, pages::Layout, theme::Theme};
use crate::{
    app::AppState,
    db::{self, jobs, sources::Source},
    error::{AppError, AppResult},
    scheduler,
    sources::{inside, newest_snapshot, subdirs},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/quellen", get(list))
        .route("/quellen/neu", get(new_form).post(save))
        .route("/quellen/ordner", get(browse))
        .route("/quellen/{id}", get(edit_form).post(save_existing))
        .route("/quellen/{id}/entfernen", get(confirm_delete).post(delete))
}

pub struct Card {
    pub id: i64,
    pub badge: String,
    pub name: String,
    pub path: String,
    pub description: String,
    pub size: String,
    pub last: String,
    pub excludes: String,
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

fn badge(name: &str) -> String {
    let b: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect();
    if b.is_empty() {
        "Q".into()
    } else {
        b.to_uppercase()
    }
}

async fn list(State(s): State<AppState>, theme: Theme) -> AppResult<Response> {
    let now = db::now();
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
            (_, false) => ("Pausiert", "muted"),
            (None, _) => ("Noch nie gesichert", "muted"),
            (Some(j), _) if j.status == "failed" => ("Fehlgeschlagen", "error"),
            _ => ("Gesichert", "ok"),
        };
        let n = src.exclude_list().len();
        cards.push(Card {
            id: src.id,
            badge: badge(&src.name),
            name: src.name.clone(),
            path: if src.snapshot_mode {
                format!("neuester NAS-Snapshot in {}", src.stable_path())
            } else {
                src.path.clone()
            },
            description: src.description.clone(),
            size: size.map_or("–".into(), fmt::bytes),
            last: last
                .and_then(|j| j.finished_at)
                .map_or("–".into(), |t| fmt::when(t, now)),
            excludes: match n {
                0 => "keine".into(),
                1 => "1 Muster".into(),
                n => format!("{n} Muster"),
            },
            state,
            tone,
        });
    }
    let enabled = all.iter().filter(|s| s.enabled).count();
    let settings = s.settings.get();
    let summary = format!(
        "{} · zusammen {} · {}",
        match enabled {
            1 => "1 Quelle".to_string(),
            n => format!("{n} Quellen"),
        },
        fmt::bytes(total),
        scheduler::describe(&settings.schedule)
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
    #[serde(default)]
    snapshot_pattern: String,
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
    let newest = match source.snapshot_regex() {
        Ok(re) if source.snapshot_mode && !source.path.is_empty() => {
            newest_snapshot(FsPath::new(&source.path), re.as_ref())
                .ok()
                .flatten()
                .map(|p| p.display().to_string())
        }
        _ => None,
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
    pfad: Option<String>,
}

async fn new_form(
    State(s): State<AppState>,
    theme: Theme,
    Query(q): Query<NewQuery>,
) -> AppResult<Response> {
    let path = q.pfad.unwrap_or_default();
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
    if f.name.trim().is_empty() {
        return Err("Gib der Quelle einen Namen, z. B. „Fotos“.".into());
    }
    let Some(path) = inside(&s.cfg.sources_root, f.path.trim()) else {
        return Err(format!(
            "Der Ordner wurde nicht gefunden oder liegt außerhalb von {}. Wähle ihn im Ordner-Browser aus.",
            s.cfg.sources_root.display()
        ));
    };
    if f.subpath.split('/').any(|p| p == "..") {
        return Err("Der Unterordner darf nicht mit „..“ nach oben führen.".into());
    }
    let p = f.snapshot_pattern.trim();
    if !p.is_empty() && regex::Regex::new(p).is_err() {
        return Err(format!(
            "Das Muster „{p}“ ist kein gültiger regulärer Ausdruck. Beispiel: ^\\d{{4}}-\\d{{2}}-\\d{{2}} für Namen, die mit einem Datum beginnen."
        ));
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
        snapshot_pattern: f.snapshot_pattern.trim().to_string(),
    };
    match validate(s, &f) {
        Ok(path) => source.path = path,
        Err(e) => return render_form(s, theme, source, Some(e)).await,
    }
    db::sources::save(&s.db, &source).await?;
    s.ha.republish.notify_one();
    Ok(Redirect::to("/quellen").into_response())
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
    db::sources::get(&s.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    save_source(&s, theme, id, f).await
}

// ---------------------------------------------------------------------------
// Folder browser (htmx fragment)

#[derive(Deserialize)]
struct BrowseQuery {
    pfad: Option<String>,
}

pub struct Crumb {
    pub name: String,
    pub path: String,
}

#[derive(Template)]
#[template(path = "_browser.html")]
struct Browser {
    current: String,
    crumbs: Vec<Crumb>,
    dirs: Vec<Crumb>,
    error: Option<String>,
}

async fn browse(State(s): State<AppState>, Query(q): Query<BrowseQuery>) -> AppResult<Response> {
    let root = &s.cfg.sources_root;
    let dir = inside(root, q.pfad.as_deref().unwrap_or("")).or_else(|| inside(root, ""));
    let Some(dir) = dir else {
        let b = Browser {
            current: String::new(),
            crumbs: vec![],
            dirs: vec![],
            error: Some(format!(
                "{} ist nicht eingebunden. Binde deine Volumes in compose.yml darunter ein.",
                root.display()
            )),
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
            Some(format!("Der Ordner lässt sich nicht lesen: {e}")),
        ),
    };
    let b = Browser {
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

async fn delete(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Response> {
    db::sources::delete(&s.db, id).await?;
    s.ha.republish.notify_one();
    Ok(Redirect::to("/quellen").into_response())
}
