//! Dates and times without a date library (rulebook §11: no dependency for this).
//!
//! The collector writes UTC (`2026-12-17T14:22:00Z`, docs/PLAN.md "Vitals file
//! contract"); the screen shows local time. The local offset comes from
//! `date +%z` and is read again at every fetch, so a DST change shows within
//! one refresh. That one offset is used for every time shown, so after a DST change
//! older log lines and "since" times read one hour off (audit A-M9): the log file
//! itself keeps UTC, which is exact.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::cmd;

/// Seconds since the epoch for a time (0 before the epoch).
pub fn epoch(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).ok().and_then(|d| i64::try_from(d.as_secs()).ok()).unwrap_or(0)
}

/// `YYYY-MM-DDTHH:MM:SSZ` for a time in epoch seconds.
pub fn utc_iso(t: i64) -> String {
    let (y, m, d, hh, mm, ss) = parts(t);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// Reads `YYYY-MM-DDTHH:MM:SSZ` (the collector's and the log's form).
pub fn parse_utc_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'Z'
    {
        return None;
    }
    let num =
        |r: std::ops::Range<usize>| s.get(r).filter(|x| x.bytes().all(|c| c.is_ascii_digit()))?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    Some(days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// The machine's offset from UTC in seconds, from `date +%z` (0 if it can't be read).
pub fn local_offset() -> i64 {
    cmd::capture("date", &["+%z"], None, cmd::SHORT).ok().and_then(|r| parse_offset(r.stdout.trim())).unwrap_or(0)
}

/// `+0200` / `-0530` to seconds.
fn parse_offset(s: &str) -> Option<i64> {
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => return None,
    };
    if rest.len() != 4 || !rest.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let h: i64 = rest[..2].parse().ok()?;
    let m: i64 = rest[2..].parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Local time, given the UTC offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local {
    pub offset: i64,
}

impl Local {
    /// `YYYY-MM-DD HH:MM`, for files and command output.
    pub fn date_time(self, t: i64) -> String {
        let (y, m, d, hh, mm, _) = parts(t + self.offset);
        format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}")
    }

    /// `HH:MM`.
    pub fn time(self, t: i64) -> String {
        let (.., hh, mm, _) = parts(t + self.offset);
        format!("{hh:02}:{mm:02}")
    }

    /// `7 Dec`, for the screens.
    pub fn day_month(self, t: i64) -> String {
        let (_, m, d, ..) = parts(t + self.offset);
        let month = usize::try_from(m).ok().and_then(|m| MONTHS.get(m.checked_sub(1)?)).unwrap_or(&"?");
        format!("{d} {month}")
    }

    /// `7 Dec 2026`, for the screens.
    pub fn day(self, t: i64) -> String {
        format!("{} {}", self.day_month(t), parts(t + self.offset).0)
    }

    /// `7 Dec 2026 17:22`, for the screens.
    pub fn day_time(self, t: i64) -> String {
        format!("{} {}", self.day(t), self.time(t))
    }
}

/// A duration in seconds as `45s`, `12m`, `3h 5m` or `2d 4h`.
pub fn ago(secs: i64) -> String {
    let s = secs.max(0);
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86_399 => format!("{}h {}m", s / 3600, s % 3600 / 60),
        _ => format!("{}d {}h", s / 86_400, s % 86_400 / 3600),
    }
}

fn parts(t: i64) -> (i64, u32, u32, i64, i64, i64) {
    let days = t.div_euclid(86_400);
    let rem = t.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    (y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Days since 1970-01-01 to (year, month, day); Howard Hinnant's algorithm.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, u32::try_from(m).unwrap_or(1), u32::try_from(d).unwrap_or(1))
}

/// (year, month, day) to days since 1970-01-01; the inverse of [`civil_from_days`].
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_round_trip() {
        for s in ["1970-01-01T00:00:00Z", "2000-02-29T23:59:59Z", "2026-12-17T14:22:00Z", "2100-03-01T00:00:00Z"] {
            let t = parse_utc_iso(s).unwrap();
            let back = utc_iso(t);
            assert_eq!(back, s);
        }
        for bad in ["", "2026-12-17 14:22:00Z", "2026-13-01T00:00:00Z", "2026-12-17T14:22:00", "abcd-12-17T14:22:00Z"] {
            assert_eq!(parse_utc_iso(bad), None, "{bad}");
        }
    }

    #[test]
    fn local_forms() {
        let l = Local { offset: 7200 };
        let t = parse_utc_iso("2026-12-17T22:30:00Z").unwrap();
        assert_eq!(l.date_time(t), "2026-12-18 00:30");
        assert_eq!(l.day(t), "18 Dec 2026");
        assert_eq!(l.day_time(t), "18 Dec 2026 00:30");
        assert_eq!(l.time(t), "00:30");
        assert_eq!(l.day_month(t), "18 Dec");
        let first = |iso: &str| l.day(parse_utc_iso(iso).unwrap());
        assert_eq!([first("2026-01-01T00:00:00Z"), first("2024-02-29T00:00:00Z")], ["1 Jan 2026", "29 Feb 2024"]);
        assert_eq!(parse_offset("+0200"), Some(7200));
        assert_eq!(parse_offset("-0530"), Some(-19_800));
        assert_eq!(parse_offset("0200"), None);
    }

    #[test]
    fn ago_forms() {
        assert_eq!(ago(-5), "0s");
        assert_eq!(ago(59), "59s");
        assert_eq!(ago(120), "2m");
        assert_eq!(ago(3 * 3600 + 5 * 60), "3h 5m");
        assert_eq!(ago(2 * 86_400 + 4 * 3600), "2d 4h");
    }
}
