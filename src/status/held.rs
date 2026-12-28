//! Problems that stay open because nothing newer is known (docs/PLAN.md, "When a reading is unknown").
//!
//! Only a reading that is known, and good, ends a problem, or one that isn't there any more. What was
//! wrong before comes from the samples in the server's own file, which every client reads alike; where
//! they don't reach back that far, from this client's log.

use super::problem::{Problem, ProblemKind, APP_SUBJECT_SEP};
use super::rules::{self, MAX_UNITS};
use crate::clock;
use crate::since::{Since, SAMPLES};
use crate::vitals::{key, value, AppState, Vitals};

/// The tools that CHECK can name, with the readings that they give.
const TOOLS: [(&str, &[&str]); 13] = [
    ("zpool", &[key::ZFS]),
    ("systemctl", &[key::FAILED_UNITS]),
    ("journalctl", &[key::FAILED_LOGINS, key::SUDO_RECENT]),
    ("df", &[key::ROOT_PCT, key::HOME_PCT]),
    ("smartctl", &[key::SMART]),
    ("fail2ban-client", &[key::FAIL2BAN]),
    ("nvidia-smi", &[key::GPU_UTIL]),
    ("rocm-smi", &[key::GPU_UTIL]),
    ("ip", &[key::IPS]),
    ("last", &[key::LAST_LOGIN]),
    ("zcat", &[key::LAST_UPGRADE]),
    ("apt-check", &[key::UPDATES_AVAILABLE]),
    ("apt-get", &[key::UPDATES_AVAILABLE]),
];

/// The problems of `server` that its file doesn't raise, and that are open all the same. `open` are those
/// that the log has.
pub fn held(server: &str, v: &Vitals, open: &[Problem]) -> Vec<Problem> {
    let mine: Vec<&Problem> = open.iter().filter(|p| p.server == server).collect();
    let mut out = Vec::new();
    for (kind, subject, reading) in rules::WATCHED {
        out.extend(of_reading(server, v, &mine, kind, subject, reading));
    }
    out.extend(mine.iter().filter(|p| p.kind == ProblemKind::Check && still_silent(v, &p.subject)).copied().cloned());
    out.extend(of_apps(v, &mine));
    out
}

fn of_reading(
    server: &str,
    v: &Vitals,
    open: &[&Problem],
    kind: ProblemKind,
    subject: &str,
    reading: &str,
) -> Vec<Problem> {
    let about = |p: &Problem| p.kind == kind && (kind == ProblemKind::Unit || p.subject == subject);
    let now = rules::shows(v, 0, kind, subject);
    let unknown = now.is_none() && unanswered(v, reading);
    // Of those that have to last, one can be over its limit now without being raised.
    let over = now == Some(true) && rules::has_to_last(kind);
    if !unknown && !over {
        return Vec::new();
    }
    let mut found: Vec<Problem> = match newest(v, kind, subject, reading) {
        Newest::Sample(n) => rules::of_sample(server, v, n).into_iter().filter(about).collect(),
        Newest::Good => Vec::new(),
        Newest::Untold => open.iter().copied().filter(|p| about(p)).take(MAX_UNITS + 1).cloned().collect(),
    };
    for p in &mut found {
        p.unknown = if unknown { since(v, |n| Some(rules::shows(v, n, kind, subject).is_none())) } else { None };
        if let Some(detail) = rules::busy(v, 0, kind).filter(|_| over) {
            p.detail = detail;
        }
    }
    found
}

/// What the samples say of a problem that the newest report can't tell about.
enum Newest {
    /// The one that has the newest word on it.
    Sample(u32),
    /// It was solved, or there was nothing to check any more.
    Good,
    /// Nothing: that is left to the log.
    Untold,
}

fn newest(v: &Vitals, kind: ProblemKind, subject: &str, reading: &str) -> Newest {
    let last = v.history_count().min(SAMPLES);
    let mut n = 0;
    while n <= last {
        match rules::shows(v, n, kind, subject) {
            None if n > 0 && not_there(v, n, reading) => return Newest::Good,
            None => n += 1,
            Some(_) if !rules::has_to_last(kind) => return Newest::Sample(n),
            Some(false) => return Newest::Good,
            Some(true) if rules::over_for_long(v, n, kind) => return Newest::Sample(n),
            // Not for long enough by itself. What was before the next unknown one counts too.
            Some(true) => n += 1,
        }
    }
    Newest::Untold
}

/// Whether this reading was asked for now, and got no answer. A collector from before `probes_failed`
/// can't tell that from one that isn't there, so there it counts as such.
fn unanswered(v: &Vitals, reading: &str) -> bool {
    matches!(v.get(reading), Some("" | value::UNKNOWN))
        && (v.get(key::PROBES_FAILED).is_none() || v.no_answers(0).any(|a| a.reading == reading))
}

/// Whether sample `n` tells that there was nothing to ask for this reading. Only of those that a tool gives:
/// the others are always there.
fn not_there(v: &Vitals, n: u32, reading: &str) -> bool {
    TOOLS.iter().any(|(_, readings)| readings.contains(&reading))
        && matches!(v.sample(n, reading), None | Some("" | value::UNKNOWN))
        && v.sample(n, key::PROBES_FAILED).is_some()
        && !v.no_answers(n).any(|a| a.reading == reading)
}

/// Whether the tool, or the app, of a CHECK still gives no answer: none of its readings is known.
fn still_silent(v: &Vitals, subject: &str) -> bool {
    let one = [subject];
    let readings: &[&str] = match TOOLS.iter().find(|(tool, _)| *tool == subject) {
        Some((_, readings)) => readings,
        None if subject.starts_with(key::APP_PREFIX) => &one,
        None => return false,
    };
    let known = |r: &&str| v.get(r).is_some_and(|x| !matches!(x, "" | value::UNKNOWN));
    !readings.iter().any(known) && readings.iter().any(|r| unanswered(v, r))
}

/// The open problems of the apps whose health can't be read now. The samples don't have the apps' records.
fn of_apps(v: &Vitals, open: &[&Problem]) -> Vec<Problem> {
    let apps = v.apps();
    let no_folder = v.get(key::APPS_DIR) == Some(value::UNSAFE);
    let mut out = Vec::new();
    for p in open.iter().filter(|p| p.kind == ProblemKind::App) {
        let name = p.subject.split(APP_SUBJECT_SEP).next().unwrap_or_default();
        let reading = if no_folder {
            key::APPS_DIR.to_string()
        } else if apps.iter().any(|a| a.name == name && a.state == AppState::Unknown) {
            format!("{}{}", key::APP_PREFIX, name.replace('-', "_"))
        } else {
            continue;
        };
        let unknown = |n: u32| match v.no_answers(n).any(|a| a.reading == reading) {
            true => Some(true),
            // Only a collector that tells has the key.
            false => v.sample(n, key::PROBES_FAILED).map(|_| false),
        };
        out.push(Problem { unknown: since(v, unknown), ..(*p).clone() });
    }
    out
}

/// Since when a reading is unknown: the first of the samples in a row, up to now, that `unknown` says so
/// of. Where it can't tell, or there are no more, perhaps from before.
fn since(v: &Vitals, unknown: impl Fn(u32) -> Option<bool>) -> Option<Since> {
    let taken = |n: u32| v.sample(n, key::TIMESTAMP).and_then(clock::parse_utc_iso);
    let mut at = taken(0)?;
    for n in 1..=v.history_count().min(SAMPLES) {
        match unknown(n) {
            Some(false) => return Some(Since::exactly(at)),
            Some(true) => match taken(n).filter(|t| *t <= at) {
                Some(earlier) => at = earlier,
                None => break,
            },
            None => break,
        }
    }
    Some(Since { at, or_earlier: true })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::since::tests::{file, NOW};
    use crate::status::content_problems;

    fn open(kind: ProblemKind, subject: &str, detail: &str) -> Problem {
        Problem::new(kind, "a", subject, detail)
    }

    /// What is held: the text, and since how many minutes its reading is unknown.
    fn says(v: &Vitals, log: &[Problem]) -> Vec<(String, Option<(i64, bool)>)> {
        let ago = |s: Since| ((NOW - s.at) / 60, s.or_earlier);
        held("a", v, log).into_iter().map(|p| (p.detail, p.unknown.map(ago))).collect()
    }

    fn one(detail: &str, minutes: i64, or_earlier: bool) -> Vec<(String, Option<(i64, bool)>)> {
        vec![(detail.to_string(), Some((minutes, or_earlier)))]
    }

    #[test]
    fn the_newest_known_sample_decides() {
        let bad = "a ZFS pool is not healthy";
        let log = [open(ProblemKind::Zfs, "", bad)];
        for told in [&[][..], &[(key::PROBES_FAILED, "zfs:zpool")]] {
            let zfs = |samples: &[(i64, &str)], log: &[Problem]| says(&file(key::ZFS, samples, told), log);
            let unknown = zfs(&[(0, "unknown"), (10, "unknown"), (20, "not_healthy"), (30, "healthy")], &[]);
            assert_eq!(unknown, one(bad, 10, false), "each client sees it, also a new one");
            assert_eq!(zfs(&[(0, "unknown"), (10, "healthy"), (20, "not_healthy")], &log), [], "it was solved");
            assert_eq!(zfs(&[(0, "unknown"), (10, "not_present")], &log), [], "no pool any more");
            assert_eq!(zfs(&[(0, "unknown"), (10, "unknown")], &[]), [], "nobody knows of one");
            assert_eq!(zfs(&[(0, "unknown"), (10, "unknown")], &log), one(bad, 10, true), "the log does");
            assert_eq!(zfs(&[(0, "")], &log), one(bad, 0, true));
            for known in ["healthy", "not_healthy", "not_present"] {
                assert_eq!(zfs(&[(0, known), (10, "not_healthy")], &log), [], "{known}: nothing to hold");
            }
        }
    }

    /// What a drive said last stays, a warning or a failure, with the start of the problem.
    #[test]
    fn a_drive_keeps_the_level_it_had() {
        let smart = |samples: &[(i64, &str)], words: &[(&str, &str)], log: &[Problem]| {
            says(&file(key::SMART, samples, &[&[(key::PROBES_FAILED, "smart:smartctl")], words].concat()), log)
        };
        let (warns, fails) = ("a drive reports a warning: too hot", "a drive reports a SMART failure");
        let was = [(0, "unknown"), (10, "warning"), (20, "warning"), (30, "healthy")];
        assert_eq!(smart(&was, &[("history_1_smart_warning", "too hot")], &[]), one(warns, 0, false));
        assert_eq!(smart(&was, &[("history_2_smart_warning", "too hot")], &[]), one(fails, 0, false));
        let log = [open(ProblemKind::Smart, "", warns)];
        assert_eq!(smart(&[(0, "unknown"), (10, "unknown")], &[], &log), one(warns, 10, true), "the log's");
        // The words count only beside the value that they are about.
        assert_eq!(smart(&[(0, "unknown"), (10, "healthy")], &[("history_1_smart_warning", "too hot")], &log), []);
    }

    /// A reading that was never asked for holds nothing: its tool or its disk is gone.
    #[test]
    fn what_was_not_asked_for_holds_nothing() {
        let log = [open(ProblemKind::Unit, "x.service", "x.service failed")];
        let units = |told: &str| {
            says(&file(key::FAILED_UNITS, &[(0, "unknown"), (10, "x.service")], &[(key::PROBES_FAILED, told)]), &log)
        };
        assert_eq!(units("none"), []);
        assert_eq!(units("zfs:zpool"), []);
        assert_eq!(units("zfs:zpool failed_units:systemctl"), one("x.service failed", 0, false));
        // Its key isn't there: `/home` is no disk of its own now.
        let home = [open(ProblemKind::Disk, "home", "home disk 95% full")];
        assert_eq!(says(&file(key::ROOT_PCT, &[(0, "5")], &[]), &home), []);
        assert_eq!(says(&file(key::HOME_PCT, &[(0, "unknown"), (10, "95")], &[]), &home).len(), 1);
    }

    /// It ended when there was nothing to check, and a failure after that doesn't bring it back.
    #[test]
    fn what_was_not_there_ends_the_search() {
        let zfs = |then: &[(&str, &str)]| {
            let more = [&[(key::PROBES_FAILED, "zfs:zpool")], then].concat();
            says(&file(key::ZFS, &[(0, "unknown"), (10, "unknown"), (20, "not_healthy")], &more), &[])
        };
        let bad = "a ZFS pool is not healthy";
        assert_eq!(zfs(&[("history_1_probes_failed", "none")]), []);
        assert_eq!(zfs(&[("history_1_probes_failed", "smart:smartctl")]), []);
        assert_eq!(zfs(&[("history_1_probes_failed", "zfs:zpool")]), one(bad, 10, false));
        assert_eq!(zfs(&[]), one(bad, 10, false), "a sample of an older collector can't tell");
        // `/home` was no disk of its own then, and a card had no driver.
        let told = [(key::PROBES_FAILED, "home_pct:df gpu_util:nvidia-smi"), ("history_1_probes_failed", "none")];
        let more = [&told[..], &[(key::HOME_PCT, "unknown"), ("history_2_home_pct", "95")]].concat();
        let home = file(key::ROOT_PCT, &[(0, "5"), (10, "5"), (20, "5")], &more);
        assert_eq!(says(&home, &[]), []);
        let gpu = |last: &str| {
            let samples = [(0, "95"), (10, "unknown"), (20, "91"), (30, "92"), (40, "93")];
            says(
                &file(key::GPU_UTIL, &samples, &[(key::PROBES_FAILED, "none"), ("history_1_probes_failed", last)]),
                &[],
            )
        };
        assert_eq!(gpu("none"), []);
        assert_eq!(gpu("gpu_util:nvidia-smi").len(), 1);
        // Memory is always there: a gap in it is no end.
        let mem = file(
            key::MEM_USED_PCT,
            &[(0, "95"), (10, "unknown"), (20, "95"), (30, "96"), (40, "97")],
            &[(key::PROBES_FAILED, "none"), ("history_1_probes_failed", "none")],
        );
        assert_eq!(says(&mem, &[]).len(), 1);
    }

    #[test]
    fn each_disk_and_every_unit() {
        let v = file(key::ROOT_PCT, &[(0, "unknown"), (10, "96")], &[(key::HOME_PCT, "12")]);
        let log = [open(ProblemKind::Disk, "", "x"), open(ProblemKind::Disk, "home", "home disk 95% full")];
        assert_eq!(says(&v, &log), one("root disk 96% full", 0, false), "home is known, and good");
        let v = file(key::FAILED_UNITS, &[(0, "unknown"), (10, "a.service b.service")], &[]);
        let details: Vec<String> = says(&v, &[]).into_iter().map(|(d, _)| d).collect();
        assert_eq!(details, ["a.service failed", "b.service failed"]);
        let v = file(key::FAIL2BAN, &[(0, "unknown"), (10, "banned 3")], &[]);
        assert_eq!(says(&v, &[]), one("3 addresses banned", 0, false));
        // Another server's problem is none of this one's.
        let other = Problem::new(ProblemKind::Zfs, "b", "", "x");
        assert_eq!(says(&file(key::ZFS, &[(0, "unknown")], &[]), &[other]), []);
    }

    /// GPU, as CPU and MEM, is a problem after 20 minutes. A gap in the readings doesn't end it.
    #[test]
    fn a_busy_card_that_gives_no_answer() {
        let gpu = |samples: &[(i64, &str)], log: &[Problem]| says(&file(key::GPU_UTIL, samples, &[]), log);
        let log = [open(ProblemKind::Gpu, "", "GPU 99% busy")];
        let busy = [(10, "91"), (20, "92"), (30, "93"), (40, "3")];
        assert_eq!(gpu(&[&[(0, "unknown")], &busy[..]].concat(), &[]), one("GPU 91% busy", 0, false));
        assert_eq!(gpu(&[&[(0, "unknown")], &busy[2..]].concat(), &log), [], "not for long enough, and good before");
        // Known again and still over: it goes on, with the reading of now.
        assert_eq!(gpu(&[&[(0, "95"), (5, "unknown")], &busy[..]].concat(), &[]), [("GPU 95% busy".to_string(), None)]);
        assert_eq!(gpu(&[(0, "95"), (10, "unknown")], &log), [("GPU 95% busy".to_string(), None)]);
        assert_eq!(gpu(&[(0, "5"), (10, "unknown"), (20, "91")], &log), []);
        assert_eq!(gpu(&[(0, "not_present"), (10, "91")], &log), []);
    }

    #[test]
    fn a_check_stays_until_the_tool_answers() {
        let hung = |tool: &str| open(ProblemKind::Check, tool, "did not answer in 20 s");
        let zfs = |now: &str, told: &str| {
            says(&file(key::ZFS, &[(0, now)], &[(key::PROBES_FAILED, told)]), &[hung("zpool")]).len()
        };
        assert_eq!(zfs("unknown", "zfs:zpool"), 1);
        assert_eq!(zfs("unknown", "none"), 0, "the tool is gone");
        assert_eq!(zfs("healthy", "none"), 0);
        // journalctl answered about the logins, so it works.
        let v = file(
            key::FAILED_LOGINS,
            &[(0, "0")],
            &[(key::SUDO_RECENT, "unknown"), (key::PROBES_FAILED, "sudo_recent:journalctl")],
        );
        assert_eq!(says(&v, &[hung("journalctl")]), []);
        assert_eq!(says(&v, &[hung("some-tool")]), [], "one that this client doesn't know");
    }

    #[test]
    fn an_app_that_can_not_be_read() {
        let log = [
            open(ProblemKind::App, "my-demo|a drive is failing", "a drive is failing"),
            open(ProblemKind::App, "other|x", "x"),
        ];
        let app = |state: &str, more: &[(&str, &str)]| {
            let more = [&[("app_my_demo", state), ("app_my_demo_problems", "bad registration")], more].concat();
            says(&file(key::ZFS, &[(0, "healthy"), (10, "healthy"), (20, "healthy")], &more), &log)
        };
        let failing = "a drive is failing";
        assert_eq!(app("unknown", &[]), one(failing, 0, true), "other isn't registered any more");
        let told = [(key::PROBES_FAILED, "app_my_demo"), ("history_1_probes_failed", "app_my_demo")];
        assert_eq!(app("unknown", &told), one(failing, 10, true), "a sample of an older collector");
        assert_eq!(
            app("unknown", &[&told[..], &[("history_2_probes_failed", "none")]].concat()),
            one(failing, 10, false)
        );
        assert_eq!(app("ok", &[]), []);
        let no_folder = file(key::ZFS, &[(0, "healthy")], &[(key::APPS_DIR, "unsafe")]);
        assert_eq!(says(&no_folder, &log).len(), 2, "no app is read");
    }

    /// The samples, newest first and 10 minutes apart, with what gave no answer in each.
    fn told(samples: &[&str], more: &[(&str, &str)]) -> Vec<String> {
        let times: Vec<(i64, &str)> = (0..samples.len()).map(|i| (i as i64 * 10, "healthy")).collect();
        let keys: Vec<String> = (0..samples.len())
            .map(|i| if i == 0 { key::PROBES_FAILED.to_string() } else { format!("history_{i}_probes_failed") })
            .collect();
        let lines = keys.iter().map(String::as_str).zip(samples.iter().copied()).filter(|(_, s)| !s.is_empty());
        let lines: Vec<(&str, &str)> = lines.chain(more.iter().copied()).collect();
        content_problems("a", &file(key::ZFS, &times, &lines)).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_tool_without_an_answer_for_20_minutes_is_a_problem() {
        let zfs = "zfs:zpool";
        assert_eq!(told(&[zfs, zfs], &[]), [""; 0], "two can pass");
        assert_eq!(told(&[zfs, zfs, zfs], &[]), ["CHECK  a  zpool gave no answer"]);
        assert_eq!(told(&[zfs, "", zfs, zfs], &[]), [""; 0], "it answered in between");
        assert_eq!(told(&["none", zfs, zfs, zfs], &[]), [""; 0]);
        let hung = told(&[zfs, zfs, zfs], &[(key::PROBES_HUNG, "zpool")]);
        assert_eq!(hung, ["CHECK  a  zpool did not answer in 20 s"], "once");
        // The same tool about two disks is one line; two tools are two.
        let both = "root_pct:df home_pct:df smart:smartctl";
        assert_eq!(told(&[both; 3], &[]), ["CHECK  a  df gave no answer", "CHECK  a  smartctl gave no answer"]);
        // What raises no problem of its own.
        assert_eq!(told(&["updates_available:apt-get ips:ip apps_dir sudo_recent:journalctl"; 3], &[]), [""; 0]);
        let stopped = "fail2ban:fail2ban-client:stopped";
        let says = "CHECK  a  fail2ban-client gave no answer (fail2ban is not running)";
        assert_eq!(told(&[stopped, "fail2ban:fail2ban-client", stopped], &[]), [says]);
        assert_eq!(told(&["app_my_demo"; 3], &[]), ["CHECK  a  my-demo gave no answer"]);
        // Made by hand.
        assert_eq!(told(&["zfs: :zpool :: zfs"; 3], &[]), ["CHECK  a  zfs gave no answer"]);
        assert_eq!(told(&[format!("zfs:{}", "x".repeat(200)).as_str(); 3], &[]), [""; 0]);
    }
}
