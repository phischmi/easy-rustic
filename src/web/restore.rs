//! "Restore files": pick a point in time, find files (browse or search
//! the cached file list), restore them into /restore or download them.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{LazyLock, Mutex},
};

use askama::Template;
use axum::{
    Form, Router,
    body::Body,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use serde::Deserialize;

use super::{fmt, pages::Layout, theme::Theme};
use crate::{
    app::AppState,
    db::{self, snapshots},
    engine::{EngineError, Entry, Retention, Snapshot},
    error::{AppError, AppResult},
    i18n::{Msg, Tr, t},
    queue::RestoreRequest,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/restore", get(page).post(start))
        .route("/restore/list", get(list_fragment))
        .route("/restore/download", get(download))
}

/// At most this many search hits are shown.
const SEARCH_LIMIT: i64 = 200;

// ---------------------------------------------------------------------------
// Points in time

/// All states of one day: the newest snapshot of every source.
pub struct Point {
    pub key: String,
    pub day: String,
    pub sub: String,
    pub snaps: Vec<Snapshot>,
}

fn points(snaps: Vec<Snapshot>, keep: Retention, now: i64) -> Vec<Point> {
    let mut days: BTreeMap<String, Vec<Snapshot>> = BTreeMap::new();
    for s in snaps {
        days.entry(fmt::day_key(s.time)).or_default().push(s);
    }
    days.into_iter()
        .rev()
        .map(|(key, mut list)| {
            list.sort_by_key(|s| std::cmp::Reverse(s.time));
            let mut seen = Vec::new();
            list.retain(|s| {
                let fresh = !seen.contains(&s.paths);
                seen.push(s.paths.clone());
                fresh
            });
            let at = list[0].time;
            let age_days = (now - at) / 86_400;
            let sub = if age_days < i64::from(keep.daily.max(1)) {
                fmt::clock(at)
            } else if age_days < i64::from(keep.daily) + 7 * i64::from(keep.weekly) {
                t().pt_week.into()
            } else if age_days < 366 {
                t().pt_month.into()
            } else {
                t().pt_year.into()
            };
            Point {
                key,
                day: fmt::day(at, now),
                sub,
                snaps: list,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// File lists, built in the background the first time a snapshot is opened

/// Snapshots whose file list is being built; `Some` holds an error.
static INDEXING: LazyLock<Mutex<HashMap<String, Option<Msg>>>> = LazyLock::new(Mutex::default);

enum Index {
    Ready,
    Building,
    Failed(Msg),
}

async fn ensure_index(s: &AppState, snap: &str) -> AppResult<Index> {
    if snapshots::is_indexed(&s.db, snap).await? {
        return Ok(Index::Ready);
    }
    let mut map = INDEXING.lock().unwrap();
    match map.get(snap) {
        Some(None) => return Ok(Index::Building),
        Some(Some(e)) => {
            let e = e.clone();
            map.remove(snap);
            return Ok(Index::Failed(e));
        }
        None => {}
    }
    map.insert(snap.to_string(), None);
    let (db, engine, id) = (s.db.clone(), s.queue.engine(), snap.to_string());
    tokio::spawn(async move {
        let r = match engine.walk(&id).await {
            Ok(entries) => snapshots::store_index(&db, &id, &entries).await,
            Err(e) => Err(e),
        };
        let mut map = INDEXING.lock().unwrap();
        match r {
            Ok(()) => {
                map.remove(&id);
            }
            Err(e) => {
                tracing::warn!(snapshot = %id, error = ?e, "building file list failed");
                let msg = match e.downcast_ref::<EngineError>() {
                    Some(e) => Msg::Engine { kind: e.kind },
                    None => Msg::ListFailed {
                        error: format!("{e:#}"),
                    },
                };
                map.insert(id, Some(msg));
            }
        }
    });
    Ok(Index::Building)
}

// ---------------------------------------------------------------------------
// Listing

pub struct Row {
    pub label: String,
    /// Form value: `<snapshot>:<path>`.
    pub value: String,
    pub open: Option<String>,
    pub download: String,
    pub is_dir: bool,
    pub ext: String,
    pub tone: &'static str,
    pub date: String,
    pub size: String,
    pub bytes: u64,
    pub folder: String,
}

pub struct Crumb {
    pub name: String,
    pub url: String,
}

#[derive(Template)]
#[template(path = "_files.html")]
pub struct Listing {
    pub t: &'static Tr,
    pub at: String,
    pub path: String,
    pub rows: Vec<Row>,
    pub crumbs: Vec<Crumb>,
    pub loading: bool,
    pub error: Option<String>,
    pub self_url: String,
    pub query: String,
    pub truncated: bool,
    pub zip: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Params {
    at: Option<String>,
    path: Option<String>,
    q: Option<String>,
    started: Option<usize>,
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn url(at: &str, path: &str) -> String {
    format!("/restore?at={}&path={}", enc(at), enc(path))
}

fn kind(name: &str) -> (String, &'static str) {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .filter(|e| e.len() <= 4)
        .unwrap_or_default();
    let tone = match ext.as_str() {
        "pdf" => "pdf",
        "jpg" | "jpeg" | "png" | "heic" | "gif" | "webp" | "tif" | "tiff" | "raw" | "mov"
        | "mp4" => "image",
        "xls" | "xlsx" | "ods" | "csv" | "numbers" => "sheet",
        _ => "other",
    };
    (ext.to_uppercase(), tone)
}

/// Source names by the path their snapshots record.
async fn source_names(s: &AppState) -> AppResult<HashMap<String, String>> {
    Ok(db::sources::all(&s.db)
        .await?
        .into_iter()
        .map(|src| (src.stable_path(), src.name))
        .collect())
}

fn row(at: &str, snap: &str, e: &Entry, root_label: &str, root: &str, now: i64) -> Row {
    let (ext, tone) = kind(e.name());
    let folder = e
        .path
        .strip_prefix(root)
        .and_then(|rest| rest.rsplit_once('/'))
        .map(|(dir, _)| format!("{root_label}{dir}"))
        .unwrap_or_default();
    Row {
        label: e.name().to_string(),
        value: format!("{snap}:{}", e.path),
        open: e.is_dir.then(|| url(at, &e.path)),
        download: format!(
            "/restore/download?snap={snap}&path={}{}",
            enc(&e.path),
            if e.is_dir { "&zip=1" } else { "" }
        ),
        is_dir: e.is_dir,
        ext,
        tone,
        date: e.mtime.map(|t| fmt::date(t, now)).unwrap_or_default(),
        size: if e.is_dir {
            t().folder.into()
        } else {
            fmt::bytes(e.size)
        },
        bytes: if e.is_dir { 0 } else { e.size },
        folder,
    }
}

async fn listing(s: &AppState, point: &Point, path: &str, q: &str) -> AppResult<Listing> {
    let now = db::now();
    let names = source_names(s).await?;
    let label = |snap: &Snapshot| {
        let p = snap.paths.first().cloned().unwrap_or_default();
        names.get(&p).cloned().unwrap_or(p)
    };
    let mut out = Listing {
        t: t(),
        at: point.key.clone(),
        path: path.to_string(),
        rows: vec![],
        crumbs: vec![Crumb {
            name: t().rs_all_sources.into(),
            url: url(&point.key, ""),
        }],
        loading: false,
        error: None,
        self_url: format!(
            "/restore/list?at={}&path={}&q={}",
            enc(&point.key),
            enc(path),
            enc(q)
        ),
        query: q.to_string(),
        truncated: false,
        zip: None,
    };

    // The snapshots to look into: the one holding `path`, or all of the day.
    let snaps: Vec<&Snapshot> = if path.is_empty() {
        point.snaps.iter().collect()
    } else {
        let found = point
            .snaps
            .iter()
            .filter(|sn| {
                sn.paths
                    .first()
                    .is_some_and(|root| path == root || path.starts_with(&format!("{root}/")))
            })
            .max_by_key(|sn| sn.paths[0].len());
        match found {
            Some(sn) => vec![sn],
            None => {
                out.error = Some(t().rs_no_folder.into());
                return Ok(out);
            }
        }
    };

    if path.is_empty() && q.is_empty() {
        for sn in &snaps {
            let root = sn.paths.first().cloned().unwrap_or_default();
            let e = Entry {
                path: root.clone(),
                is_dir: true,
                size: 0,
                mtime: Some(sn.time),
            };
            let mut r = row(&point.key, &sn.id, &e, "", "", now);
            r.label = label(sn);
            r.folder.clear();
            r.size = sn
                .total_bytes_processed
                .map_or(t().rs_source.into(), fmt::bytes);
            out.rows.push(r);
        }
        return Ok(out);
    }

    for sn in &snaps {
        match ensure_index(s, &sn.id).await? {
            Index::Ready => {}
            Index::Building => {
                out.loading = true;
                continue;
            }
            Index::Failed(e) => {
                out.error = Some((t().msg)(&e));
                continue;
            }
        }
        let root = sn.paths.first().cloned().unwrap_or_default();
        let root_label = label(sn);
        let entries = if q.is_empty() {
            snapshots::children(&s.db, &sn.id, path).await?
        } else {
            let dir = if path.is_empty() { root.as_str() } else { path };
            let hits = snapshots::search(&s.db, &sn.id, dir, q, SEARCH_LIMIT).await?;
            out.truncated |= hits.len() as i64 >= SEARCH_LIMIT;
            hits
        };
        for e in &entries {
            let mut r = row(&point.key, &sn.id, e, &root_label, &root, now);
            if q.is_empty() {
                r.folder.clear();
            }
            out.rows.push(r);
        }
        if !path.is_empty() {
            out.crumbs.push(Crumb {
                name: root_label.clone(),
                url: url(&point.key, &root),
            });
            let mut acc = root.clone();
            for part in path
                .strip_prefix(&root)
                .unwrap_or("")
                .split('/')
                .filter(|p| !p.is_empty())
            {
                acc = format!("{acc}/{part}");
                out.crumbs.push(Crumb {
                    name: part.to_string(),
                    url: url(&point.key, &acc),
                });
            }
            out.zip = Some(format!(
                "/restore/download?snap={}&path={}&zip=1",
                sn.id,
                enc(path)
            ));
        }
    }
    Ok(out)
}

fn file_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

// ---------------------------------------------------------------------------
// Pages

pub struct PointView {
    pub day: String,
    pub sub: String,
    pub url: String,
    pub current: bool,
}

#[derive(Template)]
#[template(path = "restore.html")]
struct Page {
    layout: Layout,
    points: Vec<PointView>,
    picked: String,
    at: String,
    path: String,
    files_html: String,
    query: String,
    zip: Option<String>,
    started: Option<usize>,
    restore_dir: String,
}

#[derive(Template)]
#[template(path = "restore_empty.html")]
struct Empty {
    layout: Layout,
}

async fn load_points(s: &AppState) -> AppResult<Vec<Point>> {
    let keep = s.settings.get().retention;
    Ok(points(snapshots::all(&s.db).await?, keep, db::now()))
}

async fn page(
    State(s): State<AppState>,
    theme: Theme,
    Query(p): Query<Params>,
) -> AppResult<Response> {
    let points = load_points(&s).await?;
    if points.is_empty() {
        let page = Empty {
            layout: Layout::new(&s, theme, "restore").await?,
        };
        return Ok(Html(page.render()?).into_response());
    }
    let idx =
        p.at.as_deref()
            .and_then(|k| points.iter().position(|pt| pt.key == k))
            .unwrap_or(0);
    let point = &points[idx];
    let path = p.path.unwrap_or_default();
    let files = listing(&s, point, &path, p.q.as_deref().unwrap_or("")).await?;
    let page = Page {
        layout: Layout::new(&s, theme, "restore").await?,
        picked: format!("{}, {}", point.day, point.sub),
        at: point.key.clone(),
        path,
        files_html: files.render()?,
        query: files.query.clone(),
        zip: files.zip.clone(),
        started: p.started,
        restore_dir: s.cfg.restore_dir.display().to_string(),
        points: points
            .iter()
            .enumerate()
            .map(|(i, pt)| PointView {
                day: pt.day.clone(),
                sub: pt.sub.clone(),
                url: url(&pt.key, ""),
                current: i == idx,
            })
            .collect(),
    };
    Ok(Html(page.render()?).into_response())
}

async fn list_fragment(State(s): State<AppState>, Query(p): Query<Params>) -> AppResult<Response> {
    let points = load_points(&s).await?;
    let point =
        p.at.as_deref()
            .and_then(|k| points.iter().find(|pt| pt.key == k))
            .ok_or(AppError::NotFound)?;
    let files = listing(
        &s,
        point,
        p.path.as_deref().unwrap_or(""),
        p.q.as_deref().unwrap_or("").trim(),
    )
    .await?;
    Ok(Html(files.render()?).into_response())
}

// ---------------------------------------------------------------------------
// Restore

async fn start(
    State(s): State<AppState>,
    Form(form): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let at = form
        .iter()
        .find(|(k, _)| k == "at")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let mut by_snap: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (k, v) in &form {
        if k == "selected"
            && let Some((snap, path)) = v.split_once(':')
            && !snap.is_empty()
            && path.starts_with('/')
        {
            by_snap.entry(snap.into()).or_default().push(path.into());
        }
    }
    let path = form
        .iter()
        .find(|(k, _)| k == "path")
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    if by_snap.is_empty() {
        return Ok(Redirect::to(&url(&at, path)).into_response());
    }
    let now = db::now();
    let mut dest = s.cfg.restore_dir.join(fmt::stamp(now));
    let mut n = 2;
    while dest.exists() {
        dest = s.cfg.restore_dir.join(format!("{}-{n}", fmt::stamp(now)));
        n += 1;
    }
    let total: usize = by_snap.values().map(Vec::len).sum();
    for (snapshot, paths) in by_snap {
        let label = match paths.as_slice() {
            [one] => file_name(one).to_string(),
            [first, rest @ ..] => format!("{} +{}", file_name(first), rest.len()),
            [] => continue,
        };
        let req = RestoreRequest {
            snapshot,
            paths,
            dest: dest.clone(),
        };
        s.queue.restore(&req, &label).await?;
    }
    Ok(Redirect::to(&format!("{}&started={total}", url(&at, path))).into_response())
}

// ---------------------------------------------------------------------------
// Download

#[derive(Deserialize)]
struct DownloadParams {
    snap: String,
    path: String,
    zip: Option<String>,
}

struct ChannelWriter(tokio::sync::mpsc::Sender<std::io::Result<axum::body::Bytes>>);

impl std::io::Write for ChannelWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .blocking_send(Ok(axum::body::Bytes::copy_from_slice(buf)))
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || ".-_ ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(
        "attachment; filename=\"{ascii}\"; filename*=UTF-8''{}",
        enc(name).replace('/', "%2F")
    )
}

async fn download(
    State(s): State<AppState>,
    Query(p): Query<DownloadParams>,
) -> AppResult<Response> {
    let zip = p.zip.is_some();
    if snapshots::is_indexed(&s.db, &p.snap).await?
        && snapshots::lookup(&s.db, &p.snap, std::slice::from_ref(&p.path))
            .await?
            .is_empty()
    {
        return Err(AppError::NotFound);
    }
    let name = p.path.rsplit('/').next().unwrap_or("download").to_string();
    let name = if zip { format!("{name}.zip") } else { name };
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let engine = s.queue.engine();
    let (snap, path) = (p.snap.clone(), p.path.clone());
    tokio::task::spawn_blocking(move || {
        let err = tx.clone();
        if let Err(e) = engine.download(&snap, &path, zip, Box::new(ChannelWriter(tx))) {
            tracing::warn!(error = ?e, path = %path, "download failed");
            let _ = err.blocking_send(Err(std::io::Error::other(e.to_string())));
        }
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                if zip {
                    "application/zip"
                } else {
                    "application/octet-stream"
                }
                .to_string(),
            ),
            (header::CONTENT_DISPOSITION, disposition(&name)),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(id: &str, time: i64, path: &str) -> Snapshot {
        Snapshot {
            id: id.into(),
            time,
            hostname: "nas".into(),
            paths: vec![path.into()],
            total_bytes_processed: None,
        }
    }

    #[test]
    fn one_point_per_day_with_newest_per_source() {
        // Checks the German texts; the default language is English.
        crate::i18n::Lang::De.with(|| {
            fmt::set_timezone(chrono_tz::Europe::Berlin);
            let now = 1_765_300_000; // 2025-12-09
            let day = 86_400;
            let snaps = vec![
                snap("a1", now - 3600, "/a"),
                snap("a0", now - 7200, "/a"),
                snap("b1", now - 3600, "/b"),
                snap("a-old", now - 40 * day, "/a"),
            ];
            let keep = Retention {
                daily: 14,
                weekly: 8,
                monthly: 12,
                yearly: 0,
            };
            let p = points(snaps, keep, now);
            assert_eq!(p.len(), 2);
            let ids: Vec<&str> = p[0].snaps.iter().map(|s| s.id.as_str()).collect();
            assert_eq!(ids, ["a1", "b1"]);
            assert_eq!(p[0].day, "Heute");
            assert_eq!(p[1].sub, "Wochenstand");
        })
    }

    #[test]
    fn file_kinds() {
        assert_eq!(kind("Rechnung.PDF"), ("PDF".into(), "pdf"));
        assert_eq!(kind("foto.jpeg").1, "image");
        assert_eq!(kind("README").0, "");
    }
}
