//! Judging the fleet: fresh, stale or offline, and every problem rule
//! (docs/PLAN.md, "State and problem rules" and "How problems combine").
//!
//! Pure functions over parsed files and their ages, so every rule is tested
//! without a hub or a terminal.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::clock::{self, Local};
use crate::listing::A_FOLDER;
use crate::vitals::Vitals;

mod held;
mod problem;
mod rules;

pub use problem::{is_serious, Problem, ProblemKind, DRIVE_GONE, DRIVE_UNSURE, DRIVE_WARNS};
#[cfg(test)]
pub use rules::MAX_UNITS;
pub use rules::{content_problems, shows, HOME_DISK};

/// Under this age a file is fresh.
pub const FRESH_UNDER: Duration = Duration::from_secs(15 * 60);
/// Over this age a file is offline; between the two it is stale.
pub const OFFLINE_OVER: Duration = Duration::from_secs(35 * 60);
/// CLOCK when a server's clock is further than this from the hub's. The collector
/// takes a minute or two to finish and deliver, so smaller gaps are normal.
pub const CLOCK_OFF_OVER: i64 = 5 * 60;

/// How the CLOCK line starts that is listed beside OFFLINE.
const FROM_THE_FUTURE: &str = "file dated";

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
            let detail = format!("{FROM_THE_FUTURE} {} in the future", clock::span(f.ahead.as_secs() / 60));
            out.push(Problem::new(ProblemKind::Clock, s.name, "", detail));
        }
        match state(s.age, s.future) {
            State::Offline => {
                let mut detail = format!("no vitals for {}", clock::span(minutes));
                // Nothing that is done on the server helps then.
                if s.unreadable == Some(A_FOLDER) {
                    detail.push_str("; on the hub its name is a folder, move it away there");
                }
                out.push(Problem::new(ProblemKind::Offline, s.name, "", detail));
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

/// What is open besides the problems that [`judge`] raises.
#[derive(Debug, Default)]
pub struct StillOpen {
    /// Nothing newer is known about these: they are listed, and count.
    pub listed: Vec<Problem>,
    /// Those of a server that is offline: its OFFLINE line stands for them. They only stay open in the log.
    pub silent: Vec<Problem>,
}

/// What is still open of these servers besides what was `raised`. `open` are the problems that the log has.
pub fn still_open(servers: &[ServerView<'_>], raised: &[Problem], open: &[Problem]) -> StillOpen {
    let new = |p: &Problem| raised.iter().all(|r| r.identity() != p.identity());
    let mut out = StillOpen::default();
    for s in servers {
        if state(s.age, s.future) == State::Offline {
            out.silent.extend(open.iter().filter(|p| p.server == s.name && offline_hides(p) && new(p)).cloned());
        } else if let Some(v) = s.vitals {
            out.listed.extend(held::held(s.name, v, open).into_iter().filter(new));
        } else {
            // None of its files could be read, so nothing is known about what they hold.
            let kept = |p: &&Problem| {
                p.server == s.name && offline_hides(p) && !p.detail.starts_with(FROM_THE_FUTURE) && new(p)
            };
            out.listed.extend(open.iter().filter(kept).cloned());
        }
    }
    out
}

/// Whether a problem of a server is one that its OFFLINE line stands for. Not CLOCK about a client, which can
/// have a server's name. STALE is over: the server went on to be offline.
pub fn offline_hides(p: &Problem) -> bool {
    use ProblemKind::{Clock, Hub, Missing, Offline, Paused, Stale};
    !matches!(p.kind, Hub | Offline | Missing | Stale | Paused) && (p.kind != Clock || p.subject.is_empty())
}

/// The problems that the log has open, in those that were listed and those of offline servers that weren't.
/// `ahead` tells whether a server's file is one from the future: that is said beside OFFLINE too.
pub fn as_last_listed(open: Vec<Problem>, ahead: impl Fn(&str) -> bool) -> StillOpen {
    let offline: BTreeSet<String> =
        open.iter().filter(|p| p.kind == ProblemKind::Offline || p.kind.is_note()).map(|p| p.server.clone()).collect();
    let (silent, listed) = open.into_iter().partition(|p| {
        p.kind.is_note()
            || offline.contains(&p.server) && offline_hides(p) && !(p.kind == ProblemKind::Clock && ahead(&p.server))
    });
    StillOpen { listed, silent }
}

/// Gives problems shown last time the "reading unknown since" that they had: the log doesn't keep it, and the
/// `file` of a server is still the one that they were judged from.
pub fn mark_unknown<'a>(shown: &mut [Problem], file: impl Fn(&str) -> Option<&'a Vitals>) {
    let servers: BTreeSet<String> = shown.iter().map(|p| p.server.clone()).collect();
    for (name, v) in servers.iter().filter_map(|name| Some((name, file(name)?))) {
        for held in held::held(name, v, shown) {
            for p in shown.iter_mut().filter(|p| p.identity() == held.identity()) {
                p.unknown = held.unknown;
            }
        }
    }
}

/// The servers in `expect` that have no file on the hub, by the hub's own `listing`.
pub fn missing(expect: &BTreeSet<String>, listing: &BTreeSet<String>) -> Vec<Problem> {
    expect.difference(listing).map(|n| Problem::new(ProblemKind::Missing, n, "", "no file on the hub")).collect()
}

/// The list for an unreachable hub: the HUB line from [`judge`] plus the
/// problems shown last time, unchanged. Re-judging cached files would log
/// changes that never happened.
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
/// on every screen and in `stix status`. The log is written before this, in its own order.
pub fn serious_first(p: &mut [Problem]) {
    p.sort_by_key(|p| !p.is_serious());
}

/// What `stix status` prints: the problems, then how many there are and how many servers
/// have a file on the hub, so a missing server is noticed. `machines` says the latter, and is `None`
/// when the hub could not be read: nothing was counted.
pub fn report(problems: &[Problem], machines: Option<&str>, local: Local, now: i64) -> String {
    let lines = format_problems(problems, local, now);
    match machines {
        Some(counted) if problems.is_empty() => format!("no problems ({counted})\n"),
        Some(counted) => {
            format!("{lines}{} ({counted})\n", count(problems.len(), "problem"))
        }
        None => lines,
    }
}

/// [`report`] about the servers: `listed` are the names with a file on the hub, and `paused` those that are switched
/// off, which are counted apart.
pub fn report_servers(
    problems: &[Problem],
    listed: Option<&BTreeSet<String>>,
    paused: &[(&str, i64)],
    local: Local,
    now: i64,
) -> String {
    let off = |name: &String| paused.iter().any(|(p, _)| p == name);
    let on = listed.map(|names| names.iter().filter(|n| !off(n)).count());
    if on == Some(0) && problems.is_empty() && !paused.is_empty() {
        return format!("no servers reporting, {} paused\n{}", paused.len(), paused_line(paused, local));
    }
    let counted = on.map(|n| count(n, "server"));
    let mut text = report(problems, counted.as_deref(), local, now);
    if counted.is_some() && !paused.is_empty() {
        text.truncate(text.trim_end().len());
        text += &format!(", {} paused\n", paused.len());
    }
    text + &paused_line(paused, local)
}

/// The line of `stix status` about the servers that are switched off on purpose, each with when it was paused.
fn paused_line(paused: &[(&str, i64)], local: Local) -> String {
    let names: Vec<String> = paused.iter().map(|(name, t)| format!("{name} (since {})", local.day(*t))).collect();
    if names.is_empty() {
        String::new()
    } else {
        format!("paused: {}\n", names.join(", "))
    }
}

/// "1 server", "2 servers".
pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// The Problems list as text: one line per problem, columns aligned.
pub fn format_problems(problems: &[Problem], local: Local, now: i64) -> String {
    let w_label = problems.iter().map(|p| p.label().len()).max().unwrap_or(0);
    let w_server = problems.iter().map(|p| p.server.len()).max().unwrap_or(0);
    let line = |p: &Problem| format!("{:<w_label$}  {:<w_server$}  {}\n", p.label(), p.server, p.text(local, now));
    problems.iter().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::problem::ALL_KINDS;
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const UTC: Local = Local { offset: 0 };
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

    const HUB: HubView<'static> = HubView { address: "10.0.0.1", error: None };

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
        let broken = ServerView { age: 47 * MIN, unreadable: Some("bad"), ..fresh("a", &v) };
        assert_eq!(judge(HUB, &[broken])[0].detail, "no vitals for 47 min");
        let folder = ServerView { age: 47 * MIN, unreadable: Some(A_FOLDER), ..fresh("a", &v) };
        let p = judge(HUB, &[folder]);
        assert_eq!(kinds(&p), vec![ProblemKind::Offline]);
        assert_eq!(p[0].detail, "no vitals for 47 min; on the hub its name is a folder, move it away there");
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
            address: "10.0.0.1",
            error: Some("unreachable: ssh: connect to host 10.0.0.1 port 22: Connection timed out"),
        };
        let old = ServerView { age: 120 * MIN, ..fresh("a", &v) };
        // The cached file (with a failed unit, two hours old) is not judged at all.
        let p = judge(hub, &[old]);
        assert_eq!(kinds(&p), vec![ProblemKind::Hub]);
        assert_eq!(
            p[0].to_string(),
            "HUB  10.0.0.1  unreachable: ssh: connect to host 10.0.0.1 port 22: Connection timed out"
        );
        let last = vec![
            Problem::new(ProblemKind::Offline, "a", "", "no vitals for 40 min"),
            Problem::new(ProblemKind::Hub, "10.0.0.1", "", "older hub line"),
        ];
        let shown = with_last_shown(p, last);
        assert_eq!(kinds(&shown), vec![ProblemKind::Hub, ProblemKind::Offline]);
        assert_eq!(shown[0].detail, "unreachable: ssh: connect to host 10.0.0.1 port 22: Connection timed out");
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

    /// A drive that only warns stands with the warnings, also from what the log says; one that fails doesn't.
    #[test]
    fn a_drive_that_warns_is_a_warning() {
        let warns = |words| edited("healthy-resolute.vitals", &[("smart", "warning"), ("smart_warning", words)]);
        let (hot, bare) = (warns("specified temperature exceeded"), warns("<b>"));
        let fails = edited("healthy-resolute.vitals", &[("smart", "warning"), ("root_pct", "95")]);
        let mut p = judge(HUB, &[fresh("a", &hot), fresh("b", &bare), fresh("c", &fails)]);
        serious_first(&mut p);
        let want = [
            "SMART  c  a drive reports a SMART failure",
            "DISK  c  root disk 95% full",
            "SMART  a  a drive reports a warning: specified temperature exceeded",
            "SMART  b  a drive reports a warning",
        ];
        assert_eq!(p.iter().map(ToString::to_string).collect::<Vec<_>>(), want);
        assert_eq!(p.iter().map(Problem::is_serious).collect::<Vec<_>>(), [true, true, false, false]);
        assert_eq!(p[0].identity(), (ProblemKind::Smart, "c", ""));
        assert_eq!(p[2].identity(), (ProblemKind::Smart, "a", ""), "one problem, whatever its level");
        let gone = edited("healthy-resolute.vitals", &[("smart", "warning"), ("smart_last_seen", "2026-12-14")]);
        let p = judge(HUB, &[fresh("a", &gone)]);
        assert_eq!(
            p.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["SMART  a  a drive that was failing is gone"]
        );
        assert!(!p[0].is_serious() && p[0].identity() == (ProblemKind::Smart, "a", ""));
        let unsure = |word| edited("healthy-resolute.vitals", &[("smart", "warning"), ("smart_unsure", word)]);
        let p = judge(HUB, &[fresh("a", &unsure("failing")), fresh("b", &unsure("maybe"))]);
        assert_eq!(
            p.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["SMART  a  a drive reports a SMART failure", "SMART  b  a listed drive may be failing"]
        );
        assert_eq!(p.iter().map(Problem::is_serious).collect::<Vec<_>>(), [true, false]);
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
        // Three runs within a minute are one moment, not 20 minutes.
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
                ("app_magvault_problems", "serve down|pool-02 drive EXAMPLE0001 failing"),
                ("app_resolve_sync", "unknown"),
                ("app_resolve_sync_problems", "unknown format"),
                ("apps_dir", "unsafe"),
            ],
        );
        let p = content_problems("store01", &v);
        assert_eq!(kinds(&p), vec![ProblemKind::Apps, ProblemKind::App, ProblemKind::App]);
        assert_eq!(p[2].to_string(), "MAGVAULT  store01  pool-02 drive EXAMPLE0001 failing");
        assert_eq!(p[1].subject, "magvault|serve down");
        let ok = edited("healthy-resolute.vitals", &[("app_magvault", "ok"), ("app_magvault_problems", "none")]);
        assert!(content_problems("store01", &ok).is_empty());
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
        let hub = Problem::new(ProblemKind::Hub, "10.0.0.1", "", "unreachable: x");
        assert_eq!(
            report(&[disk.clone(), unit.clone()], Some("3 servers"), UTC, 0),
            "DISK  b  root disk 93% full\nUNIT  a  x.service failed\n2 problems (3 servers)\n"
        );
        assert_eq!(
            report(std::slice::from_ref(&unit), Some("1 server"), UTC, 0),
            "UNIT  a  x.service failed\n1 problem (1 server)\n"
        );
        assert_eq!(
            report(&[hub, unit.clone()], None, UTC, 0),
            "HUB   10.0.0.1  unreachable: x\nUNIT  a         x.service failed\n"
        );
        for (n, want) in [(0, "0 servers"), (1, "1 server"), (2, "2 servers")] {
            assert_eq!(report(&[], Some(&count(n, "server")), UTC, 0), format!("no problems ({want})\n"));
        }
        // Those that are paused are counted apart, with a file on the hub or without.
        let listed: BTreeSet<String> = ["a", "b", "c"].map(String::from).into();
        let off = [("b", 0), ("new", 86_400)];
        let paused = "paused: b (since 1 Jan 1970), new (since 2 Jan 1970)\n";
        let says = |p: &[Problem], listed| report_servers(p, listed, &off, UTC, 0);
        assert_eq!(says(&[], Some(&listed)), format!("no problems (2 servers), 2 paused\n{paused}"));
        let one = says(std::slice::from_ref(&unit), Some(&listed));
        assert!(one.ends_with(&format!("\n1 problem (2 servers), 2 paused\n{paused}")), "{one}");
        let away = says(std::slice::from_ref(&unit), None);
        assert!(!away.contains("servers)") && away.ends_with(paused), "the hub away: {away}");
        assert_eq!(report_servers(&[], Some(&listed), &[], UTC, 0), "no problems (3 servers)\n");
        let all = [("a", 0), ("b", 0), ("c", 0)];
        let said = report_servers(&[], Some(&listed), &all, UTC, 0);
        assert!(said.starts_with("no servers reporting, 3 paused\npaused: a (since "), "{said}");
        let said = report_servers(std::slice::from_ref(&unit), Some(&listed), &all, UTC, 0);
        assert!(said.contains("\n1 problem (0 servers), 3 paused\n"), "{said}");
        // 14:20 on a day, and the same time on the next.
        let since = |or_earlier| Some(crate::since::Since { at: 1_797_603_600, or_earlier });
        let says = |unknown, now| report(&[Problem { unknown, ..unit.clone() }], None, UTC, now);
        let day = 24 * 3600;
        let known = "UNIT  a  x.service failed; reading unknown since";
        assert_eq!(says(since(false), 1_797_603_660), format!("{known} 14:20\n"));
        assert_eq!(says(since(true), 1_797_603_660), format!("{known} <14:20\n"));
        assert_eq!(says(since(false), 1_797_603_600 + day), format!("{known} 18 Dec\n"));
        assert_eq!(says(since(true), 1_797_603_600 + day), format!("{known} before 18 Dec\n"));
    }

    #[test]
    fn format_aligns_columns() {
        let p = vec![
            Problem::new(ProblemKind::Hub, "10.0.0.1", "", "unreachable: x"),
            Problem::new(ProblemKind::App, "store01", "magvault|drive failing", "drive failing"),
        ];
        assert_eq!(
            format_problems(&p, UTC, 0),
            "HUB       10.0.0.1  unreachable: x\nMAGVAULT  store01   drive failing\n"
        );
    }
}
