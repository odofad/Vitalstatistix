//! Judging the fleet: fresh, stale or offline, and every problem rule
//! (docs/PLAN.md, "State and problem rules" and "How problems combine").
//!
//! Pure functions over parsed files and their ages, so every rule is tested
//! without a hub or a terminal.

use std::collections::BTreeSet;
use std::fmt;
use std::time::Duration;

use crate::clock;
use crate::vitals::{key, value, AppState, Vitals};

/// Under this age a file is fresh.
pub const FRESH_UNDER: Duration = Duration::from_secs(15 * 60);
/// Over this age a file is offline; between the two it is stale.
pub const OFFLINE_OVER: Duration = Duration::from_secs(35 * 60);
/// LOGINS is raised at this many failed logins in the collector's window.
pub const LOGINS_AT: u64 = 5;
/// CPU: load above this many times the core count, for three samples.
pub const LOAD_PER_CORE_OVER: f64 = 2.0;
/// MEM: used memory above this percentage, for three samples.
pub const MEM_PCT_OVER: f64 = 90.0;
/// GPU: busy above this percentage, for three samples.
pub const GPU_PCT_OVER: f64 = 80.0;
/// DISK from this root-disk use, in percent (no three-sample rule: disks fill, they don't spike).
pub const DISK_PCT_AT: f64 = 90.0;
/// CLOCK when a server's clock is further than this from the hub's. The collector
/// takes a minute or two to finish and deliver, so smaller gaps are normal.
pub const CLOCK_OFF_OVER: i64 = 5 * 60;
/// Failed units shown one per line; more fold into one line.
pub const MAX_UNITS: usize = 20;
/// How long the collector gives a tool (`PROBE_SECONDS` in `collect_vitals.sh`: change them
/// together), for CHECK.
const PROBE_SECONDS: u32 = 20;
/// The subject of a DISK problem about `/home`; the root disk has none.
pub const HOME_DISK: &str = "home";
/// The subject of the UNIT line for the units past [`MAX_UNITS`].
const MORE_UNITS: &str = "+more";
/// Separator between app name and record in an APP problem's subject.
pub(super) const APP_SUBJECT_SEP: char = '|';

/// How recent a server's file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Fresh,
    Stale,
    Offline,
}

/// The state for a file of `age`.
pub fn state_for_age(age: Duration) -> State {
    if age < FRESH_UNDER {
        State::Fresh
    } else if age <= OFFLINE_OVER {
        State::Stale
    } else {
        State::Offline
    }
}

/// A file that is dated in the future.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Future {
    /// How far ahead it was when this client first saw that date.
    pub ahead: Duration,
    /// How long this client has seen that same date.
    pub seen_for: Duration,
}

/// The state for a file of `age`. One dated in the `future` has no age to judge: it is never
/// called fresh, and offline once its date has been the same for that long.
pub fn state(age: Duration, future: Option<Future>) -> State {
    future.map_or_else(|| state_for_age(age), |f| state_for_age(f.seen_for).max(State::Stale))
}

/// Whether a file dated `ahead` of the hub's clock is further off than clocks normally are.
pub fn in_future(ahead: Duration) -> bool {
    ahead.as_secs() > CLOCK_OFF_OVER.unsigned_abs()
}

/// Declares [`ProblemKind`] and its names in one list, so a new kind can never be
/// left out of reading the log back (audit A-M12).
macro_rules! problem_kinds {
    ($($kind:ident => $name:literal),+ $(,)?) => {
        /// Kinds of problem. A list has the serious ones first, each group in this order (see
        /// [`serious_first`]).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum ProblemKind {
            $($kind),+
        }

        impl ProblemKind {
            /// Upper-case name, as in the Problems list and the problem log.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(ProblemKind::$kind => $name),+
                }
            }

            /// The kind for an [`as_str`](Self::as_str) name, for reading the log.
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(ProblemKind::$kind),)+
                    _ => None,
                }
            }
        }

        /// Every kind, in order (for tests).
        #[cfg(test)]
        pub const ALL_KINDS: &[ProblemKind] = &[$(ProblemKind::$kind),+];
    };
}

problem_kinds! {
    Hub => "HUB",
    Offline => "OFFLINE",
    Missing => "MISSING",
    Stale => "STALE",
    Unreadable => "UNREADABLE",
    Duplicate => "DUPLICATE",
    Zfs => "ZFS",
    Smart => "SMART",
    Disk => "DISK",
    Unit => "UNIT",
    Check => "CHECK",
    Apps => "APPS",
    App => "APP",
    Logins => "LOGINS",
    Fail2ban => "FAIL2BAN",
    Clock => "CLOCK",
    Cpu => "CPU",
    Mem => "MEM",
    Gpu => "GPU",
}

impl ProblemKind {
    /// Whether it is serious; the others are warnings. On the screens, ✖ and !.
    pub fn is_serious(self) -> bool {
        use ProblemKind::{Disk, Duplicate, Hub, Offline, Smart, Unreadable, Zfs};
        matches!(self, Hub | Offline | Unreadable | Duplicate | Zfs | Smart | Disk)
    }

    /// Whether every problem of this kind is about something named: a unit, a tool, an app's
    /// record. In the log a subject `-` then is that name, not "none".
    pub fn always_has_subject(self) -> bool {
        matches!(self, Self::Unit | Self::Check | Self::App)
    }
}

/// One current problem. Its identity is kind + server + subject; `detail`
/// holds the changing numbers and is not part of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Problem {
    pub kind: ProblemKind,
    pub server: String,
    /// Stable subject: the unit for UNIT, the tool for CHECK, `home` for that DISK, `app|record` for APP, empty otherwise.
    pub subject: String,
    pub detail: String,
}

impl Problem {
    pub fn new(kind: ProblemKind, server: &str, subject: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { kind, server: server.to_string(), subject: subject.into(), detail: detail.into() }
    }

    /// The label shown first on a Problems line: the kind, or for APP the app's name.
    pub fn label(&self) -> String {
        match self.kind {
            ProblemKind::App => self.subject.split(APP_SUBJECT_SEP).next().unwrap_or_default().to_ascii_uppercase(),
            other => other.as_str().to_string(),
        }
    }

    /// The identity used by the problem log.
    pub fn identity(&self) -> (ProblemKind, &str, &str) {
        (self.kind, &self.server, &self.subject)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}  {}  {}", self.label(), self.server, self.detail)
    }
}

/// What the client knows about one server.
#[derive(Debug, Clone)]
pub struct ServerView<'a> {
    /// The file's name without `.vitals`.
    pub name: &'a str,
    /// The last good file, if any.
    pub vitals: Option<&'a Vitals>,
    /// Age of the file on the hub.
    pub age: Duration,
    /// Set when the file is dated in the future.
    pub future: Option<Future>,
    /// The newest files failed to parse twice in a row, with the reason.
    pub unreadable: Option<&'a str>,
    /// The server's clock minus the hub's, in seconds: the file's `timestamp`
    /// against when it arrived on the hub. `None` when either is unknown.
    pub skew: Option<i64>,
    /// Two machines write this file (their `machine_id`s alternate), with the detail.
    pub duplicate: Option<&'a str>,
}

/// What the client knows about the hub.
#[derive(Debug, Clone, Copy)]
pub struct HubView<'a> {
    /// The hub's address, used as the HUB problem's server.
    pub address: &'a str,
    /// The HUB problem's detail when the last fetch failed (`fetch::HubError::detail`);
    /// `None` when it worked.
    pub error: Option<&'a str>,
}

/// Every current problem, by kind and server.
pub fn judge(hub: HubView<'_>, servers: &[ServerView<'_>]) -> Vec<Problem> {
    if let Some(err) = hub.error {
        // Nothing new is known while the hub is unreachable; the caller adds
        // the problems shown last time (see `with_last_shown`).
        return vec![Problem::new(ProblemKind::Hub, hub.address, "", err.to_string())];
    }
    let mut out = Vec::new();
    for s in servers {
        let minutes = s.future.map_or(s.age, |f| f.seen_for).as_secs() / 60;
        if let Some(f) = s.future {
            // Beside OFFLINE too: it says why the file's own time is no help.
            let detail = format!("file dated {} in the future", clock::span(f.ahead.as_secs() / 60));
            out.push(Problem::new(ProblemKind::Clock, s.name, "", detail));
        }
        match state(s.age, s.future) {
            State::Offline => {
                out.push(Problem::new(
                    ProblemKind::Offline,
                    s.name,
                    "",
                    format!("no vitals for {}", clock::span(minutes)),
                ));
                continue;
            }
            State::Stale if s.future.is_none() => {
                out.push(Problem::new(
                    ProblemKind::Stale,
                    s.name,
                    "",
                    format!("no vitals for {}", clock::span(minutes)),
                ));
            }
            State::Stale | State::Fresh => {}
        }
        if let Some(why) = s.unreadable {
            out.push(Problem::new(ProblemKind::Unreadable, s.name, "", why));
        }
        if let Some(d) = s.duplicate {
            out.push(Problem::new(ProblemKind::Duplicate, s.name, "", d));
        }
        if let Some(off) = s.skew.filter(|o| o.abs() > CLOCK_OFF_OVER && s.future.is_none()) {
            let way = if off > 0 { "ahead of" } else { "behind" };
            let min = off.abs() / 60;
            out.push(Problem::new(ProblemKind::Clock, s.name, "", format!("clock {min} min {way} the hub's")));
        }
        if let Some(v) = s.vitals {
            out.extend(content_problems(s.name, v));
        }
    }
    sort_stable(&mut out);
    out
}

/// The servers in `expect` that have no file on the hub, by the hub's own `listing`.
pub fn missing(expect: &BTreeSet<String>, listing: &BTreeSet<String>) -> Vec<Problem> {
    expect.difference(listing).map(|n| Problem::new(ProblemKind::Missing, n, "", "no file on the hub")).collect()
}

/// The list for an unreachable hub: the HUB line from [`judge`] plus the
/// problems shown last time, unchanged. Re-judging cached files would log
/// changes that never happened (test report phase4-c77c696, P4-06).
pub fn with_last_shown(mut hub_only: Vec<Problem>, last: Vec<Problem>) -> Vec<Problem> {
    hub_only.extend(last.into_iter().filter(|p| p.kind != ProblemKind::Hub));
    sort_stable(&mut hub_only);
    hub_only
}

/// Orders by kind, then server. The sort is stable, so the records of one app
/// keep the order the app wrote them in (most serious first, docs/app-health.md).
pub fn sort_stable(p: &mut [Problem]) {
    p.sort_by(|a, b| (a.kind, &a.server).cmp(&(b.kind, &b.server)));
}

/// Puts the serious problems first; within each group the order stays. The one order for people,
/// on every screen and in `stix status`. The log is written before this, as it always was.
pub fn serious_first(p: &mut [Problem]) {
    p.sort_by_key(|p| !p.kind.is_serious());
}

/// Whether sample `n` of a file (0 is now) shows this problem, for the kinds that the history
/// tells about; `None` for every other kind, and where the sample doesn't have the value.
///
/// The one place for these rules: [`content_problems`] asks it about now, and `since::start`
/// about each earlier sample.
pub fn shows(v: &Vitals, n: u32, kind: ProblemKind, subject: &str) -> Option<bool> {
    let reads = |k: &str, bad: &str| known(v, n, k).map(|s| s == bad);
    match kind {
        ProblemKind::Zfs => reads(key::ZFS, value::NOT_HEALTHY),
        ProblemKind::Smart => reads(key::SMART, value::WARNING),
        ProblemKind::Disk => number(v, n, disk_key(subject)).map(|x| x >= DISK_PCT_AT),
        ProblemKind::Unit => failed_units(v, n).map(|mut units| match subject {
            MORE_UNITS => units.count() > MAX_UNITS,
            _ => units.any(|u| u == subject),
        }),
        ProblemKind::Logins => failed_logins(v, n).map(|x| x >= LOGINS_AT),
        ProblemKind::Cpu | ProblemKind::Mem | ProblemKind::Gpu => {
            limit(v, kind).and_then(|(k, limit)| number(v, n, k).map(|x| x > limit))
        }
        _ => None,
    }
}

/// The value of a sample; `None` when it is missing, empty or unknown.
fn known<'a>(v: &'a Vitals, n: u32, k: &str) -> Option<&'a str> {
    v.sample(n, k).filter(|s| !matches!(*s, "" | value::UNKNOWN))
}

fn number(v: &Vitals, n: u32, k: &str) -> Option<f64> {
    v.sample(n, k)?.parse().ok()
}

fn disk_key(subject: &str) -> &'static str {
    if subject == HOME_DISK {
        key::HOME_PCT
    } else {
        key::ROOT_PCT
    }
}

/// The failed units of a sample; `None` when it can't tell.
fn failed_units(v: &Vitals, n: u32) -> Option<impl Iterator<Item = &str>> {
    let units = known(v, n, key::FAILED_UNITS)?;
    Some(if units == value::NONE { "" } else { units }.split_whitespace())
}

fn failed_logins(v: &Vitals, n: u32) -> Option<u64> {
    v.sample(n, key::FAILED_LOGINS)?.parse().ok()
}

/// The value that CPU, MEM or GPU watches, and what it must stay over. The number of cores is
/// the one of now; the samples don't have it.
fn limit(v: &Vitals, kind: ProblemKind) -> Option<(&'static str, f64)> {
    match kind {
        ProblemKind::Cpu => cores(v).map(|n| (key::LOAD, LOAD_PER_CORE_OVER * n)),
        ProblemKind::Mem => Some((key::MEM_USED_PCT, MEM_PCT_OVER)),
        ProblemKind::Gpu => Some((key::GPU_UTIL, GPU_PCT_OVER)),
        _ => None,
    }
}

fn cores(v: &Vitals) -> Option<f64> {
    number(v, 0, key::NPROC).filter(|n| *n > 0.0)
}

/// Problems read from one server's file.
pub fn content_problems(server: &str, v: &Vitals) -> Vec<Problem> {
    let mut out = Vec::new();
    let now = |kind, subject: &str| shows(v, 0, kind, subject) == Some(true);
    if now(ProblemKind::Zfs, "") {
        out.push(Problem::new(ProblemKind::Zfs, server, "", "a ZFS pool is not healthy"));
    }
    if now(ProblemKind::Smart, "") {
        out.push(Problem::new(ProblemKind::Smart, server, "", "a drive reports a SMART failure"));
    }
    for (subject, disk) in [("", "root"), (HOME_DISK, HOME_DISK)] {
        if let Some(pct) = v.get(disk_key(subject)).filter(|_| now(ProblemKind::Disk, subject)) {
            out.push(Problem::new(ProblemKind::Disk, server, subject, format!("{disk} disk {pct}% full")));
        }
    }
    // One line per unit, up to a limit; the rest fold into one line (audit A-S3).
    for unit in failed_units(v, 0).into_iter().flatten().take(MAX_UNITS) {
        out.push(Problem::new(ProblemKind::Unit, server, unit, format!("{unit} failed")));
    }
    if now(ProblemKind::Unit, MORE_UNITS) {
        let more = failed_units(v, 0).into_iter().flatten().count() - MAX_UNITS;
        out.push(Problem::new(ProblemKind::Unit, server, MORE_UNITS, format!("and {more} more failed units")));
    }
    for tool in v.probes_hung() {
        let detail = format!("{tool} did not answer in {PROBE_SECONDS} s");
        out.push(Problem::new(ProblemKind::Check, server, tool, detail));
    }
    if let Some(n) = failed_logins(v, 0).filter(|_| now(ProblemKind::Logins, "")) {
        out.push(Problem::new(ProblemKind::Logins, server, "", format!("{n} failed SSH logins in the last hour")));
    }
    if let Some(n) = banned(v).filter(|n| *n > 0) {
        out.push(Problem::new(ProblemKind::Fail2ban, server, "", format!("{n} addresses banned")));
    }
    out.extend(prolonged(server, v));
    if v.get(key::APPS_DIR) == Some(value::UNSAFE) {
        out.push(Problem::new(ProblemKind::Apps, server, "", "/etc/stix/apps.d is unsafe; no app health read"));
    }
    for app in v.apps().into_iter().filter(|a| a.state == AppState::Problem) {
        for record in app.records {
            out.push(Problem::new(ProblemKind::App, server, format!("{}{APP_SUBJECT_SEP}{record}", app.name), record));
        }
    }
    out
}

fn banned(v: &Vitals) -> Option<u64> {
    v.get(key::FAIL2BAN)?.strip_prefix(value::BANNED_PREFIX)?.parse().ok()
}

/// How far back a value must have stayed over its limit: two 10-minute cron gaps, less a
/// minute of slack each.
const PROLONGED_SECS: i64 = 18 * 60;

/// CPU, MEM and GPU: over their limit now and in every earlier sample back to the first one
/// at least [`PROLONGED_SECS`] old. Under cron that is the two previous samples.
fn prolonged(server: &str, v: &Vitals) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut over = |kind, detail: &dyn Fn(&str) -> String| {
        if let Some(now) = three_over(v, kind) {
            out.push(Problem::new(kind, server, "", detail(now)));
        }
    };
    // Without a word about how long: the log and the dashboard say since when.
    let nproc = cores(v).unwrap_or_default() as u64;
    let s = if nproc == 1 { "" } else { "s" };
    over(ProblemKind::Cpu, &|load| format!("load {load} on {nproc} core{s}"));
    over(ProblemKind::Mem, &|mem| format!("memory {mem}% used"));
    over(ProblemKind::Gpu, &|gpu| format!("GPU {gpu}% busy"));
    out
}

/// The current value that `kind` watches, if it has been over its limit for long enough.
///
/// Judged by the samples' own times, never by how many there are: the collector run by hand
/// three times in a minute is one moment, not 20 minutes. Every sample from now back to
/// the first one at least [`PROLONGED_SECS`] older must be over the limit; a file whose
/// history doesn't reach that far, or has a time that can't be read, raises nothing.
fn three_over(v: &Vitals, kind: ProblemKind) -> Option<&str> {
    let now = v.get(limit(v, kind)?.0)?;
    if shows(v, 0, kind, "") != Some(true) {
        return None;
    }
    let taken = crate::clock::parse_utc_iso(v.get(key::TIMESTAMP)?)?;
    for n in 1..=v.history_count() {
        if shows(v, n, kind, "") != Some(true) {
            return None;
        }
        let then = crate::clock::parse_utc_iso(v.history(n, key::TIMESTAMP)?)?;
        if taken - then >= PROLONGED_SECS {
            return Some(now);
        }
    }
    None
}

/// What `stix status` prints: the problems, then how many there are and how many servers
/// have a file on the hub, so a missing server is noticed. `servers` is `None` when the hub
/// could not be read: nothing was counted.
pub fn report(problems: &[Problem], servers: Option<usize>) -> String {
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    match servers {
        Some(n) if problems.is_empty() => format!("no problems ({})\n", count(n, "server")),
        Some(n) => {
            format!("{}{} ({})\n", format_problems(problems), count(problems.len(), "problem"), count(n, "server"))
        }
        None => format_problems(problems),
    }
}

/// The Problems list as text: one line per problem, columns aligned.
pub fn format_problems(problems: &[Problem]) -> String {
    let w_label = problems.iter().map(|p| p.label().len()).max().unwrap_or(0);
    let w_server = problems.iter().map(|p| p.server.len()).max().unwrap_or(0);
    problems.iter().map(|p| format!("{:<w_label$}  {:<w_server$}  {}\n", p.label(), p.server, p.detail)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const MIN: Duration = Duration::from_secs(60);

    fn fixture(name: &str) -> Vitals {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        Vitals::parse(&fs::read_to_string(p).unwrap()).unwrap()
    }

    /// A real fixture with some lines replaced, for rules no fixture shows.
    fn edited(name: &str, edits: &[(&str, &str)]) -> Vitals {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        let mut text = fs::read_to_string(p).unwrap();
        for (k, v) in edits {
            let prefix = format!("{k}=");
            let line = text.lines().find(|l| l.starts_with(&prefix)).map(str::to_string);
            match line {
                Some(old) => text = text.replacen(&format!("{old}\n"), &format!("{k}={v}\n"), 1),
                None => text = text.replacen("history_count=", &format!("{k}={v}\nhistory_count="), 1),
            }
        }
        Vitals::parse(&text).unwrap()
    }

    fn fresh<'a>(name: &'a str, v: &'a Vitals) -> ServerView<'a> {
        ServerView { name, vitals: Some(v), age: 3 * MIN, future: None, unreadable: None, skew: None, duplicate: None }
    }

    const HUB: HubView<'static> = HubView { address: "10.77.0.1", error: None };

    fn kinds(p: &[Problem]) -> Vec<ProblemKind> {
        p.iter().map(|x| x.kind).collect()
    }

    #[test]
    fn state_boundaries() {
        assert_eq!(state_for_age(14 * MIN), State::Fresh);
        assert_eq!(state_for_age(15 * MIN), State::Stale);
        assert_eq!(state_for_age(35 * MIN), State::Stale);
        assert_eq!(state_for_age(35 * MIN + Duration::from_secs(1)), State::Offline);
    }

    #[test]
    fn healthy_and_unknown_fixtures_have_no_problems() {
        for name in ["healthy-resolute.vitals", "healthy-f2b-resolute.vitals", "first-run.vitals", "unknowns.vitals"] {
            let v = fixture(name);
            assert!(judge(HUB, &[fresh("a", &v)]).is_empty(), "{name}");
        }
    }

    #[test]
    fn failed_unit_fixture_gives_unit() {
        let v = fixture("failed-unit.vitals");
        let p = judge(HUB, &[fresh("test-a", &v)]);
        assert_eq!(kinds(&p), vec![ProblemKind::Unit]);
        assert_eq!(p[0].subject, "stix-fail.service");
        assert_eq!(p[0].to_string(), "UNIT  test-a  stix-fail.service failed");
    }

    #[test]
    fn stale_keeps_content_offline_replaces_it() {
        let v = fixture("failed-unit.vitals");
        let stale = ServerView { age: 20 * MIN, ..fresh("a", &v) };
        assert_eq!(kinds(&judge(HUB, &[stale])), vec![ProblemKind::Stale, ProblemKind::Unit]);
        let offline = ServerView { age: 47 * MIN, ..fresh("a", &v) };
        let p = judge(HUB, &[offline]);
        assert_eq!(kinds(&p), vec![ProblemKind::Offline]);
        assert_eq!(p[0].detail, "no vitals for 47 min");
    }

    #[test]
    fn a_file_dated_in_the_future_is_stale_with_one_clock_line() {
        let v = fixture("failed-unit.vitals");
        let future = |ahead, seen_for| Some(Future { ahead, seen_for });
        let s = ServerView { future: future(12 * MIN, 35 * MIN), skew: Some(-12 * 60), ..fresh("a", &v) };
        let p = judge(HUB, std::slice::from_ref(&s));
        let shown: Vec<_> = p.iter().map(ToString::to_string).collect();
        assert_eq!(shown, ["UNIT  a  stix-fail.service failed", "CLOCK  a  file dated 12 min in the future"]);
        assert_eq!(state(s.age, s.future), State::Stale);
        let year = ServerView { future: future(525_599 * MIN, Duration::ZERO), ..fresh("a", &v) };
        assert!(judge(HUB, &[year])[1].to_string().ends_with("file dated 364 days in the future"));
        let silent = ServerView { future: future(12 * MIN, 36 * MIN), ..fresh("a", &v) };
        let shown: Vec<_> = judge(HUB, &[silent]).iter().map(ToString::to_string).collect();
        assert_eq!(shown, ["OFFLINE  a  no vitals for 36 min", "CLOCK  a  file dated 12 min in the future"]);
        assert!(!in_future(5 * MIN), "up to 5 minutes is what clocks do");
    }

    #[test]
    fn hub_unreachable_shows_only_hub_and_last_shown() {
        let v = fixture("failed-unit.vitals");
        let hub = HubView {
            address: "10.77.0.1",
            error: Some("unreachable: ssh: connect to host 10.77.0.1 port 22: Connection timed out"),
        };
        let old = ServerView { age: 120 * MIN, ..fresh("a", &v) };
        // The cached file (with a failed unit, two hours old) is not judged at all.
        let p = judge(hub, &[old]);
        assert_eq!(kinds(&p), vec![ProblemKind::Hub]);
        assert_eq!(
            p[0].to_string(),
            "HUB  10.77.0.1  unreachable: ssh: connect to host 10.77.0.1 port 22: Connection timed out"
        );
        let last = vec![
            Problem::new(ProblemKind::Offline, "a", "", "no vitals for 40 min"),
            Problem::new(ProblemKind::Hub, "10.77.0.1", "", "older hub line"),
        ];
        let shown = with_last_shown(p, last);
        assert_eq!(kinds(&shown), vec![ProblemKind::Hub, ProblemKind::Offline]);
        assert_eq!(shown[0].detail, "unreachable: ssh: connect to host 10.77.0.1 port 22: Connection timed out");
    }

    #[test]
    fn app_records_keep_the_apps_order() {
        let v = edited(
            "healthy-resolute.vitals",
            &[("app_demo", "problem"), ("app_demo_problems", "serve not accepting commits|drive EXAMPLE0001 failing")],
        );
        let p = judge(HUB, &[fresh("a", &v)]);
        let details: Vec<&str> = p.iter().map(|x| x.detail.as_str()).collect();
        assert_eq!(details, vec!["serve not accepting commits", "drive EXAMPLE0001 failing"]);
    }

    #[test]
    fn unreadable_is_reported_with_last_good_content() {
        let v = fixture("healthy-resolute.vitals");
        let s = ServerView { unreadable: Some("last line is not end=1 (incomplete upload)"), ..fresh("a", &v) };
        assert_eq!(kinds(&judge(HUB, &[s])), vec![ProblemKind::Unreadable]);
        let none = ServerView { name: "b", vitals: None, age: 2 * MIN, unreadable: Some("bad"), ..fresh("b", &v) };
        assert_eq!(kinds(&judge(HUB, &[none])), vec![ProblemKind::Unreadable]);
    }

    #[test]
    fn value_rules() {
        let v = edited(
            "healthy-resolute.vitals",
            &[
                ("zfs", "not_healthy"),
                ("smart", "warning"),
                ("failed_logins", "5"),
                ("fail2ban", "banned 3"),
                ("failed_units", "a.service b.service"),
            ],
        );
        let p = content_problems("s", &v);
        assert_eq!(
            kinds(&p),
            vec![
                ProblemKind::Zfs,
                ProblemKind::Smart,
                ProblemKind::Unit,
                ProblemKind::Unit,
                ProblemKind::Logins,
                ProblemKind::Fail2ban
            ]
        );
        let below = edited(
            "healthy-resolute.vitals",
            &[("failed_logins", "4"), ("fail2ban", "banned 0"), ("failed_units", "unknown")],
        );
        assert!(content_problems("s", &below).is_empty());
    }

    #[test]
    fn a_hung_check_is_a_problem_of_its_own() {
        let v = fixture("hung-zpool.vitals");
        let p = judge(HUB, &[fresh("a", &v)]);
        assert_eq!(p.iter().map(ToString::to_string).collect::<Vec<_>>(), ["CHECK  a  zpool did not answer in 20 s"]);
        assert_eq!(p[0].identity(), (ProblemKind::Check, "a", "zpool"));
        let offline = ServerView { age: 47 * MIN, ..fresh("a", &v) };
        assert_eq!(kinds(&judge(HUB, &[offline])), [ProblemKind::Offline]);
        // Beside a warning from a drive that did answer.
        let both = edited("healthy-resolute.vitals", &[("smart", "warning"), ("probes_hung", "smartctl")]);
        assert_eq!(kinds(&content_problems("a", &both)), [ProblemKind::Smart, ProblemKind::Check]);
    }

    /// A name the collector doesn't write is shown as it is, but a file can't flood the list.
    #[test]
    fn hung_checks_are_capped() {
        let long = "x".repeat(200);
        let many = (0..40).map(|i| format!("t{i}")).collect::<Vec<_>>().join(" ");
        let names = |value: &str| -> Vec<String> {
            let v = edited("healthy-resolute.vitals", &[("probes_hung", value)]);
            content_problems("a", &v).into_iter().map(|p| p.subject).collect()
        };
        assert_eq!(names("zpool new-tool zpool"), ["zpool", "new-tool"]);
        assert_eq!(names(&long)[0].len(), 120);
        assert_eq!(names(&many).len(), 16);
        assert!(names("").is_empty());
    }

    #[test]
    fn prolonged_needs_three_samples_over() {
        // The fixture's samples are seconds apart; give them cron's 10-minute spacing.
        let cron = [
            ("timestamp", "2026-12-19T10:20:00Z"),
            ("history_1_timestamp", "2026-12-19T10:10:00Z"),
            ("history_2_timestamp", "2026-12-19T10:00:00Z"),
        ];
        let spaced = |edits: &[(&'static str, &'static str)]| {
            let all: Vec<_> = cron.iter().chain(edits.iter()).copied().collect();
            edited("healthy-resolute.vitals", &all)
        };
        // nproc=1 in the fixture, so CPU needs load > 2 now and in history 1 and 2.
        let all = [("load", "2.5"), ("history_1_load", "2.1"), ("history_2_load", "3.0")];
        let says = |edits: &[(&'static str, &'static str)]| {
            content_problems("s", &spaced(edits)).iter().map(ToString::to_string).collect::<Vec<_>>()
        };
        assert_eq!(says(&all), ["CPU  s  load 2.5 on 1 core"]);
        let two = [("nproc", "2"), ("load", "4.03"), ("history_1_load", "4.1"), ("history_2_load", "4.2")];
        assert_eq!(says(&two), ["CPU  s  load 4.03 on 2 cores"]);
        let dip = [("load", "2.5"), ("history_1_load", "1.9"), ("history_2_load", "3.0")];
        assert!(content_problems("s", &spaced(&dip)).is_empty());
        let mem = [("mem_used_pct", "95"), ("history_1_mem_used_pct", "91"), ("history_2_mem_used_pct", "99")];
        assert_eq!(says(&mem), ["MEM  s  memory 95% used"]);
        let gpu = [("gpu_util", "85"), ("history_1_gpu_util", "81"), ("history_2_gpu_util", "90")];
        assert_eq!(says(&gpu), ["GPU  s  GPU 85% busy"]);
        // Three runs within a minute are one moment, not 20 minutes (0.1.3 testbed finding).
        let quick = [
            ("load", "2.5"),
            ("timestamp", "2026-12-19T10:20:40Z"),
            ("history_1_load", "2.1"),
            ("history_1_timestamp", "2026-12-19T10:20:20Z"),
            ("history_2_load", "3.0"),
            ("history_2_timestamp", "2026-12-19T10:20:00Z"),
            ("history_3_load", "0.1"),
            ("history_3_timestamp", "2026-12-19T10:10:00Z"),
        ];
        assert!(content_problems("s", &edited("healthy-resolute.vitals", &quick)).is_empty());
        // The same quick runs on top of a real spike still count: 10:00 to 10:20:40 is over.
        let real =
            [("history_3_load", "2.2"), ("history_4_load", "2.2"), ("history_4_timestamp", "2026-12-19T10:00:00Z")];
        let both: Vec<_> = quick.iter().chain(real.iter()).copied().collect();
        assert_eq!(kinds(&content_problems("s", &edited("healthy-resolute.vitals", &both))), vec![ProblemKind::Cpu]);
        // A first run has no history, so nothing can be prolonged.
        let first = edited("first-run.vitals", &[("load", "9"), ("mem_used_pct", "99")]);
        assert!(content_problems("s", &first).is_empty());
    }

    #[test]
    fn a_home_disk_of_its_own_has_its_own_line() {
        let shown = |root, home| {
            let v = edited("separate-home.vitals", &[("root_pct", root), ("home_pct", home)]);
            content_problems("s", &v).iter().map(ToString::to_string).collect::<Vec<_>>()
        };
        assert!(content_problems("s", &fixture("separate-home.vitals")).is_empty());
        assert_eq!(shown("16", "93"), ["DISK  s  home disk 93% full"]);
        assert_eq!(shown("90", "90"), ["DISK  s  root disk 90% full", "DISK  s  home disk 90% full"]);
        for home in ["89", "unknown", ""] {
            assert!(shown("16", home).is_empty(), "{home}");
        }
        let v = edited("separate-home.vitals", &[("root_pct", "95"), ("home_pct", "95")]);
        let p = content_problems("s", &v);
        assert_eq!((p[0].subject.as_str(), p[1].subject.as_str()), ("", "home"), "two problems in the log");
    }

    #[test]
    fn app_and_apps_rules() {
        let v = edited(
            "healthy-resolute.vitals",
            &[
                ("app_magvault", "problem"),
                ("app_magvault_problems", "serve down|zmag-02 drive EXAMPLE0001 failing"),
                ("app_resolve_sync", "unknown"),
                ("app_resolve_sync_problems", "unknown format"),
                ("apps_dir", "unsafe"),
            ],
        );
        let p = content_problems("serval", &v);
        assert_eq!(kinds(&p), vec![ProblemKind::Apps, ProblemKind::App, ProblemKind::App]);
        assert_eq!(p[2].to_string(), "MAGVAULT  serval  zmag-02 drive EXAMPLE0001 failing");
        assert_eq!(p[1].subject, "magvault|serve down");
        let ok = edited("healthy-resolute.vitals", &[("app_magvault", "ok"), ("app_magvault_problems", "none")]);
        assert!(content_problems("serval", &ok).is_empty());
    }

    #[test]
    fn a_flooding_file_is_bounded() {
        let units: Vec<String> = (0..300).map(|i| format!("u{i}")).collect();
        let records: Vec<String> = (0..10).map(|i| format!("r{i} {}", "x".repeat(150))).collect();
        let mut edits: Vec<(String, String)> = vec![("failed_units".into(), units.join(" "))];
        for a in 0..30 {
            edits.push((format!("app_a{a}"), "problem".into()));
            edits.push((format!("app_a{a}_problems"), records.join("|")));
        }
        let refs: Vec<(&str, &str)> = edits.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let v = edited("healthy-resolute.vitals", &refs);
        let p = content_problems("s", &v);
        let units = p.iter().filter(|x| x.kind == ProblemKind::Unit).count();
        let apps = p.iter().filter(|x| x.kind == ProblemKind::App).count();
        assert_eq!(units, MAX_UNITS + 1, "20 units and one 'and 280 more' line");
        assert!(p.iter().any(|x| x.detail == "and 280 more failed units"));
        assert_eq!(apps, crate::vitals::MAX_APPS * crate::vitals::MAX_RECORDS);
        assert!(p.iter().all(|x| x.detail.chars().count() <= crate::vitals::MAX_RECORD_CHARS.max(40)));
    }

    #[test]
    fn disk_and_clock() {
        let full = edited("healthy-resolute.vitals", &[("root_pct", "93")]);
        let p = content_problems("s", &full);
        assert_eq!(p[0].to_string(), "DISK  s  root disk 93% full");
        assert!(content_problems("s", &edited("healthy-resolute.vitals", &[("root_pct", "89")])).is_empty());
        assert!(content_problems("s", &edited("healthy-resolute.vitals", &[("root_pct", "unknown")])).is_empty());
        let v = fixture("healthy-resolute.vitals");
        let ahead = ServerView { skew: Some(7 * 60 + 5), ..fresh("s", &v) };
        assert_eq!(judge(HUB, &[ahead])[0].to_string(), "CLOCK  s  clock 7 min ahead of the hub's");
        let behind = ServerView { skew: Some(-20 * 60), ..fresh("s", &v) };
        assert_eq!(judge(HUB, &[behind])[0].detail, "clock 20 min behind the hub's");
        let ok = ServerView { skew: Some(-4 * 60), ..fresh("s", &v) };
        assert!(judge(HUB, &[ok]).is_empty(), "collection takes a minute or two");
        let dup = ServerView { duplicate: Some("two machines report as s"), ..fresh("s", &v) };
        assert_eq!(kinds(&judge(HUB, &[dup])), vec![ProblemKind::Duplicate]);
    }

    #[test]
    fn identity_ignores_changing_numbers() {
        let a = Problem::new(ProblemKind::Cpu, "s", "", "load 2.5 on 1 core");
        let b = Problem::new(ProblemKind::Cpu, "s", "", "load 3.1 on 1 core");
        assert_eq!(a.identity(), b.identity());
    }

    #[test]
    fn kinds_round_trip_by_name() {
        for k in ALL_KINDS {
            assert_eq!(ProblemKind::from_name(k.as_str()), Some(*k));
        }
        assert!(ALL_KINDS.windows(2).all(|w| w[0] < w[1]), "declared in display order");
        assert_eq!(ProblemKind::from_name("NOPE"), None);
    }

    #[test]
    fn report_ends_with_the_counts() {
        let unit = Problem::new(ProblemKind::Unit, "a", "x.service", "x.service failed");
        let disk = Problem::new(ProblemKind::Disk, "b", "", "root disk 93% full");
        let hub = Problem::new(ProblemKind::Hub, "10.77.0.1", "", "unreachable: x");
        assert_eq!(
            report(&[disk.clone(), unit.clone()], Some(3)),
            "DISK  b  root disk 93% full\nUNIT  a  x.service failed\n2 problems (3 servers)\n"
        );
        assert_eq!(report(std::slice::from_ref(&unit), Some(1)), "UNIT  a  x.service failed\n1 problem (1 server)\n");
        assert_eq!(report(&[hub, unit], None), "HUB   10.77.0.1  unreachable: x\nUNIT  a          x.service failed\n");
        for (n, want) in [(0, "0 servers"), (1, "1 server"), (2, "2 servers")] {
            assert_eq!(report(&[], Some(n)), format!("no problems ({want})\n"));
        }
    }

    #[test]
    fn format_aligns_columns() {
        let p = vec![
            Problem::new(ProblemKind::Hub, "10.77.0.1", "", "unreachable: x"),
            Problem::new(ProblemKind::App, "serval", "magvault|drive failing", "drive failing"),
        ];
        assert_eq!(format_problems(&p), "HUB       10.77.0.1  unreachable: x\nMAGVAULT  serval     drive failing\n");
    }
}
