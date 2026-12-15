//! Statistics: storage over time, new data and speed per period, sources by
//! size and the largest backups. Charts are plain SVG drawn here; `app.js` adds the
//! tooltips.

use std::collections::BTreeMap;

use askama::Template;
use axum::{
    Router,
    extract::{Query, State},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Days, Months, NaiveDate};
use serde::Deserialize;

use super::{
    fmt,
    pages::{Layout, Metric},
    theme::Theme,
};
use crate::{
    app::AppState,
    db::{self, jobs},
    error::AppResult,
    i18n::t,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/statistics", get(page))
}

const DAY: i64 = 86_400;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Range {
    Days30,
    Days90,
    Year,
    All,
}

impl Range {
    fn parse(s: Option<&str>) -> Self {
        match s {
            Some("30") => Self::Days30,
            Some("365") => Self::Year,
            Some("all") => Self::All,
            _ => Self::Days90,
        }
    }

    fn days(self) -> Option<i64> {
        match self {
            Self::Days30 => Some(30),
            Self::Days90 => Some(90),
            Self::Year => Some(365),
            Self::All => None,
        }
    }
}

/// Width of one column in the "new data" chart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Bucket {
    Day,
    Week,
    Month,
}

impl Bucket {
    /// About 30 to 90 columns, whatever the period.
    fn for_span(days: i64) -> Self {
        match days {
            ..=92 => Self::Day,
            93..=731 => Self::Week,
            _ => Self::Month,
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    fn start(self, d: NaiveDate) -> NaiveDate {
        match self {
            Self::Day => d,
            Self::Week => d - Days::new(u64::from(d.weekday().num_days_from_monday())),
            Self::Month => d.with_day(1).unwrap_or(d),
        }
    }

    fn next(self, d: NaiveDate) -> NaiveDate {
        match self {
            Self::Day => d + Days::new(1),
            Self::Week => d + Days::new(7),
            Self::Month => d + Months::new(1),
        }
    }

    /// For the tooltip and the table.
    fn label(self, d: NaiveDate, now: i64) -> String {
        let t = t();
        match self {
            Self::Day => fmt::date(fmt::day_start(d), now),
            Self::Week => (t.stat_week_of)(&fmt::date(fmt::day_start(d), now)),
            Self::Month => format!("{} {}", t.months[d.month0() as usize], d.year()),
        }
    }

    /// Below the x axis.
    fn axis(self, d: NaiveDate) -> String {
        let t = t();
        match self {
            Self::Day => (t.stat_short_date)(d.day(), d.month0() as usize),
            Self::Week | Self::Month => {
                format!("{} {}", t.months_short[d.month0() as usize], d.year())
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Chart geometry

const W: f64 = 720.0;
const H: f64 = 240.0;
const LEFT: f64 = 64.0;
const TOP: f64 = 12.0;
const BOTTOM: f64 = 28.0;

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Round tick step for about four intervals up to `max`.
fn nice_step(max: f64) -> f64 {
    let raw = (max / 4.0).max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * mag)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * mag)
}

/// Top of the axis (a whole number of steps) and its ticks.
fn y_axis(max: f64) -> (f64, f64) {
    let step = nice_step(max);
    let top = ((max / step).ceil() * step).max(step);
    (top, step)
}

pub struct Tick {
    pub pos: f64,
    pub label: String,
}

fn y_ticks(top: f64, step: f64, y: impl Fn(f64) -> f64) -> Vec<Tick> {
    y_ticks_with(top, step, y, fmt::bytes)
}

fn y_ticks_with(
    top: f64,
    step: f64,
    y: impl Fn(f64) -> f64,
    label: impl Fn(u64) -> String,
) -> Vec<Tick> {
    let n = (top / step).round() as u64;
    (0..=n)
        .map(|i| {
            let v = i as f64 * step;
            Tick {
                pos: r1(y(v)),
                label: label(v as u64),
            }
        })
        .collect()
}

/// Bytes per second: `45 MB/s`.
fn speed(bytes_per_sec: u64) -> String {
    (t().stat_per_sec)(&fmt::bytes(bytes_per_sec))
}

pub struct Frame {
    pub w: f64,
    pub h: f64,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub base: f64,
    pub y_ticks: Vec<Tick>,
    pub x_ticks: Vec<Tick>,
}

/// One row of a tooltip: series class (for the key), name, value.
fn tip(head: &str, rows: &[(&str, &str, &str)]) -> String {
    let mut s = head.to_string();
    for (class, name, value) in rows {
        s.push_str(&format!("\n{class}\t{name}\t{value}"));
    }
    s
}

// Line chart: stored vs. protected over time ---------------------------------

pub struct Line {
    pub class: &'static str,
    pub name: &'static str,
    pub path: String,
    pub end: Option<Tick>,
    pub end_x: f64,
}

pub struct Dot {
    pub class: &'static str,
    pub cx: f64,
    pub cy: f64,
}

pub struct Band {
    pub x: f64,
    pub w: f64,
    pub cx: f64,
    pub tip: String,
    pub dots: Vec<Dot>,
}

pub struct Reference {
    pub y: f64,
    pub label: String,
}

pub struct LineChart {
    pub frame: Frame,
    pub lines: Vec<Line>,
    pub bands: Vec<Band>,
    pub quota: Option<Reference>,
    /// (date, stored, protected) for the table view.
    pub rows: Vec<(String, String, String)>,
}

/// One point per local day (the last figures of that day).
fn daily(stats: &[db::stats::RepoStats]) -> Vec<(i64, u64, u64)> {
    let mut by_day: BTreeMap<NaiveDate, (i64, u64, u64)> = BTreeMap::new();
    for s in stats {
        by_day.insert(
            fmt::local_date(s.taken_at),
            (s.taken_at, s.stored_bytes as u64, s.protected_bytes as u64),
        );
    }
    by_day.into_values().collect()
}

fn line_chart(
    points: &[(i64, u64, u64)],
    since: i64,
    now: i64,
    quota: Option<u64>,
) -> Option<LineChart> {
    if points.len() < 2 {
        return None;
    }
    let t = t();
    let right = W - 76.0;
    let base = H - BOTTOM;
    let max_data = points.iter().map(|p| p.1.max(p.2)).max().unwrap_or(0) as f64;
    // The quota only when it does not squash the data to a sliver.
    let quota = quota.filter(|q| (*q as f64) <= max_data * 2.0);
    let (top, step) = y_axis(max_data.max(quota.unwrap_or(0) as f64));
    let x0 = since.min(points[0].0);
    let span = (now - x0).max(1) as f64;
    let x = |ts: i64| LEFT + (ts - x0) as f64 / span * (right - LEFT);
    let y = |v: f64| base - v / top * (base - TOP);

    let path = |get: fn(&(i64, u64, u64)) -> u64| {
        points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                format!(
                    "{}{},{}",
                    if i == 0 { "M" } else { "L" },
                    r1(x(p.0)),
                    r1(y(get(p) as f64))
                )
            })
            .collect::<String>()
    };
    let last = points[points.len() - 1];
    let (ys, yp) = (y(last.1 as f64), y(last.2 as f64));
    // End labels only where they do not run into each other.
    let apart = (ys - yp).abs() >= 14.0;
    let lines = vec![
        Line {
            class: "chart-1",
            name: t.stat_series_stored,
            path: path(|p| p.1),
            end: Some(Tick {
                pos: r1(ys),
                label: fmt::bytes(last.1),
            }),
            end_x: r1(x(last.0) + 8.0),
        },
        Line {
            class: "chart-2",
            name: t.m_protected,
            path: path(|p| p.2),
            end: apart.then(|| Tick {
                pos: r1(yp),
                label: fmt::bytes(last.2),
            }),
            end_x: r1(x(last.0) + 8.0),
        },
    ];

    let xs: Vec<f64> = points.iter().map(|p| x(p.0)).collect();
    let bands = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let lo = if i == 0 {
                xs[0] - 6.0
            } else {
                (xs[i - 1] + xs[i]) / 2.0
            };
            let hi = if i + 1 == xs.len() {
                xs[i] + 6.0
            } else {
                (xs[i] + xs[i + 1]) / 2.0
            };
            let (stored, protected) = (fmt::bytes(p.1), fmt::bytes(p.2));
            Band {
                x: r1(lo),
                w: r1(hi - lo),
                cx: r1(xs[i]),
                tip: tip(
                    &fmt::date(p.0, now),
                    &[
                        ("chart-1", t.stat_series_stored, &stored),
                        ("chart-2", t.m_protected, &protected),
                    ],
                ),
                dots: vec![
                    Dot {
                        class: "chart-1",
                        cx: r1(xs[i]),
                        cy: r1(y(p.1 as f64)),
                    },
                    Dot {
                        class: "chart-2",
                        cx: r1(xs[i]),
                        cy: r1(y(p.2 as f64)),
                    },
                ],
            }
        })
        .collect();

    // Five dates along the axis.
    let x_ticks = (0..5)
        .map(|i| {
            let ts = x0 + ((now - x0) as f64 * f64::from(i) / 4.0) as i64;
            let d = fmt::local_date(ts);
            Tick {
                pos: r1(x(ts)),
                label: if now - x0 > 180 * DAY {
                    Bucket::Month.axis(d)
                } else {
                    Bucket::Day.axis(d)
                },
            }
        })
        .collect();

    Some(LineChart {
        frame: Frame {
            w: W,
            h: H,
            left: LEFT,
            right,
            top: TOP,
            base,
            y_ticks: y_ticks(top, step, y),
            x_ticks,
        },
        lines,
        bands,
        quota: quota.map(|q| Reference {
            y: r1(y(q as f64)),
            label: format!("{} {}", t.stat_quota, fmt::bytes(q)),
        }),
        rows: points
            .iter()
            .rev()
            .map(|p| (fmt::date(p.0, now), fmt::bytes(p.1), fmt::bytes(p.2)))
            .collect(),
    })
}

// Column chart: new data per day / week / month ------------------------------

pub struct Column {
    pub slot_x: f64,
    pub slot_w: f64,
    /// Empty for a period without new data.
    pub path: String,
    pub tip: String,
}

pub struct ColumnChart {
    pub frame: Frame,
    pub title: String,
    pub cols: Vec<Column>,
    /// For the table view, newest first: (period, new data, backups) or
    /// (period, speed, duration).
    pub rows: Vec<(String, String, String)>,
}

/// A column with a 4px rounded top, square at the baseline.
fn column_path(x: f64, w: f64, y: f64, base: f64) -> String {
    let r = 4f64.min(w / 2.0).min(base - y);
    format!(
        "M{},{}V{}Q{},{} {},{}H{}Q{},{} {},{}V{}Z",
        r1(x),
        r1(base),
        r1(y + r),
        r1(x),
        r1(y),
        r1(x + r),
        r1(y),
        r1(x + w - r),
        r1(x + w),
        r1(y),
        r1(x + w),
        r1(y + r),
        r1(base),
    )
}

fn column_chart(
    backups: &[jobs::Job],
    bucket: Bucket,
    since: i64,
    now: i64,
) -> Option<ColumnChart> {
    let t = t();
    let mut sums: BTreeMap<NaiveDate, (u64, usize)> = BTreeMap::new();
    let mut d = bucket.start(fmt::local_date(since));
    let last = bucket.start(fmt::local_date(now));
    while d <= last {
        sums.insert(d, (0, 0));
        d = bucket.next(d);
    }
    for j in backups.iter().filter(|j| j.status == "ok") {
        let Some(at) = j.finished_at else { continue };
        if let Some(e) = sums.get_mut(&bucket.start(fmt::local_date(at))) {
            e.0 += j.data_added.unwrap_or(0).max(0) as u64;
            e.1 += 1;
        }
    }
    if sums.values().all(|v| v.1 == 0) {
        return None;
    }
    let entries: Vec<(NaiveDate, u64, String)> = sums
        .iter()
        .map(|(d, (bytes, count))| {
            let value = format!("+{}", fmt::bytes(*bytes));
            let count = (t.stat_n_backups)(*count);
            (
                *d,
                *bytes,
                tip(&bucket.label(*d, now), &[("chart-1", &count, &value)]),
            )
        })
        .collect();
    let (frame, cols) = columns(&entries, bucket, fmt::bytes);
    let rows = sums
        .iter()
        .rev()
        .filter(|(_, (_, c))| *c > 0)
        .map(|(d, (b, c))| {
            (
                bucket.label(*d, now),
                format!("+{}", fmt::bytes(*b)),
                fmt::int(*c as u64),
            )
        })
        .collect();
    Some(ColumnChart {
        frame,
        title: (t.stat_new_title)(bucket.index()),
        cols,
        rows,
    })
}

/// Frame and columns for one value per period: (period start, value, tooltip).
/// A value of 0 draws no column.
fn columns(
    entries: &[(NaiveDate, u64, String)],
    bucket: Bucket,
    label: impl Fn(u64) -> String,
) -> (Frame, Vec<Column>) {
    let right = W - 16.0;
    let base = H - BOTTOM;
    let max = entries.iter().map(|e| e.1).max().unwrap_or(0) as f64;
    let (top, step) = y_axis(max);
    let y = |v: f64| base - v / top * (base - TOP);
    let n = entries.len();
    let slot = (right - LEFT) / n.max(1) as f64;
    let bar = (slot - 2.0).clamp(1.0, 24.0);

    let cols = entries
        .iter()
        .enumerate()
        .map(|(i, (_, value, tip))| {
            let slot_x = LEFT + i as f64 * slot;
            let path = if *value > 0 {
                let h = (base - y(*value as f64)).max(2.0);
                column_path(slot_x + (slot - bar) / 2.0, bar, base - h, base)
            } else {
                String::new()
            };
            Column {
                slot_x: r1(slot_x),
                slot_w: r1(slot),
                path,
                tip: tip.clone(),
            }
        })
        .collect();
    let x_ticks = (0..6.min(n))
        .map(|k| {
            let i = if n > 1 { k * (n - 1) / 5.min(n - 1) } else { 0 };
            Tick {
                pos: r1(LEFT + (i as f64 + 0.5) * slot),
                label: bucket.axis(entries[i].0),
            }
        })
        .collect();
    (
        Frame {
            w: W,
            h: H,
            left: LEFT,
            right,
            top: TOP,
            base,
            y_ticks: y_ticks_with(top, step, y, label),
            x_ticks,
        },
        cols,
    )
}

// Column chart: backup speed per day / week / month --------------------------

/// Checked data and seconds of the successful backups that took at least a
/// second; their quotient is the speed.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Pace {
    bytes: u64,
    secs: u64,
    count: usize,
}

impl Pace {
    fn add(&mut self, j: &jobs::Job) {
        if j.status != "ok" {
            return;
        }
        let (Some(b), Some(d)) = (j.bytes_processed, j.duration_secs()) else {
            return;
        };
        if d < 1 {
            return;
        }
        self.bytes += b.max(0) as u64;
        self.secs += d as u64;
        self.count += 1;
    }

    fn per_sec(self) -> Option<u64> {
        (self.secs > 0).then(|| self.bytes / self.secs)
    }
}

fn speed_chart(backups: &[jobs::Job], bucket: Bucket, since: i64, now: i64) -> Option<ColumnChart> {
    let t = t();
    let mut paces: BTreeMap<NaiveDate, Pace> = BTreeMap::new();
    let mut d = bucket.start(fmt::local_date(since));
    let last = bucket.start(fmt::local_date(now));
    while d <= last {
        paces.insert(d, Pace::default());
        d = bucket.next(d);
    }
    for j in backups {
        let Some(at) = j.finished_at else { continue };
        if let Some(p) = paces.get_mut(&bucket.start(fmt::local_date(at))) {
            p.add(j);
        }
    }
    if paces.values().all(|p| p.count == 0) {
        return None;
    }
    let entries: Vec<(NaiveDate, u64, String)> = paces
        .iter()
        .map(|(d, p)| {
            let v = p.per_sec().unwrap_or(0);
            let tip = match p.per_sec() {
                Some(v) => tip(
                    &bucket.label(*d, now),
                    &[
                        ("chart-1", t.stat_col_speed, &speed(v)),
                        ("", t.stat_col_dur, &fmt::duration(p.secs)),
                        ("", t.stat_checked, &fmt::bytes(p.bytes)),
                    ],
                ),
                None => bucket.label(*d, now),
            };
            (*d, v, tip)
        })
        .collect();
    let (frame, cols) = columns(&entries, bucket, speed);
    let rows = paces
        .iter()
        .rev()
        .filter_map(|(d, p)| {
            Some((
                bucket.label(*d, now),
                speed(p.per_sec()?),
                fmt::duration(p.secs),
            ))
        })
        .collect();
    Some(ColumnChart {
        frame,
        title: (t.stat_speed_title)(bucket.index()),
        cols,
        rows,
    })
}

// Tables ---------------------------------------------------------------------

pub struct SourceRow {
    pub name: String,
    pub paused: bool,
    pub size: String,
    /// Share of the largest source, 0–100.
    pub bar: f64,
    pub files: String,
    pub new: String,
    pub avg: String,
    pub dur: String,
    pub speed: String,
    pub success: String,
}

pub struct BigRun {
    pub when: String,
    pub label: String,
    pub added: String,
    pub dur: String,
}

async fn source_rows(s: &AppState, backups: &[jobs::Job]) -> AppResult<Vec<SourceRow>> {
    let mut rows = Vec::new();
    for src in db::sources::all(&s.db).await? {
        let last_ok = jobs::last_for_source(&s.db, src.id, true).await?;
        let mine: Vec<&jobs::Job> = backups
            .iter()
            .filter(|j| j.source_id == Some(src.id))
            .collect();
        if last_ok.is_none() && mine.is_empty() {
            continue;
        }
        let ok: Vec<&&jobs::Job> = mine.iter().filter(|j| j.status == "ok").collect();
        let new: u64 = ok
            .iter()
            .map(|j| j.data_added.unwrap_or(0).max(0) as u64)
            .sum();
        let durs: Vec<i64> = ok.iter().filter_map(|j| j.duration_secs()).collect();
        let mut pace = Pace::default();
        for j in &mine {
            pace.add(j);
        }
        let dash = || "–".to_string();
        let size = last_ok
            .as_ref()
            .and_then(|j| j.bytes_processed)
            .unwrap_or(0)
            .max(0) as u64;
        rows.push((
            size,
            SourceRow {
                name: src.name.clone(),
                paused: !src.enabled,
                size: if last_ok.is_some() {
                    fmt::bytes(size)
                } else {
                    dash()
                },
                bar: 0.0,
                files: last_ok
                    .as_ref()
                    .and_then(|j| j.files_processed)
                    .map_or_else(dash, |f| fmt::int(f.max(0) as u64)),
                new: if ok.is_empty() {
                    dash()
                } else {
                    format!("+{}", fmt::bytes(new))
                },
                avg: if ok.is_empty() {
                    dash()
                } else {
                    format!("+{}", fmt::bytes(new / ok.len() as u64))
                },
                dur: if durs.is_empty() {
                    dash()
                } else {
                    fmt::duration((durs.iter().sum::<i64>() / durs.len() as i64).max(0) as u64)
                },
                speed: pace.per_sec().map_or_else(dash, speed),
                success: if mine.is_empty() {
                    dash()
                } else {
                    format!("{} / {}", ok.len(), mine.len())
                },
            },
        ));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    let max = rows.first().map_or(0, |r| r.0).max(1) as f64;
    Ok(rows
        .into_iter()
        .map(|(size, mut r)| {
            r.bar = r1(size as f64 / max * 100.0);
            r
        })
        .collect())
}

fn biggest(backups: &[jobs::Job], now: i64) -> Vec<BigRun> {
    let mut ok: Vec<&jobs::Job> = backups
        .iter()
        .filter(|j| j.status == "ok" && j.data_added.unwrap_or(0) > 0)
        .collect();
    ok.sort_by_key(|j| std::cmp::Reverse(j.data_added.unwrap_or(0)));
    ok.into_iter()
        .take(5)
        .map(|j| BigRun {
            when: fmt::when(j.started_at.unwrap_or(j.queued_at), now),
            label: j.label.clone(),
            added: format!("+{}", fmt::bytes(j.data_added.unwrap_or(0) as u64)),
            dur: j
                .duration_secs()
                .map(|d| fmt::duration(d.max(0) as u64))
                .unwrap_or_default(),
        })
        .collect()
}

// Page -----------------------------------------------------------------------

pub struct RangeLink {
    pub key: &'static str,
    pub label: &'static str,
    pub current: bool,
}

#[derive(Template)]
#[template(path = "statistics.html")]
struct Page {
    layout: Layout,
    intro: String,
    ranges: Vec<RangeLink>,
    metrics: Vec<Metric>,
    storage: Option<LineChart>,
    new_data: Option<ColumnChart>,
    new_title: String,
    speed: Option<ColumnChart>,
    speed_title: String,
    sources: Vec<SourceRow>,
    largest: Vec<BigRun>,
}

#[derive(Deserialize)]
struct Params {
    range: Option<String>,
}

/// `+1.2 GB` / `−300 MB`
fn signed_bytes(delta: i64) -> String {
    let sign = if delta < 0 { '−' } else { '+' };
    format!("{sign}{}", fmt::bytes(delta.unsigned_abs()))
}

async fn page(
    State(s): State<AppState>,
    theme: Theme,
    Query(q): Query<Params>,
) -> AppResult<Response> {
    let t = t();
    let now = db::now();
    let range = Range::parse(q.range.as_deref());
    let since = match range.days() {
        Some(d) => now - d * DAY,
        None => db::stats::first_record(&s.db)
            .await?
            .unwrap_or(now - 30 * DAY)
            .min(now - DAY),
    };
    let span_days = ((now - since) / DAY).max(1);
    let bucket = match range {
        Range::Days30 | Range::Days90 => Bucket::Day,
        Range::Year => Bucket::Week,
        Range::All => Bucket::for_span(span_days),
    };

    let latest = db::stats::latest(&s.db).await?;
    let history = db::stats::since(&s.db, since).await?;
    let backups = jobs::backups_since(&s.db, since).await?;
    let snaps = db::snapshots::all(&s.db).await?;
    let dash = || "–".to_string();

    let stored = match (&latest, history.first()) {
        (Some(l), Some(f)) if history.len() > 1 => Metric {
            label: t.stat_stored,
            value: fmt::bytes(l.stored_bytes as u64),
            sub: match l.stored_bytes - f.stored_bytes {
                0 => t.stat_unchanged.into(),
                d => (t.stat_change)(&signed_bytes(d)),
            },
            tone: "",
        },
        (Some(l), _) => Metric {
            label: t.stat_stored,
            value: fmt::bytes(l.stored_bytes as u64),
            sub: s.target_name(),
            tone: "",
        },
        (None, _) => Metric {
            label: t.stat_stored,
            value: dash(),
            sub: t.m_no_data.into(),
            tone: "",
        },
    };

    let sized: Vec<u64> = snaps
        .iter()
        .filter_map(|s| s.total_bytes_processed)
        .collect();
    let logical: u64 = sized.iter().sum();
    let dedup = match &latest {
        Some(l) if logical > 0 => Metric {
            label: t.stat_dedup,
            value: fmt::bytes(logical.saturating_sub(l.stored_bytes as u64)),
            sub: (t.stat_dedup_sub)(&fmt::bytes(logical), sized.len()),
            tone: "",
        },
        _ => Metric {
            label: t.stat_dedup,
            value: dash(),
            sub: t.m_no_data.into(),
            tone: "",
        },
    };

    let ok = backups.iter().filter(|j| j.status == "ok").count();
    let failed = backups.len() - ok;
    let runs = Metric {
        label: t.stat_backups,
        value: fmt::int(backups.len() as u64),
        sub: if backups.is_empty() {
            t.stat_no_backups.into()
        } else {
            (t.stat_success)(
                super::pages::percent(ok as u64, backups.len() as u64),
                failed,
            )
        },
        tone: "",
    };

    let added: u64 = backups
        .iter()
        .filter(|j| j.status == "ok")
        .map(|j| j.data_added.unwrap_or(0).max(0) as u64)
        .sum();
    let new = Metric {
        label: t.stat_new,
        value: if backups.is_empty() {
            dash()
        } else {
            format!("+{}", fmt::bytes(added))
        },
        sub: if backups.is_empty() {
            t.stat_no_backups.into()
        } else {
            (t.stat_per_day)(&fmt::bytes(added / span_days as u64))
        },
        tone: "",
    };

    let ranges = [
        (Range::Days30, "30", t.stat_range_30),
        (Range::Days90, "90", t.stat_range_90),
        (Range::Year, "365", t.stat_range_365),
        (Range::All, "all", t.stat_range_all),
    ]
    .into_iter()
    .map(|(r, key, label)| RangeLink {
        key,
        label,
        current: r == range,
    })
    .collect();

    let page = Page {
        layout: Layout::new(&s, theme, "stats").await?,
        intro: (t.stat_intro)(s.rustic().map(|_| s.target_name()).as_deref()),
        ranges,
        metrics: vec![stored, dedup, runs, new],
        storage: line_chart(&daily(&history), since, now, s.cfg.storage_quota_bytes),
        new_data: column_chart(&backups, bucket, since, now),
        new_title: (t.stat_new_title)(bucket.index()),
        speed: speed_chart(&backups, bucket, since, now),
        speed_title: (t.stat_speed_title)(bucket.index()),
        sources: source_rows(&s, &backups).await?,
        largest: biggest(&backups, now),
    };
    Ok(Html(page.render()?).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_steps() {
        assert_eq!(nice_step(400.0), 100.0);
        assert_eq!(nice_step(900.0), 250.0);
        assert_eq!(nice_step(7_000_000_000.0), 2_000_000_000.0);
        assert_eq!(y_axis(950.0), (1000.0, 250.0));
        assert_eq!(y_axis(0.0), (1.0, 1.0));
    }

    #[test]
    fn buckets() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(); // a Thursday
        assert_eq!(
            Bucket::Week.start(d),
            NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()
        );
        assert_eq!(
            Bucket::Month.next(Bucket::Month.start(d)),
            NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
        );
        assert_eq!(Bucket::for_span(90), Bucket::Day);
        assert_eq!(Bucket::for_span(400), Bucket::Week);
        assert_eq!(Bucket::for_span(1000), Bucket::Month);
        assert_eq!(Range::parse(Some("nonsense")), Range::Days90);
    }

    #[test]
    fn columns_are_rounded_on_top_only() {
        assert_eq!(
            column_path(10.0, 20.0, 50.0, 100.0),
            "M10,100V54Q10,50 14,50H26Q30,50 30,54V100Z"
        );
    }

    fn backup(status: &str, bytes: i64, secs: i64) -> jobs::Job {
        jobs::Job {
            id: 1,
            kind: jobs::KIND_BACKUP.into(),
            source_id: Some(1),
            label: String::new(),
            status: status.into(),
            queued_at: 0,
            started_at: Some(100),
            finished_at: Some(100 + secs),
            snapshot_id: None,
            files_processed: None,
            bytes_processed: Some(bytes),
            data_added: None,
            error: None,
            stderr: None,
            payload: None,
            result: None,
        }
    }

    #[test]
    fn pace_weighs_by_duration() {
        let mut p = Pace::default();
        p.add(&backup("ok", 1_000_000_000, 10)); // 100 MB/s
        p.add(&backup("ok", 0, 90)); // a slow one counts with its time
        p.add(&backup("failed", 5_000_000_000, 10)); // ignored
        p.add(&backup("ok", 5_000_000_000, 0)); // too short to measure
        assert_eq!(p.count, 2);
        assert_eq!(p.per_sec(), Some(10_000_000));
        assert_eq!(Pace::default().per_sec(), None);
        assert_eq!(speed(45_000_000), "45 MB/s");
    }

    #[test]
    fn signed() {
        assert_eq!(signed_bytes(1_500_000), "+1.5 MB");
        assert_eq!(signed_bytes(-2_000), "−2.0 KB");
    }
}
