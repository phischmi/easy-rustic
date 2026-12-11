//! Formatting of numbers, sizes, durations and dates in the current language.

use std::sync::OnceLock;

use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc};
use chrono_tz::Tz;

use crate::i18n::t;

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

/// `18420` → `18.420` (German) or `18,420`
pub fn int(n: u64) -> String {
    let sep = t().thousands_sep;
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push_str(sep);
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
        format!("{:.1} {}", v, UNITS[u]).replace('.', t().decimal_sep)
    }
}

/// `6 Min`, `unter 1 Min`, `1 Std 5 Min`
pub fn duration(secs: u64) -> String {
    let min = (secs + 30) / 60;
    (t().duration)(min / 60, min % 60)
}

/// A calendar day relative to today.
pub enum Day {
    Today,
    Yesterday,
    Date {
        /// 0 = Monday
        weekday: usize,
        day: u32,
        month0: usize,
        /// Only when it is not the current year.
        year: Option<i32>,
    },
}

fn day_of(ts: i64, now: i64) -> Day {
    let t = local(ts);
    let today = local(now).date_naive();
    let d = t.date_naive();
    if d == today {
        Day::Today
    } else if today.pred_opt() == Some(d) {
        Day::Yesterday
    } else {
        Day::Date {
            weekday: t.weekday().num_days_from_monday() as usize,
            day: t.day(),
            month0: t.month0() as usize,
            year: (t.year() != local(now).year()).then_some(t.year()),
        }
    }
}

/// `Heute, 02:14 Uhr`, `Gestern, 02:11 Uhr`, `So, 7. Dez, 02:19 Uhr`
pub fn when(ts: i64, now: i64) -> String {
    (t().when)(&day_of(ts, now), &clock(ts))
}

/// `Heute`, `Gestern`, `Sa, 6. Dez`
pub fn day(ts: i64, now: i64) -> String {
    (t().day)(&day_of(ts, now))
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

/// Inside a sentence: `heute um 02:14 Uhr`, `am So, 7. Dez, 02:19 Uhr`
pub fn when_lower(ts: i64, now: i64) -> String {
    (t().when_in_text)(&day_of(ts, now), &clock(ts))
}

/// `12. Juni` (with the year if it is not the current one)
pub fn date(ts: i64, now: i64) -> String {
    let d = local(ts);
    let year = (d.year() != local(now).year()).then_some(d.year());
    (t().date)(d.day(), d.month0() as usize, year)
}

/// The local calendar day of a time.
pub fn local_date(ts: i64) -> chrono::NaiveDate {
    local(ts).date_naive()
}

/// Start of a local calendar day as unix time.
pub fn day_start(d: chrono::NaiveDate) -> i64 {
    let midnight = d.and_hms_opt(0, 0, 0).expect("midnight");
    tz().from_local_datetime(&midnight)
        .earliest()
        .map_or_else(|| midnight.and_utc().timestamp(), |t| t.timestamp())
}

/// `vor 3 Tagen`
pub fn ago(ts: i64, now: i64) -> String {
    (t().ago)((now - ts).max(0))
}

/// `Guten Morgen` / `Guten Tag` / `Guten Abend`
pub fn greeting(now: i64) -> &'static str {
    let g = &t().greetings;
    match local(now).hour() {
        5..11 => g[0],
        11..18 => g[1],
        _ => g[2],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        // Checks the German texts; the default language is English.
        crate::i18n::Lang::De.with(|| {
            assert_eq!(int(18420), "18.420");
            assert_eq!(int(999), "999");
            assert_eq!(int(1_000_000), "1.000.000");
            assert_eq!(bytes(0), "0 B");
            assert_eq!(bytes(1_200_000_000), "1,2 GB");
            assert_eq!(bytes(214_000_000_000), "214 GB");
            assert_eq!(bytes(840_000_000), "840 MB");
        })
    }

    #[test]
    fn durations() {
        // Checks the German texts; the default language is English.
        crate::i18n::Lang::De.with(|| {
            assert_eq!(duration(10), "unter 1 Min");
            assert_eq!(duration(360), "6 Min");
            assert_eq!(duration(3900), "1 Std 5 Min");
            assert_eq!(duration(7200), "2 Std");
        })
    }

    #[test]
    fn dates() {
        // Checks the German texts; the default language is English.
        crate::i18n::Lang::De.with(|| {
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
        })
    }

    #[tokio::test]
    async fn english() {
        set_timezone(chrono_tz::Europe::Berlin);
        let now = 1_796_803_200;
        crate::i18n::Lang::En
            .scope(async {
                assert_eq!(int(18420), "18,420");
                assert_eq!(bytes(1_200_000_000), "1.2 GB");
                assert_eq!(duration(3900), "1 h 5 min");
                assert_eq!(when(now - 6 * 3600, now), "Today, 03:00");
                assert_eq!(when(now - 54 * 3600, now), "Mon, Dec 7, 03:00");
                assert_eq!(when_lower(now - 54 * 3600, now), "on Mon, Dec 7, 03:00");
                assert_eq!(date(now - 180 * 86_400, now), "June 12");
                assert_eq!(ago(now - 3 * 86_400, now), "3 days ago");
                assert_eq!(ago(now - 3600, now), "1 hour ago");
            })
            .await;
    }
}
