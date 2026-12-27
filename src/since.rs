//! Since when a problem has been there (docs/PLAN.md, "How problems combine").
//!
//! A server's file holds its last samples, so a client that was away can tell that a disk has
//! been full for an hour, and doesn't have to say "since I looked". The rules themselves are in
//! `status.rs`; here they are only asked again for each sample.

use std::collections::BTreeMap;
use std::fmt;

use crate::clock;
use crate::problemlog::Key;
use crate::status::{self, Problem};
use crate::vitals::{key, Vitals};

/// In front of a time in the log: then, or at some time before it.
const OR_EARLIER: &str = "<=";
/// The longest time between two samples that still counts as unbroken.
const MAX_GAP: i64 = status::FRESH_UNDER.as_secs().cast_signed();

/// When something happened, as far as stix knows (UTC epoch seconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Since {
    pub at: i64,
    /// It was so at `at` already: that was the oldest sample.
    pub or_earlier: bool,
}

/// When problems began, by identity.
pub type Starts = BTreeMap<Key, Since>;

impl Since {
    pub fn exactly(at: i64) -> Self {
        Self { at, or_earlier: false }
    }

    /// Reads what [`Display`](fmt::Display) writes, the first field of a log line.
    pub fn parse(s: &str) -> Option<Self> {
        let time = s.strip_prefix(OR_EARLIER);
        Some(Self { at: clock::parse_utc_iso(time.unwrap_or(s))?, or_earlier: time.is_some() })
    }

    /// "since `time`", this time as the screen writes it, or "since before `time`".
    pub fn words(self, time: &str) -> String {
        format!("since {}{time}", if self.or_earlier { "before " } else { "" })
    }

    /// This start for a check at `now`, of a problem that was last resolved at `resolved`: it
    /// began again after that, and not after the check that found it.
    pub fn between(self, resolved: Option<i64>, now: i64) -> Self {
        let at = self.at.min(now);
        match resolved {
            Some(end) if at <= end => Self::exactly(end.min(now)),
            _ => Self { at, ..self },
        }
    }
}

impl fmt::Display for Since {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", if self.or_earlier { OR_EARLIER } else { "" }, clock::utc_iso(self.at))
    }
}

/// When `p` began, from the samples in its server's file: the earliest of the unbroken run of
/// samples, ending now, that show it. A sample without the value, or more than [`MAX_GAP`]
/// between two, ends the run. `None` for a kind that the samples say nothing about.
pub fn start(p: &Problem, v: &Vitals) -> Option<Since> {
    let mut first: Option<i64> = None;
    for n in 0..=v.history_count() {
        let taken = v.sample(n, key::TIMESTAMP).and_then(clock::parse_utc_iso);
        let unbroken = |t: &i64| first.is_none_or(|next| (0..=MAX_GAP).contains(&(next - t)));
        match taken.filter(unbroken) {
            Some(t) if status::shows(v, n, p.kind, &p.subject) => first = Some(t),
            _ => return first.map(Since::exactly),
        }
    }
    first.map(|at| Since { at, or_earlier: true })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::status::{content_problems, ProblemKind};

    pub(crate) const NOW: i64 = 1_798_000_000;

    /// A file whose samples, newest first, are so many minutes old and hold these values of `k`.
    pub(crate) fn file(k: &str, samples: &[(i64, &str)], more: &[(&str, &str)]) -> Vitals {
        let base = include_str!("../tests/fixtures/first-run.vitals");
        let count = (samples.len() - 1).to_string();
        let mut lines: BTreeMap<String, String> = BTreeMap::new();
        let own = [(key::HISTORY_COUNT, count.as_str())];
        for (key, value) in base.lines().filter_map(|l| l.split_once('=')).chain(own).chain(more.iter().copied()) {
            lines.insert(key.into(), value.into());
        }
        for (n, (minutes, value)) in samples.iter().enumerate() {
            let sample = if n == 0 { String::new() } else { format!("history_{n}_") };
            lines.insert(format!("{sample}{}", key::TIMESTAMP), clock::utc_iso(NOW - minutes * 60));
            lines.insert(format!("{sample}{k}"), (*value).into());
        }
        lines.remove(key::SCHEMA);
        lines.remove(key::END);
        let body: String = lines.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        Vitals::parse(&format!("schema=1\n{body}end=1\n")).unwrap()
    }

    /// Minutes ago, and whether or earlier.
    type Ago = Option<(i64, bool)>;

    /// The start of each problem the file raises.
    fn starts(v: &Vitals) -> Vec<(ProblemKind, String, Ago)> {
        let ago = |s: Since| ((NOW - s.at) / 60, s.or_earlier);
        content_problems("a", v).into_iter().map(|p| (p.kind, p.subject.clone(), start(&p, v).map(ago))).collect()
    }

    fn only(v: &Vitals) -> Ago {
        let all = starts(v);
        assert_eq!(all.len(), 1, "{all:?}");
        all[0].2
    }

    #[test]
    fn a_time_reads_back_as_written() {
        for (text, or_earlier) in [("2026-12-19T13:46:00Z", false), ("<=2026-12-19T13:46:00Z", true)] {
            let s = Since::parse(text).unwrap();
            assert_eq!((s.or_earlier, s.to_string().as_str()), (or_earlier, text));
        }
        for bad in ["", "<=", "<= 2026-12-19T13:46:00Z", "<=<=2026-12-19T13:46:00Z", "<2026-12-19T13:46:00Z", "t"] {
            assert_eq!(Since::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_problem_begins_with_its_first_sample() {
        let zfs = |samples: &[(i64, &str)]| only(&file(key::ZFS, samples, &[]));
        let bad = "not_healthy";
        assert_eq!(zfs(&[(0, bad)]), Some((0, true)), "no history");
        assert_eq!(zfs(&[(0, bad), (10, "healthy")]), Some((0, false)));
        assert_eq!(zfs(&[(0, bad), (10, bad), (20, bad)]), Some((20, true)), "all of it");
        assert_eq!(zfs(&[(0, bad), (10, bad), (20, "healthy"), (30, bad)]), Some((10, false)));
        assert_eq!(zfs(&[(0, bad), (10, bad), (20, "unknown"), (30, bad)]), Some((10, false)), "unknown ends it");
        assert_eq!(zfs(&[(0, bad), (15, bad), (30, bad)]), Some((30, true)), "15 minutes is no gap");
        assert_eq!(zfs(&[(0, bad), (10, bad), (26, bad), (36, bad)]), Some((10, false)), "16 minutes is");
        assert_eq!(zfs(&[(0, bad), (10, bad), (5, bad)]), Some((10, false)), "times that go forward");
    }

    #[test]
    fn a_missing_or_damaged_sample_ends_the_run() {
        let bad = "not_healthy";
        let samples = [(0, bad), (10, bad)];
        let time = clock::utc_iso(NOW - 20 * 60);
        for (third, says) in [
            (&[("history_2_zfs", bad), ("history_2_timestamp", time.as_str())][..], Some((20, true))),
            (&[("history_2_zfs", bad), ("history_2_timestamp", "yesterday")], Some((10, false))),
            (&[("history_2_zfs", bad)], Some((10, false))),
            (&[("history_2_timestamp", &time)], Some((10, false))),
            (&[], Some((10, false))),
        ] {
            assert_eq!(
                only(&file(key::ZFS, &samples, &[third, &[(key::HISTORY_COUNT, "2")]].concat())),
                says,
                "{third:?}"
            );
        }
    }

    #[test]
    fn each_rule_is_asked_of_the_samples() {
        for (kind, subject, k, good, bad, more) in [
            (ProblemKind::Smart, "", key::SMART, "healthy", "warning", &[][..]),
            (ProblemKind::Disk, "", key::ROOT_PCT, "89", "90", &[]),
            (ProblemKind::Disk, "home", key::HOME_PCT, "89", "90", &[]),
            (ProblemKind::Logins, "", key::FAILED_LOGINS, "4", "5", &[]),
            (ProblemKind::Cpu, "", key::LOAD, "8.0", "8.1", &[(key::NPROC, "4")]),
            (ProblemKind::Mem, "", key::MEM_USED_PCT, "90", "91", &[]),
            (ProblemKind::Gpu, "", key::GPU_UTIL, "80", "81", &[]),
        ] {
            let v = file(k, &[(0, bad), (10, bad), (20, bad), (30, bad), (40, good), (50, bad)], more);
            assert_eq!(starts(&v), [(kind, subject.to_string(), Some((30, false)))]);
        }
    }

    #[test]
    fn each_unit_has_its_own_start() {
        let v = file(
            key::FAILED_UNITS,
            &[(0, "a.service b.service"), (10, "b.service a.service"), (20, "b.service"), (30, "ab.service")],
            &[],
        );
        let unit = |name: &str, at| (ProblemKind::Unit, name.to_string(), Some((at, false)));
        assert_eq!(starts(&v), [unit("a.service", 10), unit("b.service", 20)]);
        // The line for those past the limit is there from the first sample with too many.
        let many: Vec<String> = (0..=status::MAX_UNITS).map(|i| format!("u{i}.service")).collect();
        let v =
            file(key::FAILED_UNITS, &[(0, &many.join(" ")), (10, &many.join(" ")), (20, &many[1..].join(" "))], &[]);
        assert_eq!(starts(&v).last(), Some(&unit("+more", 10)));
    }

    #[test]
    fn other_kinds_have_no_start() {
        let v = file(key::PROBES_HUNG, &[(0, "zpool"), (10, "zpool")], &[(key::APPS_DIR, "unsafe")]);
        assert_eq!(starts(&v).iter().map(|s| s.2).collect::<Vec<_>>(), [None, None]);
        let stale = Problem::new(ProblemKind::Stale, "a", "", "no vitals for 20 min");
        assert_eq!(start(&stale, &v), None);
    }

    #[test]
    fn a_start_lies_between_the_last_end_and_the_check() {
        let since = |at, or_earlier| Since { at, or_earlier };
        for or_earlier in [false, true] {
            let s = since(100, or_earlier);
            assert_eq!(s.between(None, 200), s);
            assert_eq!(s.between(Some(99), 200), s);
            assert_eq!(s.between(Some(100), 200), since(100, false));
            assert_eq!(s.between(Some(150), 200), since(150, false), "not before it was resolved");
            assert_eq!(s.between(None, 90), since(90, or_earlier), "not after the check");
            assert_eq!(s.between(Some(150), 90), since(90, false), "a clock set back");
        }
    }
}
