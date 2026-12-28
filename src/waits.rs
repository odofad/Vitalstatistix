//! How long each server has gone without a copy, because the link is too slow to copy every
//! file within one check or the hub has too many. It decides the order of the next check
//! ([`crate::listing::Turn`]) and when an old copy is judged by its age again.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::fetch::{cached_names, copy_blocked, keep_record, read_small, safe_name};
use crate::listing::{Plan, Turn};

/// Servers the last fetch didn't copy, one
/// `<checks> <cut|refused|waiting|over|blocked> <first> <last> <name>` line each: how many checks in a row
/// it wasn't copied, why not, and the times of the first and the latest of those checks.
pub const WAITS: &str = ".waits";
/// The time ran out while it was being copied.
const CUT: &str = "cut";
/// It was not to be copied, or grew past the size limit meanwhile.
const REFUSED: &str = "refused";
/// The time ran out before its turn.
const WAITING: &str = "waiting";
/// It is past the limit of servers per check, or missing from a cut listing.
const OVER: &str = "over";
/// A folder is in the place of its good copy.
const BLOCKED: &str = "blocked";

/// Seconds without a copy after which a server is judged by its copy's age again: a slow link
/// or a hub held up by one key holder must not hide a dead server for ever.
const JUDGED_AFTER: i64 = 30 * 60;
/// Seconds between two checks after which the row starts afresh: nobody was checking, so the
/// copy is old for that reason.
const BREAK_AFTER: i64 = 20 * 60;

/// Notes the servers `plan` didn't copy at `now` (this client's clock, epoch seconds), so the
/// longest waiting is copied first next time. Gives those not copied for [`JUDGED_AFTER`].
/// Only the servers of this fetch are written, so one the hub no longer lists is forgotten.
/// A failure to read or write only starts the order and the times afresh, so it is ignored.
pub fn note(cache: &Path, plan: &Plan, now: i64) -> BTreeSet<String> {
    let old = read(cache);
    let refused = plan.take.iter().filter(|e| e.refused.is_some());
    let refused = refused.map(|e| (&e.name, if e.is_cut_off() { CUT } else { REFUSED }));
    let waiting = plan.not_reached.iter().map(|n| (n, WAITING));
    // Of a server it has nothing of, the client shows nothing that could grow old.
    let cached: BTreeSet<String> = cached_names(cache).unwrap_or_default().into_iter().collect();
    let over = plan.left_out.iter().filter(|n| cached.contains(*n)).map(|n| (n, OVER));
    let mut missed: BTreeMap<&String, &str> = refused.chain(waiting).chain(over).collect();
    let listed = plan.listed();
    for name in listed.iter().filter(|n| copy_blocked(cache, n)) {
        missed.entry(name).or_insert(BLOCKED);
    }
    let (mut text, mut overdue) = (String::new(), BTreeSet::new());
    for (name, how) in missed {
        let before = old.get(name);
        let checks = before.map_or(0, |w| w.checks).saturating_add(1);
        let in_row = |w: &&Wait| 0 <= w.first && w.first <= w.last && w.last <= now && now - w.last <= BREAK_AFTER;
        let first = before.filter(in_row).map_or(now, |w| w.first);
        if now - first >= JUDGED_AFTER {
            overdue.insert(name.clone());
        }
        text += &format!("{checks} {how} {first} {now} {name}\n");
    }
    let _ = keep_record(&cache.join(WAITS), &text);
    overdue
}

/// One line of [`WAITS`].
pub struct Wait {
    /// Checks in a row it wasn't copied.
    pub checks: u32,
    /// When to copy it next, if the time ran out for it.
    pub turn: Option<Turn>,
    /// When the first check of the row was, in epoch seconds.
    first: i64,
    /// When the latest one was.
    last: i64,
}

/// Every server the last fetch didn't copy. A file that is missing, unreadable or damaged
/// gives none, or the lines that make sense: their order and times start afresh.
pub fn read(cache: &Path) -> BTreeMap<String, Wait> {
    let line = |l: &str| {
        let f: Vec<&str> = l.split(' ').collect();
        let &[checks, how, first, last, name] = f.as_slice() else { return None };
        safe_name(name).then_some(())?;
        let (first, last) = (first.parse().ok()?, last.parse().ok()?);
        let checks = checks.parse().ok()?;
        let turn = match how {
            WAITING => Some(Turn::NotReached(Reverse(checks))),
            CUT => Some(Turn::CutOff),
            _ => None,
        };
        Some((name.to_string(), Wait { checks, turn, first, last }))
    };
    read_small(&cache.join(WAITS)).unwrap_or_default().lines().filter_map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::HubTime;
    use crate::fetch::{take_in, Paths, Warning};
    use crate::listing::{Entry, CUT_OFF};
    use crate::pull::Pulled;
    use crate::status::{self, State};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("stix-waits-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn not_reached(names: &[&str]) -> Plan {
        Plan { not_reached: names.iter().map(ToString::to_string).collect(), ..Plan::default() }
    }

    fn checks(d: &Path) -> Vec<(String, u32)> {
        read(d).into_iter().map(|(n, w)| (n, w.checks)).collect()
    }

    #[test]
    fn a_missing_or_damaged_file_only_resets_the_order() {
        let d = folder("damaged");
        assert!(read(&d).is_empty(), "no file");
        fs::write(
            d.join(WAITS),
            b"\xff\xfe\n3 waiting\nx waiting 0 0 a\n2 waiting 0 0 ../a\n-1 waiting 0 0 b\n4 waiting 0 0 c\n",
        )
        .unwrap();
        assert_eq!(checks(&d), [("c".to_string(), 4)]);
        fs::remove_dir_all(&d).unwrap();
    }

    /// A folder in its place can be neither read nor replaced.
    #[test]
    fn a_file_that_cant_be_read_or_written_is_no_error() {
        let d = folder("blocked");
        fs::create_dir_all(d.join(WAITS).join("x")).unwrap();
        note(&d, &not_reached(&["a"]), 0);
        note(&d, &Plan::default(), 0);
        assert!(read(&d).is_empty());
        assert!(crate::fetch::known_servers(&d).unwrap().is_empty(), "the check goes on");
        // But not in silence: without the times, nothing is judged by them.
        let warnings = |plan: Plan| {
            let pulled = Pulled::Listed { plan, hub_now: Some(HubTime(at(0))), unfinished: false };
            let paths = Paths { cache: d.clone(), ..Paths::under(&d, None, None) };
            fs::create_dir_all(d.join("in")).unwrap();
            take_in(pulled, &paths, &d.join("in"), at(0)).unwrap().warnings
        };
        assert_eq!(warnings(Plan::default()), [Warning::NoTimes(WAITS)]);
        assert!(Warning::NoTimes(WAITS).detail(crate::side::Side::Servers).contains(".waits"));
        fs::remove_dir(d.join(WAITS).join("x")).unwrap();
        assert_eq!(warnings(Plan::default()), [], "an empty folder is in nobody's way");
        fs::create_dir_all(d.join(crate::future::FUTURE).join("x")).unwrap();
        assert_eq!(warnings(Plan::default()), [Warning::NoTimes(crate::future::FUTURE)]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn servers_gone_from_the_hub_are_forgotten() {
        let d = folder("gone");
        note(&d, &not_reached(&["a", "b"]), 0);
        note(&d, &not_reached(&["b", "c"]), 0);
        assert_eq!(checks(&d), [("b".to_string(), 2), ("c".to_string(), 1)]);
        note(&d, &Plan::default(), 0);
        assert!(!d.join(WAITS).exists());
        fs::remove_dir_all(&d).unwrap();
    }

    const START: i64 = 1_797_000_000;

    fn at(minute: i64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(START + minute * 60).unwrap())
    }

    /// How a check passes over the server `late`.
    fn missed(how: &str) -> Plan {
        let late = vec!["late".to_string()];
        match how {
            "waiting" => Plan { not_reached: late, ..Plan::default() },
            "over" => Plan { left_out: late, ..Plan::default() },
            _ => {
                let refused = Some(CUT_OFF.to_string());
                Plan { take: vec![Entry { name: late[0].clone(), refused, turn: Turn::Usual }], ..Plan::default() }
            }
        }
    }

    /// One check at `minute`: the state `late` is judged to have, `None` when it isn't judged.
    fn check(d: &Path, minute: i64, plan: Plan) -> Option<State> {
        let paths = Paths { cache: d.to_path_buf(), ..Paths::under(d, None, None) };
        let inc = d.join("in");
        fs::create_dir_all(&inc).unwrap();
        let pulled = Pulled::Listed { plan, hub_now: Some(HubTime(at(minute))), unfinished: true };
        let f = take_in(pulled, &paths, &inc, at(minute)).unwrap();
        assert!(f.warnings.iter().any(|w| matches!(w, Warning::Unfinished { .. })), "the HUB line shows either way");
        assert_eq!(f.servers[0].unreadable, None, "the link's fault is no bad fetch");
        (!f.servers[0].left_out).then(|| status::state(f.servers[0].age, f.servers[0].future))
    }

    /// A cache with a good copy of `late`, 10 minutes old at minute 0.
    fn with_copy(tag: &str) -> PathBuf {
        let d = folder(tag);
        let file = d.join("late.vitals");
        fs::copy("tests/fixtures/healthy-resolute.vitals", &file).unwrap();
        fs::File::options().write(true).open(&file).unwrap().set_modified(at(-10)).unwrap();
        d
    }

    /// The outcome of the last of checks at `minutes` that all miss `late`.
    fn after(how: &str, minutes: &[i64]) -> Option<State> {
        let d = with_copy(&format!("{how}{minutes:?}").replace([' ', ',', '[', ']'], "_"));
        let mut last = None;
        for m in minutes {
            last = check(&d, *m, missed(how));
        }
        fs::remove_dir_all(&d).unwrap();
        last
    }

    #[test]
    fn a_server_missed_for_30_minutes_is_judged_by_age_again() {
        for how in ["waiting", "over", "cut"] {
            assert_eq!(after(how, &[0, 10, 20, 29]), None, "{how}");
            assert_eq!(after(how, &[0, 10, 20, 30]), Some(State::Offline), "{how}");
            assert_eq!(after(how, &[0, 10, 20, 30, 40]), Some(State::Offline), "{how}: and stays so");
        }
    }

    /// Time in which nobody checked is not time the server was missed.
    #[test]
    fn a_break_between_checks_starts_the_30_minutes_afresh() {
        for how in ["waiting", "over", "cut"] {
            assert_eq!(after(how, &[0, 720]), None, "{how}: evening, then the first check of the morning");
            assert_eq!(after(how, &[0, 10, 720, 721, 722]), None, "{how}: three quick checks after a night off");
            assert_eq!(after(how, &[0, 10, 720, 730, 740, 750]), Some(State::Offline), "{how}");
            assert_eq!(after(how, &[0, 20, 40]), Some(State::Offline), "{how}: 20 minutes is no break");
            assert_eq!(after(how, &[0, 21, 42, 63]), None, "{how}: 21 is one");
        }
    }

    #[test]
    fn only_a_whole_copy_ends_the_row() {
        let d = with_copy("row");
        for (minute, how) in [(0, "waiting"), (10, "cut"), (20, "over")] {
            check(&d, minute, missed(how));
        }
        assert_eq!(check(&d, 30, missed("waiting")), Some(State::Offline), "being cut off is a miss too");
        let whole = Entry { name: "late".into(), refused: None, turn: Turn::Usual };
        fs::create_dir_all(d.join("in")).unwrap();
        fs::copy("tests/fixtures/healthy-resolute.vitals", d.join("in/late.vitals")).unwrap();
        check(&d, 40, Plan { take: vec![whole], ..Plan::default() });
        assert_eq!(check(&d, 50, missed("waiting")), None);
        fs::remove_dir_all(&d).unwrap();
    }

    /// No time, one that makes no sense or one in the future: this is the first miss.
    #[test]
    fn a_damaged_time_counts_from_now() {
        let (now, soon) = (START + 20 * 60, START + 99 * 60);
        for line in [
            String::new(),
            "3 waiting late\n".into(),
            format!("3 waiting x {now} late\n"),
            format!("3 waiting {START} {soon} late\n"),
            format!("3 waiting {soon} {now} late\n"),
            format!("3 waiting {now} {START} late\n"),
            format!("3 waiting {} {now} late\n", i64::MIN),
        ] {
            let d = with_copy("time");
            fs::write(d.join(WAITS), &line).unwrap();
            assert_eq!(check(&d, 30, missed("waiting")), None, "{line}");
            assert_eq!(check(&d, 45, missed("waiting")), None, "{line}");
            assert_eq!(check(&d, 60, missed("waiting")), Some(State::Offline), "{line}");
            fs::remove_dir_all(&d).unwrap();
        }
    }

    /// A name that only this file remembers may be long gone: a cut listing doesn't count it.
    #[test]
    fn a_stale_name_is_not_counted_as_not_copied() {
        let d = with_copy("stale");
        note(&d, &not_reached(&["late", "stale"]), START);
        let p = Plan::new("", "/files", true, &crate::fetch::known_servers(&d).unwrap());
        assert_eq!(p.left_out, ["late"]);
        fs::remove_dir_all(&d).unwrap();
    }
}
