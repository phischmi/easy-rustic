//! "Aufbewahrung": how long old states stay, the weekly cleanup and the
//! storage limit.

use std::collections::BTreeMap;

use askama::Template;
use axum::{
    Form, Router,
    extract::{Query, State},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use chrono::{Datelike, TimeZone};

use super::{fmt, pages::Layout, theme::Theme};
use crate::{
    app::AppState,
    db::{self, jobs, snapshots},
    engine::{Retention, Snapshot},
    error::AppResult,
    rollover, scheduler,
    settings::PRESETS,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/aufbewahrung", get(page).post(save))
        .route("/aufbewahrung/aufraeumen", post(clean_now))
}

/// Cleanup older than this is a problem.
pub const CLEANUP_OVERDUE_DAYS: i64 = 14;

const LIMITS: [u32; 4] = [365, 104, 120, 50];

// ---------------------------------------------------------------------------
// What a rule set keeps

/// The times kept by `keep` out of `times` (any order), as rustic's
/// `forget` decides: going from new to old, a state counts for a rule when
/// it starts a new day/week/month/year compared with the next newer one, and
/// the oldest state always counts while the rule has room.
pub fn kept(times: &[i64], keep: Retention) -> Vec<i64> {
    let tz = fmt::tz();
    let mut sorted = times.to_vec();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let mut left = [keep.daily, keep.weekly, keep.monthly, keep.yearly];
    let mut prev: Option<[i64; 4]> = None;
    let mut out = Vec::new();
    let count = sorted.len();
    for (i, t) in sorted.into_iter().enumerate() {
        let Some(d) = tz.timestamp_opt(t, 0).single().map(|d| d.date_naive()) else {
            continue;
        };
        let iso = d.iso_week();
        let buckets = [
            i64::from(d.year()) * 1000 + i64::from(d.ordinal()),
            i64::from(iso.year()) * 100 + i64::from(iso.week()),
            i64::from(d.year()) * 100 + i64::from(d.month()),
            i64::from(d.year()),
        ];
        let oldest = i + 1 == count;
        let mut keep_it = false;
        for r in 0..4 {
            let new_bucket = prev.is_none_or(|p| p[r] != buckets[r]);
            if (oldest || new_bucket) && left[r] > 0 {
                left[r] -= 1;
                keep_it = true;
            }
        }
        prev = Some(buckets);
        if keep_it {
            out.push(t);
        }
    }
    out
}

/// With one backup a day: how many points in time stay, and the oldest.
pub fn long_run(keep: Retention, now: i64) -> (usize, i64) {
    let days = 366 * (i64::from(keep.yearly) + 1) + 31 * i64::from(keep.monthly) + 400;
    let times: Vec<i64> = (0..days).map(|i| now - i * 86_400).collect();
    let k = kept(&times, keep);
    (k.len(), k.last().copied().unwrap_or(now))
}

/// States that would go now, over all sources.
fn would_remove(snaps: &[Snapshot], keep: Retention) -> usize {
    let mut groups: BTreeMap<(&str, &[String]), Vec<i64>> = BTreeMap::new();
    for s in snaps {
        groups
            .entry((s.hostname.as_str(), s.paths.as_slice()))
            .or_default()
            .push(s.time);
    }
    groups.values().map(|t| t.len() - kept(t, keep).len()).sum()
}

fn plural(n: u32, one: &str, many: &str) -> String {
    match n {
        0 => "keine".into(),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

fn month_year(ts: i64) -> String {
    let full = fmt::date(ts, i64::MAX);
    full.split_once(". ")
        .map_or(full.clone(), |(_, rest)| rest.to_string())
}

// ---------------------------------------------------------------------------
// Page

pub struct PresetView {
    pub index: usize,
    pub name: &'static str,
    pub desc: &'static str,
    pub est: String,
    pub current: bool,
}

pub struct RuleView {
    pub name: &'static str,
    pub label: &'static str,
    pub value: String,
    pub less: u32,
    pub more: u32,
    pub at_min: bool,
    pub at_max: bool,
}

#[derive(Template)]
#[template(path = "retention.html")]
struct Page {
    layout: Layout,
    keep: Retention,
    limit_on: bool,
    presets: Vec<PresetView>,
    rules: Vec<RuleView>,
    command: String,
    points: usize,
    oldest: String,
    remove_now: usize,
    stored: Option<(String, String, u8)>,
    changed: bool,
    saved: bool,
    cleanup_when: String,
    cleanup_text: String,
    cleanup_tone: &'static str,
    cleanup_status: String,
    has_quota: bool,
    limit_text: String,
}

fn desc(i: usize) -> &'static str {
    match i {
        0 => "Eine Woche täglich, danach ein Stand pro Monat für ein halbes Jahr.",
        1 => "Zwei Wochen täglich, zwei Monate wöchentlich, ein Jahr monatlich.",
        _ => "Ein Monat täglich, ein halbes Jahr wöchentlich, dazu Jahresstände.",
    }
}

/// The draft from the query, in field order: the hidden fields come first,
/// so a preset or a –/+ button (sent last) wins.
fn draft(q: &[(String, String)], saved: Retention, limit: bool) -> (Retention, bool, bool) {
    if q.is_empty() {
        return (saved, limit, false);
    }
    let mut k = saved;
    for (n, v) in q {
        let Ok(v) = v.parse::<u32>() else { continue };
        match n.as_str() {
            "vorlage" => {
                if let Some(p) = PRESETS.get(v as usize) {
                    k = p.1;
                }
            }
            "d" => k.daily = v.clamp(1, LIMITS[0]),
            "w" => k.weekly = v.min(LIMITS[1]),
            "m" => k.monthly = v.min(LIMITS[2]),
            "y" => k.yearly = v.min(LIMITS[3]),
            _ => {}
        }
    }
    let limit = q.iter().any(|(n, _)| n == "grenze");
    (k, limit, true)
}

fn cron_words(expr: &str) -> String {
    const DAYS: [&str; 7] = [
        "Sonntag",
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
    ];
    let f: Vec<&str> = expr.split_whitespace().collect();
    if let [m, h, "*", "*", d] = f.as_slice()
        && let (Ok(m), Ok(h), Ok(d)) = (m.parse::<u32>(), h.parse::<u32>(), d.parse::<usize>())
        && m < 60
        && h < 24
        && d < 7
    {
        return format!("Jeden {} um {h:02}:{m:02} Uhr", DAYS[d]);
    }
    let s = scheduler::describe(expr);
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or(s)
}

async fn page(
    State(s): State<AppState>,
    theme: Theme,
    Query(q): Query<Vec<(String, String)>>,
) -> AppResult<Response> {
    let now = db::now();
    let set = s.settings.get();
    let saved = q.iter().any(|(n, _)| n == "gespeichert");
    let q: Vec<_> = q.into_iter().filter(|(n, _)| n != "gespeichert").collect();
    let (keep, limit_on, is_draft) = draft(&q, set.retention, set.storage_limit);
    let changed = is_draft && (keep != set.retention || limit_on != set.storage_limit);

    let presets = PRESETS
        .iter()
        .enumerate()
        .map(|(i, (name, p))| {
            let (n, oldest) = long_run(*p, now);
            PresetView {
                index: i,
                name,
                desc: desc(i),
                est: format!(
                    "{n} Stände, bis {}{}",
                    month_year(oldest),
                    if i == 1 { " · empfohlen" } else { "" }
                ),
                current: *p == keep,
            }
        })
        .collect();
    let rule = |name, label, v: u32, one, many, min: u32, max: u32| RuleView {
        name,
        label,
        value: plural(v, one, many),
        less: v.saturating_sub(1).max(min),
        more: (v + 1).min(max),
        at_min: v <= min,
        at_max: v >= max,
    };
    let rules = vec![
        rule(
            "d",
            "Jeden Tag einen Stand behalten für",
            keep.daily,
            "Tag",
            "Tage",
            1,
            LIMITS[0],
        ),
        rule(
            "w",
            "Danach jede Woche einen Stand für",
            keep.weekly,
            "Woche",
            "Wochen",
            0,
            LIMITS[1],
        ),
        rule(
            "m",
            "Danach jeden Monat einen Stand für",
            keep.monthly,
            "Monat",
            "Monate",
            0,
            LIMITS[2],
        ),
        rule(
            "y",
            "Danach jedes Jahr einen Stand für",
            keep.yearly,
            "Jahr",
            "Jahre",
            0,
            LIMITS[3],
        ),
    ];
    let (points, oldest) = long_run(keep, now);
    let snaps = snapshots::all(&s.db).await?;
    let stats = db::stats::latest(&s.db).await?;
    let quota = s.cfg.storage_quota_bytes;
    let stored = stats.map(|st| {
        let b = st.stored_bytes.max(0) as u64;
        match quota {
            Some(q) if q > 0 => (
                fmt::bytes(b),
                format!("von {}", fmt::bytes(q)),
                (b.saturating_mul(100) / q).min(100) as u8,
            ),
            _ => (fmt::bytes(b), "belegt".into(), 0),
        }
    });

    // Cleanup
    let last = jobs::recent(&s.db, jobs::KIND_CLEANUP, 1).await?.pop();
    let last_ok = jobs::last_ok(&s.db, jobs::KIND_CLEANUP).await?;
    let next = scheduler::next_run(&set.cleanup_schedule, s.cfg.timezone, chrono::Utc::now())
        .map(|t| fmt::when(t.timestamp(), now));
    let (cleanup_text, cleanup_tone, cleanup_status) = match &last {
        None => (
            match &next {
                Some(n) => format!("Noch nie gelaufen. Zum ersten Mal: {n}."),
                None => "Noch nie gelaufen.".into(),
            },
            "muted",
            "Wartet auf den ersten Lauf".to_string(),
        ),
        Some(j) if j.status == "failed" => (
            format!(
                "Zuletzt {} fehlgeschlagen: {}",
                fmt::ago(j.finished_at.unwrap_or(j.queued_at), now),
                j.error.clone().unwrap_or_default()
            ),
            "error",
            "Fehlgeschlagen".into(),
        ),
        Some(j) if j.status == "ok" => (
            format!(
                "Zuletzt {} – {}.",
                fmt::ago(j.finished_at.unwrap_or(j.queued_at), now),
                j.result.clone().unwrap_or_default()
            ),
            "ok",
            "Läuft regelmäßig".into(),
        ),
        Some(_) => ("Läuft gerade oder wartet.".into(), "info", "Läuft".into()),
    };
    let overdue = cleanup_overdue(last_ok.and_then(|j| j.finished_at), &s, now).await?;
    let (cleanup_tone, cleanup_status) = if overdue && cleanup_tone != "error" {
        (
            "warn",
            format!("Seit über {CLEANUP_OVERDUE_DAYS} Tagen nicht aufgeräumt"),
        )
    } else {
        (cleanup_tone, cleanup_status)
    };

    // Storage limit
    let state = rollover::load(&s.db).await?;
    let limit_text = if quota.is_none() {
        "Braucht ein Kontingent: EASY_RUSTIC_STORAGE_QUOTA_GB ist nicht gesetzt.".into()
    } else if state.blocked {
        "Ausgesetzt: Das letzte Backup war auffällig groß. Es wurde nichts gelöscht.".into()
    } else if state.too_small {
        "Das Kontingent reicht nicht, obwohl alte Stände gelöscht wurden.".into()
    } else {
        match &state.last {
            Some(r) => format!(
                "Zuletzt {}: {} gelöscht, {} frei",
                fmt::ago(r.at, now),
                if r.removed == 1 {
                    "1 Stand".into()
                } else {
                    format!("{} Stände", r.removed)
                },
                fmt::bytes(r.freed_bytes)
            ),
            None => "Bisher nie ausgelöst".into(),
        }
    };

    let page = Page {
        layout: Layout::new(&s, theme, "retention").await?,
        command: keep.command(),
        keep,
        limit_on,
        presets,
        rules,
        points,
        oldest: month_year(oldest),
        remove_now: would_remove(&snaps, keep),
        stored,
        changed,
        saved,
        cleanup_when: cron_words(&set.cleanup_schedule),
        cleanup_text,
        cleanup_tone,
        cleanup_status,
        has_quota: quota.is_some(),
        limit_text,
    };
    Ok(Html(page.render()?).into_response())
}

/// No successful cleanup for two weeks (counted from the first backup).
pub async fn cleanup_overdue(last_ok: Option<i64>, s: &AppState, now: i64) -> AppResult<bool> {
    let since = match last_ok {
        Some(t) => t,
        None => match jobs::recent(&s.db, jobs::KIND_BACKUP, i64::MAX)
            .await?
            .last()
        {
            Some(first) => first.queued_at,
            None => return Ok(false),
        },
    };
    Ok(now - since > CLEANUP_OVERDUE_DAYS * 86_400)
}

async fn save(
    State(s): State<AppState>,
    Form(f): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let set = s.settings.get();
    let (keep, limit, _) = draft(&f, set.retention, set.storage_limit);
    // Without a quota the switch is disabled and not sent.
    let limit = if s.cfg.storage_quota_bytes.is_some() {
        limit
    } else {
        set.storage_limit
    };
    s.settings
        .update(|st| {
            st.retention = keep;
            st.storage_limit = limit;
        })
        .await?;
    Ok(Redirect::to("/aufbewahrung?gespeichert=1").into_response())
}

async fn clean_now(State(s): State<AppState>) -> AppResult<Response> {
    s.queue.cleanup().await?;
    Ok(Redirect::to("/").into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_in_the_long_run() {
        fmt::set_timezone(chrono_tz::Europe::Berlin);
        let now = 1_765_300_000;
        let (n, oldest) = long_run(PRESETS[0].1, now);
        // 7 days plus 6 month-ends, one of which may fall into the last week.
        assert!((12..=13).contains(&n), "{n}");
        assert!(now - oldest > 120 * 86_400, "{}", (now - oldest) / 86_400);
        let (n, _) = long_run(PRESETS[1].1, now);
        assert!((28..=34).contains(&n), "{n}");
    }

    #[test]
    fn buttons_override_the_hidden_fields() {
        let q = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        let saved = PRESETS[1].1;
        let hidden = [("d", "14"), ("w", "8"), ("m", "12"), ("y", "0")];
        let (k, limit, _) = draft(
            &q(&[&hidden[..], &[("vorlage", "0")]].concat()),
            saved,
            true,
        );
        assert_eq!(k, PRESETS[0].1);
        assert!(!limit);
        let (k, _, _) = draft(
            &q(&[&hidden[..], &[("d", "0"), ("grenze", "on")]].concat()),
            saved,
            true,
        );
        assert_eq!(k.daily, 1);
    }

    #[test]
    fn removal_counts_per_source() {
        let day = 86_400;
        let snap = |t: i64, p: &str| Snapshot {
            id: format!("{t}{p}"),
            time: t,
            hostname: "nas".into(),
            paths: vec![p.into()],
            total_bytes_processed: None,
        };
        let now = 1_765_300_000;
        let snaps: Vec<Snapshot> = (0..10)
            .flat_map(|i| [snap(now - i * day, "/a"), snap(now - i * day, "/b")])
            .collect();
        let keep = Retention {
            daily: 7,
            weekly: 0,
            monthly: 0,
            yearly: 0,
        };
        assert_eq!(would_remove(&snaps, keep), 6);
    }

    #[test]
    fn the_oldest_state_stays_like_in_rustic() {
        fmt::set_timezone(chrono_tz::Europe::Berlin);
        let now = 1_765_300_000;
        let keep = Retention {
            daily: 7,
            weekly: 0,
            monthly: 6,
            yearly: 0,
        };
        assert_eq!(kept(&[now, now - 3600, now - 7200], keep).len(), 2);
    }
}
