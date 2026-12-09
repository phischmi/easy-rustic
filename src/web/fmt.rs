//! German formatting of numbers, sizes, durations and dates.

use std::sync::OnceLock;

use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc};
use chrono_tz::Tz;

static TZ: OnceLock<Tz> = OnceLock::new();

pub fn set_timezone(tz: Tz) {
    let _ = TZ.set(tz);
}

pub fn tz() -> Tz {
    *TZ.get().unwrap_or(&chrono_tz::Europe::Berlin)
}

fn local(ts: i64) -> DateTime<Tz> {
    tz().timestamp_opt(ts, 0).single().unwrap_or_else(|| {
        Utc.timestamp_opt(0, 0)
            .single()
            .expect("epoch")
            .with_timezone(&tz())
    })
}

/// `18420` → `18.420`
pub fn int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Decimal units: `1,2 GB`, `214 GB`, `840 MB`.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 || v >= 10.0 {
        format!("{} {}", v.round() as u64, UNITS[u])
    } else {
        format!("{:.1} {}", v, UNITS[u]).replace('.', ",")
    }
}

/// `6 Min`, `< 1 Min`, `1 Std 5 Min`
pub fn duration(secs: u64) -> String {
    let min = (secs + 30) / 60;
    match min {
        0 => "unter 1 Min".into(),
        1..=59 => format!("{min} Min"),
        _ if min.is_multiple_of(60) => format!("{} Std", min / 60),
        _ => format!("{} Std {} Min", min / 60, min % 60),
    }
}

const WEEKDAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
const MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "März", "Apr", "Mai", "Juni", "Juli", "Aug", "Sep", "Okt", "Nov", "Dez",
];

/// `Heute, 02:14 Uhr`, `Gestern, 02:11 Uhr`, `So, 7. Dez, 02:19 Uhr`
pub fn when(ts: i64, now: i64) -> String {
    let t = local(ts);
    let today = local(now).date_naive();
    let time = format!("{:02}:{:02} Uhr", t.hour(), t.minute());
    let d = t.date_naive();
    if d == today {
        format!("Heute, {time}")
    } else if today.pred_opt() == Some(d) {
        format!("Gestern, {time}")
    } else {
        let wd = WEEKDAYS[t.weekday().num_days_from_monday() as usize];
        let m = MONTHS_SHORT[t.month0() as usize];
        if t.year() == local(now).year() {
            format!("{wd}, {}. {m}, {time}", t.day())
        } else {
            format!("{wd}, {}. {m} {}, {time}", t.day(), t.year())
        }
    }
}

/// `Heute`, `Gestern`, `Sa, 6. Dez`
pub fn day(ts: i64, now: i64) -> String {
    let w = when(ts, now);
    w.rsplit_once(", ")
        .map_or(w.clone(), |(d, _)| d.to_string())
}

/// `02:14`
pub fn clock(ts: i64) -> String {
    let t = local(ts);
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// `2026-12-09`, the local day.
pub fn day_key(ts: i64) -> String {
    local(ts).format("%Y-%m-%d").to_string()
}

/// `2026-12-09_1430`, for folder names.
pub fn stamp(ts: i64) -> String {
    local(ts).format("%Y-%m-%d_%H%M").to_string()
}

/// `heute um 02:14 Uhr`
pub fn when_lower(ts: i64, now: i64) -> String {
    let w = when(ts, now);
    match w.split_once(", ") {
        Some(("Heute" | "Gestern", time)) => {
            format!(
                "{} um {time}",
                w.split(',').next().unwrap_or("").to_lowercase()
            )
        }
        _ => format!("am {w}"),
    }
}

/// `12. Juni` (with the year if it is not the current one)
pub fn date(ts: i64, now: i64) -> String {
    let t = local(ts);
    let m = MONTHS[t.month0() as usize];
    if t.year() == local(now).year() {
        format!("{}. {m}", t.day())
    } else {
        format!("{}. {m} {}", t.day(), t.year())
    }
}

/// `vor 3 Tagen`
pub fn ago(ts: i64, now: i64) -> String {
    let s = (now - ts).max(0);
    match s {
        0..60 => "gerade eben".into(),
        60..3600 => plural(s / 60, "vor 1 Minute", "Minuten"),
        3600..86_400 => plural(s / 3600, "vor 1 Stunde", "Stunden"),
        _ => plural(s / 86_400, "vor 1 Tag", "Tagen"),
    }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    if n == 1 {
        one.into()
    } else {
        format!("vor {n} {many}")
    }
}

/// `Guten Morgen` / `Guten Tag` / `Guten Abend`
pub fn greeting(now: i64) -> &'static str {
    match local(now).hour() {
        5..11 => "Guten Morgen",
        11..18 => "Guten Tag",
        _ => "Guten Abend",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(int(18420), "18.420");
        assert_eq!(int(999), "999");
        assert_eq!(int(1_000_000), "1.000.000");
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1_200_000_000), "1,2 GB");
        assert_eq!(bytes(214_000_000_000), "214 GB");
        assert_eq!(bytes(840_000_000), "840 MB");
    }

    #[test]
    fn durations() {
        assert_eq!(duration(10), "unter 1 Min");
        assert_eq!(duration(360), "6 Min");
        assert_eq!(duration(3900), "1 Std 5 Min");
        assert_eq!(duration(7200), "2 Std");
    }

    #[test]
    fn dates() {
        set_timezone(chrono_tz::Europe::Berlin);
        // 2026-12-09 08:00 UTC = 09:00 in Berlin.
        let now = 1_796_803_200;
        assert_eq!(when(now - 6 * 3600, now), "Heute, 03:00 Uhr");
        assert_eq!(when(now - 30 * 3600, now), "Gestern, 03:00 Uhr");
        assert_eq!(when(now - 54 * 3600, now), "Mo, 7. Dez, 03:00 Uhr");
        assert_eq!(when_lower(now - 6 * 3600, now), "heute um 03:00 Uhr");
        assert_eq!(date(now - 180 * 86_400, now), "12. Juni");
        assert_eq!(ago(now - 3 * 86_400, now), "vor 3 Tagen");
        assert_eq!(ago(now - 3600, now), "vor 1 Stunde");
    }
}
