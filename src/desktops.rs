//! The desktops' part of a check (docs/PLAN.md, "Desktops"): it comes after the servers', under a
//! lock of its own and with less patience for a hub that hangs, and goes by the same rules about what is in
//! a report.
//!
//! What differs is what silence means. People switch a desktop off and carry it about, so one that
//! doesn't report is no problem. What was wrong with it, by its last report, is not known to be solved
//! either: those problems are not listed, but they stay open until it reports again.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::check;
use crate::clock;
use crate::error::{Error, Result};
use crate::fetch::{self, Cached, Config, Fetched, HubError, Limits, Paths, Warning};
use crate::problemlog;
use crate::side::Side;
use crate::since::Starts;
use crate::status::{self, HubView, Problem, ProblemKind, ServerView};
use crate::vitals::{key, Vitals};

/// Not heard from for this long, a desktop gets a mark: perhaps it is gone for good.
pub const LONG_AGO: Duration = Duration::from_secs(30 * 24 * 3600);

/// How many silent desktops `stix status --desktops` names.
const NAMES: usize = 5;

/// The part of a check that is still to come once the servers are known. Nothing is held for it: the
/// servers' part of another check never waits for the desktops.
pub struct Rest<'a> {
    cfg: Option<&'a Config>,
    paths: &'a Paths,
    limits: &'a Limits,
    /// Why the servers' part got nothing from the hub.
    hub_error: Option<HubError>,
}

/// What this client knows about the desktops after a check.
#[derive(Debug, Clone)]
pub struct Desktops {
    /// Every desktop with a file on the hub, and the expected ones without, by name.
    pub rows: Vec<Desktop>,
    /// Those of the desktops that report, and why the desktops could not be read, if so.
    pub problems: Vec<Problem>,
    /// Those of the desktops that don't report, by their last reports: open, but not listed.
    pub silent: Vec<Problem>,
    /// When each open problem appeared, from the problem log.
    pub since: Starts,
    pub fetched: Fetched,
    /// When the check ran.
    pub at: SystemTime,
    /// Why this could not be written to the problem log.
    pub log_error: Option<Error>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Desktop {
    pub name: String,
    pub seen: Seen,
    /// Its problems that are open but not listed, because it doesn't report.
    pub open: usize,
    /// It was last seen more than [`LONG_AGO`].
    pub long_ago: bool,
}

/// When a desktop was heard from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// Within the last 15 minutes: then, by this client's clock, in epoch seconds.
    Reporting(i64),
    /// Longer ago: then.
    Last(i64),
    /// It is expected, and has no file on the hub.
    Never,
}

impl<'a> Rest<'a> {
    pub fn new(cfg: &'a Config, paths: &'a Paths, limits: &'a Limits, hub_error: Option<HubError>) -> Self {
        Self { cfg: cfg.desktops.as_deref(), paths, limits, hub_error }
    }

    /// Fetches and judges the desktops, and records their problems; `None` when this client reads none.
    ///
    /// # Errors
    /// Local file problems, or another stix that hangs; what the hub doesn't give is a HUB problem, not
    /// an error.
    pub fn desktops(self) -> Option<Result<Desktops>> {
        Some(self.check(self.cfg?))
    }

    fn check(&self, cfg: &Config) -> Result<Desktops> {
        let (paths, limits) = (self.paths.of_desktops(), self.limits.of_desktops());
        // Until it is recorded: two of these must not write what they found in the wrong order.
        let _lock = fetch::lock(&paths, &limits, &|_| ())?;
        let now = SystemTime::now();
        let fetched = fetch::refresh(cfg, &paths, now, limits.after(self.hub_error.as_ref()), &|| ())?;
        // The servers' part has that in the log already.
        let hub_away = matches!(self.hub_error, Some(HubError::Unreachable(_)));
        judged(cfg, &paths.log, fetched, now, !hub_away)
    }
}

/// Judges what a fetch gave, and records it unless there is nothing new to know.
fn judged(cfg: &Config, log: &Path, fetched: Fetched, now: SystemTime, record: bool) -> Result<Desktops> {
    let (last, mut log_error) = check::last_open(log, Side::Desktops);
    let Judged { rows, mut listed, silent } = judge(cfg, &fetched, &last, now);
    listed.extend(folder(cfg, &fetched));
    status::sort_stable(&mut listed);
    let open: Vec<Problem> = listed.iter().chain(&silent).cloned().collect();
    let starts = check::starts(&fetched, &open);
    if record && log_error.is_none() {
        log_error = check::recorded(problemlog::record(log, Side::Desktops, &open, &starts, now));
    }
    status::serious_first(&mut listed);
    let since = check::since(log, Side::Desktops, starts);
    Ok(Desktops { rows, problems: listed, silent, since, fetched, at: now, log_error })
}

/// Why no desktop tells anything now. That none has a problem is then not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quiet {
    /// None has ever reported.
    NoneYet,
    NoneNow,
}

impl Quiet {
    /// `None` when one of them is reporting. `known` have a file on the hub.
    pub fn of(known: usize, reporting: usize) -> Option<Self> {
        match (known, reporting) {
            (0, _) => Some(Self::NoneYet),
            (_, 0) => Some(Self::NoneNow),
            _ => None,
        }
    }

    pub fn says(self) -> &'static str {
        match self {
            Self::NoneYet => "No desktop has reported yet.",
            Self::NoneNow => "No desktop is reporting now.",
        }
    }
}

impl Desktops {
    /// What `stix status --desktops` prints.
    pub fn report(&self, local: clock::Local) -> String {
        let quiet = self.fetched.listed.as_ref().and_then(|files| Quiet::of(files.len(), self.reporting()));
        let silent: BTreeSet<&str> = self.silent.iter().map(|p| p.server.as_str()).collect();
        let says = quiet.map_or("no problems on reporting desktops", Quiet::says);
        match self.counted() {
            Some(counted) if self.problems.is_empty() && !silent.is_empty() => {
                let names: Vec<&str> = silent.iter().copied().take(NAMES).collect();
                let more = silent.len() - names.len();
                let more = if more > 0 { format!("  +{more} more") } else { String::new() };
                let (says, n, names) = (says.trim_end_matches('.'), silent.len(), names.join(", "));
                format!("{says}; {n} silent with an open problem: {names}{more} ({counted})\n")
            }
            Some(counted) if self.problems.is_empty() && quiet.is_some() => format!("{says} ({counted})\n"),
            counted => status::report(&self.problems, counted.as_deref(), local, clock::epoch(self.at)),
        }
    }

    /// "3 desktops, 1 reporting"; `None` when the hub's folder could not be read.
    fn counted(&self) -> Option<String> {
        let files = self.fetched.listed.as_ref()?.len();
        Some(format!("{}, {} reporting", status::count(files, Side::Desktops.machine()), self.reporting()))
    }

    fn reporting(&self) -> usize {
        self.rows.iter().filter(|d| matches!(d.seen, Seen::Reporting(_))).count()
    }
}

/// What there is to say about the desktops' folder on the hub.
fn folder(cfg: &Config, fetched: &Fetched) -> Vec<Problem> {
    match &fetched.hub_error {
        Some(why) => {
            let detail = format!("desktops could not be read: {}", why.reason());
            vec![Problem::new(ProblemKind::Hub, &cfg.hub, "", detail)]
        }
        None => check::folder_problems(cfg, fetched, Side::Desktops),
    }
}

/// The desktops, their problems to list, and those of silent ones, which only stay open.
struct Judged {
    rows: Vec<Desktop>,
    listed: Vec<Problem>,
    silent: Vec<Problem>,
}

/// Judges each desktop; `all` are the problems that the log says are open.
fn judge(cfg: &Config, fetched: &Fetched, all: &[Problem], now: SystemTime) -> Judged {
    let (mut rows, mut listed, mut silent) = (Vec::new(), Vec::new(), Vec::new());
    let last = |name: &str| -> Vec<Problem> {
        all.iter().filter(|p| p.kind != ProblemKind::Hub && p.server == name).cloned().collect()
    };
    for c in &fetched.servers {
        let ago = heard(c);
        let then = clock::epoch(now) - i64::try_from(ago.as_secs()).unwrap_or(i64::MAX);
        let (mut seen, mut open) = (Seen::Reporting(then), 0);
        if ago >= status::FRESH_UNDER {
            seen = Seen::Last(then);
            let still = problems(c, fetched, &last(&c.name), false);
            open = still.len();
            silent.extend(still);
        } else if c.left_out || fetched.hub_error.is_some() {
            let mut shown = last(&c.name); // Nothing new is known.
            status::mark_unknown(&mut shown, |_| c.vitals.as_ref());
            listed.extend(shown);
        } else {
            listed.extend(problems(c, fetched, &last(&c.name), true));
        }
        rows.push(Desktop { name: c.name.clone(), seen, open, long_ago: ago >= LONG_AGO });
    }
    let known = |name: &String| rows.iter().any(|d| d.name == *name);
    // A listing that was cut off can't tell that a file isn't there.
    let cut = fetched.warnings.contains(&Warning::ListingCut);
    // No row, but not gone from the hub as far as this check can tell.
    let there = |name: &String| cut || fetched.listed.as_ref().is_none_or(|files| files.contains(name));
    silent.extend(all.iter().filter(|p| p.kind != ProblemKind::Hub && !known(&p.server) && there(&p.server)).cloned());
    let without: Vec<&String> = match &fetched.listed {
        Some(_) if cut => Vec::new(),
        Some(files) => cfg.expect.difference(files).filter(|n| !known(n)).collect(),
        None => cfg.expect.iter().filter(|n| !known(n)).collect(),
    };
    let never = |name: &String| Desktop { name: name.clone(), seen: Seen::Never, open: 0, long_ago: false };
    let without: Vec<Desktop> = without.into_iter().map(never).collect();
    rows.extend(without);
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    Judged { rows, listed, silent }
}

/// How long ago this desktop was heard from. A report that can't be read is a sign of life too. One that
/// is dated in the future says only since when this client has seen it.
fn heard(c: &Cached) -> Duration {
    let copy = c.future.map_or(c.age, |f| f.seen_for);
    let broken = c.broken_ago.filter(|ago| *ago >= -status::CLOCK_OFF_OVER);
    broken.map_or(copy, |ago| copy.min(Duration::from_secs(u64::try_from(ago).unwrap_or(0))))
}

/// The problems of a desktop by its last report and the servers' rules, with those `open` in the log that a
/// reading without an answer keeps. How busy it is and who gets in is its user's own affair, and it is
/// never late. While it isn't `reporting`, the hub's clock is no matter either: its own is judged by the date in
/// the report and when that came, which is the same for every client at any time.
fn problems(c: &Cached, fetched: &Fetched, open: &[Problem], reporting: bool) -> Vec<Problem> {
    let view = check::view(c, fetched.hub_now);
    let future = view.future.filter(|_| reporting).map(|f| status::Future { seen_for: Duration::ZERO, ..f });
    // `skew` takes a file dated ahead of the hub's clock as one that came now.
    let ahead = if reporting { 0 } else { i64::try_from(c.ahead.as_secs()).unwrap_or(i64::MAX) };
    let skew = view.skew.map(|off| off.saturating_sub(ahead));
    let view = [ServerView { age: Duration::ZERO, future, skew, ..view }];
    let mut found = status::judge(HubView { address: "", error: None }, &view);
    let still = status::still_open(&view, &found, open);
    found.extend(still.listed);
    found.retain(|p| counts(p.kind) && !idle_check(p, view[0].vitals));
    found
}

/// Whether this kind is a problem on a desktop.
pub fn counts(kind: ProblemKind) -> bool {
    use ProblemKind::{Cpu, Fail2ban, Gpu, Logins, Mem};
    !matches!(kind, Cpu | Mem | Gpu | Logins | Fail2ban)
}

/// Whether this is a CHECK only about readings that are no problem on a desktop. A tool that hung is told
/// in any case.
fn idle_check(p: &Problem, v: Option<&Vitals>) -> bool {
    let counts = |r: &str| matches!(r, key::ZFS | key::SMART | key::ROOT_PCT | key::HOME_PCT | key::FAILED_UNITS);
    p.kind == ProblemKind::Check
        && v.is_some_and(|v| {
            !v.probes_hung().contains(&p.subject)
                && !v.no_answers(0).any(|a| a.tool == p.subject && (a.app().is_some() || counts(a.reading)))
        })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::clock::HubTime;
    use crate::fetch::parse_config;
    use crate::listing::{Known, Plan};
    use crate::problemlog::{entries, Event};
    use crate::pull::Pulled;
    use std::fs;
    use std::path::PathBuf;

    const DAY: i64 = 24 * 60;
    const UTC: clock::Local = clock::Local { offset: 0 };
    const HEALTHY: &str = include_str!("../tests/fixtures/healthy-resolute.vitals");

    fn at(minute: i64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(1_797_000_000 + minute * 60).unwrap())
    }

    /// A good report of that minute, with these values in it.
    fn report(minute: i64, values: &[(&str, &str)]) -> String {
        let time = clock::utc_iso(clock::epoch(at(minute)));
        let mut text = HEALTHY.to_string();
        for (key, value) in values.iter().chain(&[("timestamp", time.as_str())]) {
            let old = text.lines().find(|l| l.starts_with(&format!("{key}="))).map(|l| format!("{l}\n"));
            text = match old {
                Some(old) => text.replacen(&old, &format!("{key}={value}\n"), 1),
                None => text.replacen("history_count=", &format!("{key}={value}\nhistory_count="), 1),
            };
        }
        text
    }

    /// A hub's folder of desktops, and a client that reads it. `files` are the reports there, each with
    /// the minute at which it came.
    struct Hub {
        dir: PathBuf,
        paths: Paths,
        cfg: Config,
        files: Vec<(&'static str, String, i64)>,
    }

    impl Hub {
        fn new(tag: &str, expect: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("stix-desktops-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let paths = Paths::under(&dir, None, None).of_desktops();
            fs::create_dir_all(&paths.cache).unwrap();
            let text = format!("hub=10.77.0.1\ndesktop_user=vitals-desktops\n{expect}");
            Self { dir, paths, cfg: *parse_config(&text).unwrap().desktops.unwrap(), files: Vec::new() }
        }

        fn put(&mut self, name: &'static str, text: String, minute: i64) {
            self.files.retain(|(n, ..)| *n != name);
            self.files.push((name, text, minute));
        }

        fn judge(&self, minute: i64, pulled: Pulled, record: bool) -> Desktops {
            let fetched = fetch::take_in(pulled, &self.paths, &self.dir.join("in"), at(minute)).unwrap();
            judged(&self.cfg, &self.paths.log, fetched, at(minute), record).unwrap()
        }

        fn check(&self, minute: i64) -> Desktops {
            let inc = self.dir.join("in");
            fs::create_dir_all(&inc).unwrap();
            let mut listing = String::new();
            for (name, text, came) in &self.files {
                let file = inc.join(format!("{name}.vitals"));
                fs::write(&file, text).unwrap();
                fs::File::options().write(true).open(&file).unwrap().set_modified(at(*came)).unwrap();
                listing += &format!("-rw-r----- 1 999 988 900 Dec 27 10:00 /files/{name}.vitals\n");
            }
            let plan = Plan::new(&listing, "/files", false, &Known::new());
            self.judge(minute, Pulled::Listed { plan, hub_now: Some(HubTime(at(minute))), unfinished: false }, true)
        }

        fn fails(&self, minute: i64, why: HubError, record: bool) -> Desktops {
            self.judge(minute, Pulled::Failed(why), record)
        }

        /// What the log has, without the times.
        fn log(&self) -> Vec<(Event, ProblemKind, String)> {
            entries(&self.paths.log).unwrap().into_iter().map(|e| (e.event, e.kind, e.machine())).collect()
        }
    }

    /// What a client with an empty log finds of a desktop whose last report is an hour old.
    pub fn seen_by_a_new_client(name: &'static str, values: &[(&str, &str)]) -> Desktops {
        let mut hub = Hub::new("new-client", "");
        hub.put(name, report(0, values), 0);
        hub.check(60)
    }

    impl Drop for Hub {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn lines(d: &Desktops) -> Vec<String> {
        d.problems.iter().map(ToString::to_string).collect()
    }

    fn row(name: &str, seen: Seen, open: usize, long_ago: bool) -> Desktop {
        Desktop { name: name.into(), seen, open, long_ago }
    }

    fn reporting(minute: i64) -> Seen {
        Seen::Reporting(clock::epoch(at(minute)))
    }

    fn last(minute: i64) -> Seen {
        Seen::Last(clock::epoch(at(minute)))
    }

    /// "no problems" is only said of desktops that report.
    #[test]
    fn what_status_says_when_nobody_reports() {
        let mut hub = Hub::new("quiet", "expect_desktop=pc2\n");
        assert_eq!(hub.check(0).report(UTC), "No desktop has reported yet. (0 desktops, 0 reporting)\n");
        hub.put("pc1", report(0, &[]), 0);
        assert_eq!(hub.check(1).report(UTC), "no problems (1 desktop, 1 reporting)\n");
        assert_eq!(hub.check(20).report(UTC), "No desktop is reporting now. (1 desktop, 0 reporting)\n");
        let away = hub.fails(21, HubError::FolderUnreadable("gone".into()), true);
        assert!(away.report(UTC).ends_with("desktops could not be read: gone\n"), "{away:?}");
    }

    /// With the log and the cache in one folder no lock may be another's: stix would wait for itself. A log
    /// that can't be written takes nothing away from what was found.
    #[test]
    fn a_check_with_one_folder_for_all_and_one_without_its_log() {
        let dir = std::env::temp_dir().join(format!("stix-one-folder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, Some(dir.join("all")), Some(dir.join("all")));
        assert_eq!(paths.log.parent(), Some(paths.cache.as_path()));
        let limits = Limits { margin: Duration::from_secs(1), listing: Duration::from_secs(2), ..fetch::LIMITS };
        let cfg = parse_config("hub=host.invalid\ndesktop_user=vitals-desktops\n").unwrap();
        let run = || check::run_within(&cfg, &paths, &limits, &|_| panic!("it waits for itself"), &|| ());
        let (check, rest) = match run() {
            Ok(found) => found,
            Err(e) => {
                assert_eq!(e.kind(), crate::error::ErrorKind::Command, "no sftp here: {e}");
                return;
            }
        };
        assert!(check.log_error.is_none() && check.problems[0].kind == ProblemKind::Hub, "{check:?}");
        assert!(rest.desktops().unwrap().unwrap().log_error.is_none());
        fs::remove_file(&paths.log).unwrap();
        let place = paths.log.with_extension("log.lock");
        fs::remove_file(&place).unwrap();
        fs::create_dir(&place).unwrap();
        let (check, _) = run().unwrap();
        assert_eq!(check.problems[0].kind, ProblemKind::Hub);
        let why = check.log_error.unwrap().to_string();
        assert!(
            why.starts_with("could not write the problem log: locking ") && why.contains("it is a folder"),
            "{why}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// One that reports has no problem, and others had one when they were last seen.
    #[test]
    fn status_names_the_silent_ones_with_a_problem() {
        let names = ["pc1", "pc2", "pc3", "pc4", "pc5", "pc6", "pc7"];
        for (n, want) in [(1, "1 silent with an open problem: pc1"), (2, "2 silent with an open problem: pc1, pc2")] {
            let mut hub = Hub::new("named", "");
            names[..n].iter().for_each(|name| hub.put(name, report(0, &[("root_pct", "95")]), 0));
            hub.check(1);
            hub.put("on", report(30, &[]), 30);
            let says = hub.check(31).report(UTC);
            assert_eq!(says, format!("no problems on reporting desktops; {want} ({} desktops, 1 reporting)\n", n + 1));
        }
        let mut hub = Hub::new("named", "");
        names.iter().for_each(|name| hub.put(name, report(0, &[("root_pct", "95")]), 0));
        hub.check(1);
        hub.put("on", report(30, &[]), 30);
        assert!(hub
            .check(31)
            .report(UTC)
            .contains("7 silent with an open problem: pc1, pc2, pc3, pc4, pc5  +2 more ("));
        let away = hub.check(60).report(UTC);
        assert!(away.starts_with("No desktop is reporting now; 7 silent with an open problem: pc1, pc2, "), "{away}");
        // With a problem of one that reports it is the list, as ever.
        hub.put("on", report(62, &[("root_pct", "95")]), 62);
        assert_eq!(hub.check(63).report(UTC), "DISK  on  root disk 95% full\n1 problem (8 desktops, 1 reporting)\n");
    }

    /// This client never saw it report, or saw something else then: its last file says how it was.
    #[test]
    fn a_silent_desktop_is_judged_by_its_last_report() {
        let mut hub = Hub::new("fresh", "");
        let times = [clock::utc_iso(clock::epoch(at(-10))), clock::utc_iso(clock::epoch(at(-20)))];
        let mut full = vec![("root_pct", "95"), ("failed_logins", "99")];
        full.extend([("history_1_timestamp", times[0].as_str()), ("history_1_root_pct", "93")]);
        full.extend([("history_2_timestamp", times[1].as_str()), ("history_2_root_pct", "80")]);
        hub.put("pc1", report(0, &full), 0);
        hub.put("on", report(600, &[]), 600);
        let found = hub.check(601);
        assert_eq!(lines(&found), [""; 0], "not listed");
        assert_eq!(found.rows, [row("on", reporting(600), 0, false), row("pc1", last(0), 1, false)]);
        let disk = Problem::new(ProblemKind::Disk, "pc1", "", "root disk 95% full");
        assert_eq!(found.silent, std::slice::from_ref(&disk), "by the desktops' rules");
        let says = "no problems on reporting desktops; 1 silent with an open problem: pc1 (2 desktops, 1 reporting)\n";
        assert_eq!(found.report(UTC), says);
        // It is in the log once, from its first sample on.
        let began = crate::since::Since::exactly(clock::epoch(at(-10)));
        assert_eq!(found.since.values().copied().collect::<Vec<_>>(), [began]);
        hub.check(610);
        assert_eq!(hub.log(), [(Event::Appeared, ProblemKind::Disk, "pc1 (desktop)".to_string())]);
        // The same with the hub away.
        assert_eq!(hub.fails(620, HubError::Unreachable("no route".into()), false).silent, [disk]);
        // It reported once more while this client was off, and all was well. What the log had is solved.
        hub.put("pc1", report(700, &[]), 700);
        let found = hub.check(1000);
        assert_eq!((found.silent.len(), hub.log().len()), (0, 2));
        // A reading that is unknown there keeps what the log has, and brings up nothing by itself.
        hub.put("pc1", report(1100, &[("zfs", "not_healthy")]), 1100);
        hub.check(1101);
        let unknown = [("zfs", "unknown"), ("probes_failed", "zfs:zpool")];
        // Its earlier samples don't say anything about it either.
        let text: String =
            report(1110, &unknown).lines().filter(|l| !l.contains("_zfs=")).map(|l| format!("{l}\n")).collect();
        hub.put("pc1", text.clone(), 1110);
        hub.put("pc2", text, 1110);
        let silent = hub.check(2000).silent;
        assert_eq!(silent.iter().map(|p| (p.kind, p.server.as_str())).collect::<Vec<_>>(), [(ProblemKind::Zfs, "pc1")]);
    }

    /// A file that came while the hub's clock was ahead. The date in the report against when it came counts,
    /// so a client that saw it and a new one say the same, now and later.
    #[test]
    fn the_clock_of_a_silent_desktop() {
        for (written, want) in [(1000, vec![]), (0, vec!["CLOCK  pc1  clock 1000 min behind the hub's"])] {
            let mut saw = Hub::new(&format!("ahead-saw-{written}"), "");
            saw.put("pc1", report(written, &[]), 1000);
            saw.check(0);
            for minute in [20, 500, 1100, 3000] {
                let mut new = Hub::new(&format!("ahead-new-{written}-{minute}"), "");
                new.put("pc1", report(written, &[]), 1000);
                if minute < 1000 {
                    new.check(minute - 16); // Until then the date is news to it.
                }
                for (who, hub) in [("saw it", &saw), ("new", &new)] {
                    let found = hub.check(minute);
                    let silent: Vec<String> = found.silent.iter().map(ToString::to_string).collect();
                    assert_eq!(
                        (silent, found.problems),
                        (want.iter().map(ToString::to_string).collect(), vec![]),
                        "{who}, {minute}"
                    );
                }
            }
        }
    }

    /// A log that can't be used hides nothing.
    #[test]
    fn desktops_without_a_log() {
        for odd in ["folder", "text"] {
            let mut hub = Hub::new(&format!("no-log-{odd}"), "");
            fs::create_dir_all(hub.paths.log.parent().unwrap()).unwrap();
            match odd {
                "folder" => fs::create_dir(&hub.paths.log).unwrap(),
                _ => fs::write(&hub.paths.log, "my notes\n").unwrap(),
            }
            hub.put("on", report(30, &[("root_pct", "95")]), 30);
            hub.put("pc1", report(0, &[("root_pct", "95")]), 0);
            let found = hub.check(31);
            assert_eq!(lines(&found), ["DISK  on  root disk 95% full"], "{odd}");
            assert_eq!((found.silent.len(), found.since.len()), (1, 2), "{odd}");
            let why = found.log_error.unwrap().to_string();
            assert!(why.starts_with("could not read the problem log: ") && why.contains("move it away"), "{why}");
        }
    }

    /// Switched off with a problem: it is no longer listed, but nothing says that it is solved, until the
    /// desktop is back and reports without it.
    #[test]
    fn a_silent_desktop_keeps_its_problems_open() {
        let mut hub = Hub::new("silent", "");
        hub.put("pc1", report(0, &[("failed_units", "a.service"), ("root_pct", "95")]), 0);
        let found = hub.check(14);
        assert_eq!(lines(&found), ["DISK  pc1  root disk 95% full", "UNIT  pc1  a.service failed"]);
        assert_eq!(found.rows, [row("pc1", reporting(0), 0, false)]);
        assert_eq!(found.counted().unwrap(), "1 desktop, 1 reporting");
        for (minute, long_ago) in [(15, false), (36, false), (30 * DAY - 1, false), (30 * DAY, true)] {
            let found = hub.check(minute);
            assert_eq!(lines(&found), [""; 0], "never STALE or OFFLINE either");
            assert_eq!(found.rows, [row("pc1", last(0), 2, long_ago)]);
            let says = "No desktop is reporting now; 1 silent with an open problem: pc1 (1 desktop, 0 reporting)\n";
            assert_eq!(found.report(UTC), says);
            assert_eq!(hub.log().len(), 2, "nothing new in the log");
        }
        let back = 31 * DAY;
        hub.put("pc1", report(back, &[("failed_units", "a.service")]), back);
        assert_eq!(lines(&hub.check(back + 1)), ["UNIT  pc1  a.service failed"]);
        let resolved = (Event::Resolved, ProblemKind::Disk, "pc1 (desktop)".to_string());
        assert_eq!(hub.log()[2..], [resolved], "the other one goes on");
        // Forgotten on the hub: nothing of it is left open.
        hub.files.clear();
        assert_eq!(hub.check(back + 2).rows, []);
        assert_eq!(hub.log()[3], (Event::Resolved, ProblemKind::Unit, "pc1 (desktop)".to_string()));
    }

    #[test]
    fn what_counts_on_a_desktop() {
        let mut hub = Hub::new("kinds", "");
        let busy = [("mem_used_pct", "99"), ("gpu_util", "99"), ("load", "99.0"), ("load_pct", "900")];
        let samples: Vec<(String, &str)> =
            busy.iter().flat_map(|(k, v)| (1..=6).map(move |n| (format!("history_{n}_{k}"), *v))).collect();
        let mut values: Vec<(&str, &str)> = samples.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        values.extend(busy);
        values.extend([
            ("failed_logins", "99"),
            ("fail2ban", "banned 9"),
            ("zfs", "not_healthy"),
            ("smart", "warning"),
        ]);
        values.extend([
            ("root_pct", "90"),
            ("home_pct", "90"),
            ("failed_units", "a.service"),
            ("probes_hung", "zpool"),
        ]);
        values.extend([("app_demo", "problem"), ("app_demo_problems", "it broke")]);
        hub.put("pc1", report(0, &values).replace("history_count=0", "history_count=6"), 0);
        let kinds: Vec<&str> = hub.check(1).problems.iter().map(|p| p.kind.as_str()).collect();
        assert_eq!(kinds, ["ZFS", "SMART", "DISK", "DISK", "UNIT", "CHECK", "APP"]);
        hub.put("pc1", report(0, &[("root_pct", "89"), ("home_pct", "89")]), 1);
        assert_eq!(lines(&hub.check(2)), [""; 0]);
    }

    /// An unknown reading solves nothing here either, and a tool that keeps failing is a CHECK, unless it
    /// is only asked for what is no problem on a desktop.
    #[test]
    fn readings_without_an_answer() {
        let mut hub = Hub::new("unknown", "");
        let times: Vec<String> = [10, 20].map(|m| clock::utc_iso(clock::epoch(at(30 - m)))).to_vec();
        let silent = |tools: &str| {
            let mut values = vec![("zfs", "unknown"), ("fail2ban", "unknown"), ("failed_logins", "unknown")];
            values.extend([("gpu_util", "unknown"), ("probes_failed", tools), ("history_1_timestamp", &times[0])]);
            values.extend([("history_1_probes_failed", tools), ("history_2_timestamp", &times[1])]);
            values.push(("history_2_probes_failed", tools));
            let text =
                report(30, &values).lines().filter(|l| !l.contains("_zfs=")).fold(String::new(), |t, l| t + l + "\n");
            text.replace("history_count=0", "history_count=2")
        };
        hub.put("pc1", report(0, &[("zfs", "not_healthy")]), 0);
        hub.check(1);
        hub.put("pc1", silent("zfs:zpool failed_logins:journalctl fail2ban:fail2ban-client gpu_util:nvidia-smi"), 30);
        let found = hub.check(31);
        assert_eq!(lines(&found), ["ZFS  pc1  a ZFS pool is not healthy", "CHECK  pc1  zpool gave no answer"]);
        assert!(found.problems.iter().any(|p| p.kind == ProblemKind::Zfs && p.unknown.is_some()));
        assert_eq!(hub.log().len(), 2);
        // The same with the hub away.
        let away = hub.fails(32, HubError::Unreachable("no route".into()), false);
        let zfs = |d: &Desktops| d.problems.iter().find(|p| p.kind == ProblemKind::Zfs).cloned();
        assert_eq!(zfs(&away), zfs(&found));
        // One that hangs is told whatever it is asked for.
        hub.put(
            "pc1",
            silent("failed_logins:journalctl").replace("zfs=unknown", "zfs=healthy\nprobes_hung=journalctl"),
            32,
        );
        assert_eq!(lines(&hub.check(33)), ["CHECK  pc1  journalctl did not answer in 20 s"]);
    }

    /// Files that can't be read come from a desktop that is on.
    #[test]
    fn a_broken_report_is_a_sign_of_life() {
        let mut hub = Hub::new("broken", "");
        hub.put("pc1", report(0, &[]), 0);
        hub.check(1);
        for minute in [50, 60] {
            hub.put("pc1", "junk".into(), minute);
            hub.check(minute + 1);
        }
        let found = hub.check(62);
        assert_eq!(found.rows, [row("pc1", reporting(60), 0, false)]);
        assert!(lines(&found).len() == 1 && lines(&found)[0].starts_with("UNREADABLE  pc1  "), "{found:?}");
        let found = hub.check(80);
        assert_eq!((lines(&found).len(), &found.rows), (0, &vec![row("pc1", last(60), 1, false)]));
    }

    #[test]
    fn a_clock_that_is_off_and_a_date_in_the_future() {
        let mut hub = Hub::new("clock", "");
        hub.put("pc1", report(-20, &[]), 0);
        assert_eq!(lines(&hub.check(1)), ["CLOCK  pc1  clock 20 min behind the hub's"]);
        hub.put("pc1", report(10, &[]), 1000);
        assert_eq!(lines(&hub.check(10)), ["CLOCK  pc1  file dated 16 h in the future"]);
        assert_eq!(hub.check(24).rows[0].seen, reporting(10));
        let found = hub.check(26);
        assert_eq!((lines(&found).len(), found.rows[0].seen), (0, last(10)), "the same date for 15 minutes");
    }

    #[test]
    fn an_expected_desktop_that_never_reported_is_no_problem() {
        let mut hub = Hub::new("never", "expect_desktop=pc2\nexpect_desktop=pc1\n");
        hub.put("pc1", report(0, &[]), 0);
        let found = hub.check(1);
        assert_eq!(lines(&found), [""; 0]);
        assert_eq!(found.rows, [row("pc1", reporting(0), 0, false), row("pc2", Seen::Never, 0, false)]);
        assert_eq!(found.counted().unwrap(), "1 desktop, 1 reporting");
    }

    /// The desktops' folder can't be read: that is one line, and what is known stays as it was.
    #[test]
    fn desktops_that_could_not_be_read() {
        let mut hub = Hub::new("unread", "");
        hub.put("pc1", report(0, &[("failed_units", "a.service")]), 0);
        hub.check(1);
        let refused = || HubError::Unreachable("Permission denied (publickey).".into());
        let hub_line = "HUB  10.77.0.1  desktops could not be read: Permission denied (publickey).";
        let found = hub.fails(10, refused(), true);
        assert_eq!(lines(&found), [hub_line, "UNIT  pc1  a.service failed"]);
        assert_eq!(found.counted(), None);
        let found = hub.fails(30, refused(), true);
        assert_eq!((lines(&found), found.rows[0].open), (vec![hub_line.to_string()], 1), "silent for all it knows");
        // The hub's own name stays as it is in a list of both.
        assert_eq!(hub.log()[1..], [(Event::Appeared, ProblemKind::Hub, "10.77.0.1".to_string())]);
        hub.put("pc1", report(31, &[("failed_units", "a.service")]), 31);
        hub.check(32);
        assert_eq!(hub.log()[2..], [(Event::Resolved, ProblemKind::Hub, "10.77.0.1".to_string())]);
        // When the servers' part didn't reach the hub, the log has that already.
        hub.fails(33, refused(), false);
        assert_eq!(hub.log().len(), 3);
        // A lost cache makes nobody well.
        fs::remove_dir_all(&hub.paths.cache).unwrap();
        fs::create_dir_all(&hub.paths.cache).unwrap();
        hub.fails(34, refused(), true);
        assert!(!hub.log().contains(&(Event::Resolved, ProblemKind::Unit, "pc1 (desktop)".to_string())));
    }

    /// A server of the same name has the same problem: two problems, each with its own life.
    #[test]
    fn a_server_of_the_same_name_is_another_machine() {
        let mut hub = Hub::new("twins", "");
        let unit = Problem::new(ProblemKind::Unit, "pc1", "a.service", "a.service failed");
        let servers = |found: &[Problem], minute: i64| {
            problemlog::record(&hub.paths.log, Side::Servers, found, &Starts::new(), at(minute)).unwrap().len()
        };
        assert_eq!(servers(std::slice::from_ref(&unit), 0), 1);
        let text = report(5, &[("failed_units", "a.service")]);
        let log = hub.paths.log.clone();
        hub.put("pc1", text, 5);
        hub.check(6);
        assert_eq!(entries(&log).unwrap().len(), 2, "both are there");
        problemlog::record(&log, Side::Servers, &[], &Starts::new(), at(7)).unwrap();
        assert_eq!(problemlog::last_open(&log, Side::Desktops).unwrap(), [unit]);
        assert_eq!(problemlog::last_open(&log, Side::Servers).unwrap(), []);
        assert_eq!(hub.log()[2], (Event::Resolved, ProblemKind::Unit, "pc1".to_string()));
        assert_ne!(hub.paths.cache, Paths::under(&hub.dir, None, None).cache, "a cache of its own");
    }
}
