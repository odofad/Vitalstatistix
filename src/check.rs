//! One check: fetch from the hub, judge, record changes in the problem log.
//!
//! `stix status` and the dashboard both use this, so they always agree
//! (docs/PLAN.md, "How problems combine").

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::clock::{self, HubTime};
use crate::desktops::Rest;
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::fetch::{self, Cached, Config, Fetched, Paths};
use crate::problemlog;
use crate::setup;
use crate::side::Side;
use crate::since::{self, Starts};
use crate::status::{self, Problem, ProblemKind};
use crate::vitals::{key, Vitals};

/// The subject of the line about this client's own clock, apart from a server's CLOCK.
const CLIENT: &str = "client";

/// A server that is switched off on purpose, or is about to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pause {
    /// When it was set, by this client's clock, in epoch seconds.
    pub since: i64,
    /// Whether the server is silent by now. Until then it is judged as ever.
    pub off: bool,
    /// When something last came from it, by this client's clock, if this check could tell: it falls silent some
    /// time after that.
    pub heard: Option<i64>,
}

impl Pause {
    /// Whether the server is off at `now`, which can be later than the check.
    pub fn is_off(&self, now: i64) -> bool {
        self.off || self.heard.is_some_and(|heard| now.saturating_sub(heard) >= QUIET)
    }
}

/// After so many seconds without a report a server is no longer fresh.
const QUIET: i64 = status::FRESH_UNDER.as_secs().cast_signed();

/// The result of one check.
#[derive(Debug, Clone)]
pub struct Check {
    pub fetched: Fetched,
    pub problems: Vec<Problem>,
    /// When each open problem appeared, from the problem log.
    pub since: Starts,
    /// The problems that paused and offline servers had when they last reported: open, and not listed.
    pub silent: Vec<Problem>,
    /// The servers that are paused, by name.
    pub paused: BTreeMap<String, Pause>,
    /// When the check ran.
    pub at: SystemTime,
    /// Why this check could not be written to the problem log. What it found is as good.
    pub log_error: Option<Error>,
}

/// The client's paths for this user, from `HOME` and the XDG variables.
///
/// # Errors
/// [`ErrorKind::Io`] when `HOME` is not set.
pub fn paths_from_env() -> Result<Paths> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    let home = home.ok_or_else(|| Error::new(ErrorKind::Io, "HOME is not set"))?;
    let xdg = |var: &str| std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from);
    Ok(Paths::under(&home, xdg("XDG_STATE_HOME"), xdg("XDG_CACHE_HOME")))
}

/// The server's clock minus the hub's: the file's `timestamp` against when it
/// arrived on the hub (its modification time, kept by `-get -p`). `hub_now` is the hub's
/// clock, so this client's clock plays no part. Only for a good, current
/// copy: an unreadable server's age is from another file.
fn skew(c: &Cached, hub_now: HubTime) -> Option<i64> {
    if c.unreadable.is_some() {
        return None;
    }
    let written = clock::parse_utc_iso(c.vitals.as_ref()?.get(key::TIMESTAMP)?)?;
    let arrived = clock::epoch(hub_now.0) - i64::try_from(c.age.as_secs()).ok()?;
    Some(written - arrived)
}

/// What the rules look at.
pub fn view(c: &Cached, hub_now: HubTime) -> status::ServerView<'_> {
    status::ServerView {
        name: &c.name,
        vitals: c.vitals.as_ref(),
        age: c.age,
        future: c.future,
        unreadable: c.unreadable.as_deref(),
        skew: skew(c, hub_now),
        duplicate: c.duplicate.as_deref(),
    }
}

/// Lines about this client and the hub's folder, beside the servers' own problems.
fn client_problems(cfg: &Config, fetched: &Fetched) -> Vec<Problem> {
    let mut out = folder_problems(cfg, fetched, Side::Servers);
    if let Some(off) = fetched.clock_offset.filter(|o| o.abs() > status::CLOCK_OFF_OVER) {
        // off = hub minus client: positive means this client is behind.
        let way = if off > 0 { "behind" } else { "ahead of" };
        let me = setup::short_hostname().unwrap_or_else(|_| "this client".into());
        let detail = format!("this client's clock is {} min {way} the hub's", off.abs() / 60);
        out.insert(0, Problem::new(ProblemKind::Clock, &me, CLIENT, detail));
    }
    out
}

/// What a fetch that worked had to leave out, for the servers or the desktops.
pub fn folder_problems(cfg: &Config, fetched: &Fetched, side: Side) -> Vec<Problem> {
    let line = |w: &fetch::Warning| Problem::new(ProblemKind::Hub, &cfg.hub, w.subject(), w.detail(side));
    fetched.warnings.iter().map(line).collect()
}

/// Fetches, judges and records: first the servers. The desktops are the rest of the same check, so
/// that nothing on their side can hold up or change what is known about the servers.
///
/// # Errors
/// Local file problems, or another stix that hangs; an unreachable hub is a HUB problem, not an error.
pub fn run<'a>(cfg: &'a Config, paths: &'a Paths) -> Result<(Check, Rest<'a>)> {
    run_within(cfg, paths, &fetch::LIMITS, &|_| (), &|| ())
}

/// [`run`] within these limits; `waiting` is told when this check begins to wait for another
/// stix, and when it no longer does; `copies_read` once the copies in the cache are read.
pub fn run_within<'a>(
    cfg: &'a Config,
    paths: &'a Paths,
    limits: &'a fetch::Limits,
    waiting: &dyn Fn(bool),
    copies_read: &dyn Fn(),
) -> Result<(Check, Rest<'a>)> {
    let check = one_try(cfg, paths, limits, waiting, copies_read, &|| false)?;
    check.ok_or_else(|| Error::new(ErrorKind::Command, "the check ended without an answer"))
}

/// [`run_within`]. When there is no way to the hub and then `another` try follows, it gives `None`, and
/// nothing of it is recorded.
///
/// # Errors
/// As [`run`].
pub fn one_try<'a>(
    cfg: &'a Config,
    paths: &'a Paths,
    limits: &'a fetch::Limits,
    waiting: &dyn Fn(bool),
    copies_read: &dyn Fn(),
    another: &dyn Fn() -> bool,
) -> Result<Option<(Check, Rest<'a>)>> {
    // One check at a time: the dashboard and a cron `stix status` share the cache and log. It ends here,
    // so that another one never waits for the desktops' part of this one.
    let _lock = fetch::lock(paths, limits, waiting)?;
    let now = SystemTime::now();
    let fetched = fetch::refresh(cfg, paths, now, Ok(*limits), copies_read)?;
    if fetched.hub_error.as_ref().is_some_and(fetch::HubError::is_no_way) && another() {
        return Ok(None);
    }
    let check = judged(cfg, paths, fetched, now)?;
    let rest = Rest::new(cfg, paths, limits, check.fetched.hub_error.clone());
    Ok(Some((check, rest)))
}

/// Judges what a fetch gave, and records it.
pub(crate) fn judged(cfg: &Config, paths: &Paths, fetched: Fetched, now: SystemTime) -> Result<Check> {
    let (last, mut log_error) = last_open(&paths.log, Side::Servers);
    let paused = pauses(cfg, &last, &fetched);
    let last = resumed(cfg, last, &fetched, &paused);
    let Found { listed: mut problems, mut silent } = found(cfg, last, &fetched, &paused);
    let open: Vec<Problem> = problems.iter().chain(&silent).cloned().collect();
    let mut starts = starts(&fetched, &problems);
    starts.extend(
        paused.iter().map(|(name, pause)| {
            ((ProblemKind::Paused, name.clone(), String::new()), since::Since::exactly(pause.since))
        }),
    );
    if log_error.is_none() {
        log_error = recorded(problemlog::record(&paths.log, Side::Servers, &open, &starts, now));
    }
    let since = since(&paths.log, Side::Servers, starts);
    status::serious_first(&mut problems);
    silent.retain(|p| !p.kind.is_note());
    Ok(Check { fetched, problems, since, silent, paused, at: now, log_error })
}

/// The problems that the log has open on one side, or none and why it can't be read. What a check finds
/// is as good without it, and is shown all the same.
pub fn last_open(log: &Path, side: Side) -> (Vec<Problem>, Option<Error>) {
    match problemlog::last_open(log, side).ctx(|| "could not read the problem log".into()) {
        Ok(last) => (last, None),
        Err(e) => (Vec::new(), Some(e)),
    }
}

/// Why these events could not be written to the problem log, if so.
pub fn recorded(done: Result<Vec<problemlog::Entry>>) -> Option<Error> {
    done.ctx(|| "could not write the problem log".into()).err()
}

/// When each open problem of one side appeared: by the log, and by the samples what it doesn't have.
pub fn since(log: &Path, side: Side, mut starts: Starts) -> Starts {
    starts.extend(problemlog::open_since(log, side).unwrap_or_default());
    starts
}

/// When the problems of these machines began, by the samples in their files. A sample carries its
/// machine's own time, so one whose clock is off, or not known to be right, says nothing.
pub fn starts(fetched: &Fetched, problems: &[Problem]) -> Starts {
    let right = |c: &&Cached| {
        c.future.is_none() && skew(c, fetched.hub_now).is_some_and(|off| off.abs() <= status::CLOCK_OFF_OVER)
    };
    let files: BTreeMap<&str, &Vitals> =
        fetched.servers.iter().filter(right).filter_map(|c| Some((c.name.as_str(), c.vitals.as_ref()?))).collect();
    let start = |p: &Problem| {
        let (kind, server, subject) = p.identity();
        Some(((kind, server.to_string(), subject.to_string()), since::start(p, files.get(server)?)?))
    };
    problems.iter().filter_map(start).collect()
}

/// Every problem that is open after a fetch.
struct Found {
    listed: Vec<Problem>,
    /// Those of offline servers, which only stay open in the log.
    silent: Vec<Problem>,
}

/// Every problem after a fetch: judged from the files, or with the hub unreachable the
/// ones shown last time.
/// `last` are those that the log has open.
fn found(cfg: &Config, last: Vec<Problem>, fetched: &Fetched, paused: &BTreeMap<String, Pause>) -> Found {
    let off = |name: &str| paused.get(name).is_some_and(|p| p.off);
    let views: Vec<status::ServerView<'_>> =
        fetched.servers.iter().filter(|c| !c.left_out && !off(&c.name)).map(|c| view(c, fetched.hub_now)).collect();
    let hub_detail = fetched.hub_error.as_ref().map(fetch::HubError::detail);
    let hub = status::HubView { address: &cfg.hub, error: hub_detail.as_deref() };
    let mut problems = status::judge(hub, &views);
    let server = |name: &str| fetched.servers.iter().find(|c| c.name == name);
    let ahead = |name: &str| server(name).is_some_and(|c| c.future.is_some());
    let file = |name: &str| server(name).and_then(|c| c.vitals.as_ref());
    let silent;
    if fetched.hub_error.is_some() {
        let mut last = status::as_last_listed(last, ahead);
        status::mark_unknown(&mut last.listed, file);
        silent = last.silent;
        problems = status::with_last_shown(problems, last.listed);
    } else {
        let still = status::still_open(&views, &problems, &last);
        problems.extend(still.listed);
        problems.extend(client_problems(cfg, fetched));
        // Not copied this time, so nothing new is known about them. This client's own CLOCK
        // line can carry the name of one of them, but this check's probe settled it. So did the
        // listing for MISSING.
        let settled = |p: &Problem| {
            matches!(p.kind, ProblemKind::Hub | ProblemKind::Missing)
                || p.kind == ProblemKind::Clock && p.subject == CLIENT
        };
        let keep = |p: &Problem| {
            !settled(p)
                && !off(&p.server)
                && server(&p.server).map_or_else(|| no_copy_yet(fetched, &p.server), |c| c.left_out)
        };
        problems.extend(missing(cfg, fetched, &last).into_iter().filter(|p| !off(&p.server)));
        // Of a paused server nothing is listed. What was wrong with it stays open, as with an offline one.
        let note = |name: &String| Problem::new(ProblemKind::Paused, name, "", "switched off on purpose");
        let notes = paused.keys().filter(|name| off(name)).map(note);
        let kept = last.iter().filter(|p| off(&p.server) && status::offline_hides(p)).cloned();
        let of_paused: Vec<Problem> = notes.chain(kept).collect();
        let mut left_out = status::as_last_listed(last.into_iter().filter(keep).collect(), ahead);
        status::mark_unknown(&mut left_out.listed, file);
        problems.extend(left_out.listed);
        silent = [still.silent, left_out.silent, of_paused].concat();
        status::sort_stable(&mut problems);
    }
    Found { listed: problems, silent }
}

/// The servers that are paused, of those that have a file or should have one. A pause hides only silence: where
/// stix can't tell that a server is silent, it isn't paused, or it is off only if it was. `last` are the problems
/// that the log has open.
fn pauses(cfg: &Config, last: &[Problem], fetched: &Fetched) -> BTreeMap<String, Pause> {
    let was_off = |name: &str| last.iter().any(|p| p.kind == ProblemKind::Paused && p.server == name);
    let here = |t: i64| t.saturating_sub(fetched.clock_offset.unwrap_or(0));
    let pause = |(name, since): (&String, &i64)| {
        let since = here(*since);
        let Some(c) = fetched.servers.iter().find(|c| c.name == *name) else {
            // With a file that this client has nothing of yet, or a name that nobody here expects, there is no row.
            let expected = cfg.expect.contains(name) && !no_copy_yet(fetched, name);
            let gone = fetched.listed.is_some() || was_off(name);
            return expected.then(|| (name.clone(), Pause { since, off: gone, heard: None }));
        };
        c.newest?;
        let asked = fetched.hub_error.is_none() && c.newest_asked;
        let quiet = quiet_for(c, fetched.hub_now).filter(|_| asked);
        let off = if asked { quiet.is_some_and(|secs| secs >= QUIET) } else { was_off(name) };
        let heard = quiet.map(|secs| here(clock::epoch(fetched.hub_now.0)).saturating_sub(secs));
        Some((name.clone(), Pause { since, off, heard }))
    };
    fetched.paused.iter().filter_map(pause).collect()
}

/// For how many seconds nothing has come from a server, also nothing that can't be read; `None` when its newest
/// file is dated ahead and that isn't known.
fn quiet_for(c: &Cached, hub_now: HubTime) -> Option<i64> {
    let (now, newest) = (clock::epoch(hub_now.0), c.newest?);
    let secs = |d: std::time::Duration| i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
    let good = now.saturating_sub(secs(c.age)).saturating_add(secs(c.ahead));
    // The date of such a file says nothing; for how long it has been the same does.
    if let Some(future) = c.future.filter(|_| newest <= good.saturating_add(1)) {
        return Some(secs(future.seen_for));
    }
    let quiet = now.saturating_sub(newest);
    (quiet >= -status::CLOCK_OFF_OVER).then_some(quiet.max(0))
}

/// The problems that the log has open, where a pause is over that it still has, and this check didn't ask about
/// the server, or not its file: that it was silent is known, so it is judged by when it was last heard.
fn resumed(cfg: &Config, last: Vec<Problem>, fetched: &Fetched, paused: &BTreeMap<String, Pause>) -> Vec<Problem> {
    let judge = |name: &str| {
        let Some(c) = fetched.servers.iter().find(|c| c.name == name) else {
            let missing = cfg.expect.contains(name) && !fetched.listed.iter().flatten().any(|n| n == name);
            return if missing { status::missing(&[name.to_string()].into(), &BTreeSet::new()) } else { Vec::new() };
        };
        if fetched.hub_error.is_none() && !c.left_out {
            return Vec::new();
        }
        let quiet = quiet_for(c, fetched.hub_now).and_then(|secs| u64::try_from(secs).ok());
        let age = quiet.map_or(c.age, std::time::Duration::from_secs);
        let seen = status::ServerView {
            vitals: None,
            unreadable: None,
            duplicate: None,
            skew: None,
            age,
            ..view(c, fetched.hub_now)
        };
        let mut found = status::judge(status::HubView { address: &cfg.hub, error: None }, &[seen]);
        found.retain(|p| matches!(p.kind, ProblemKind::Stale | ProblemKind::Offline));
        found
    };
    let over = |p: &Problem| p.kind.is_note() && !paused.get(&p.server).is_some_and(|pause| pause.off);
    last.into_iter().flat_map(|p| if over(&p) { judge(&p.server) } else { vec![p] }).collect()
}

/// Whether the hub has, or can have, a file of `name` though this client knows nothing of it: there is no copy
/// that can be read, and the newest hasn't failed often enough to say so.
fn no_copy_yet(fetched: &Fetched, name: &str) -> bool {
    fetched.listed.as_ref().is_some_and(|names| names.contains(name))
        || fetched.warnings.contains(&fetch::Warning::ListingCut)
}

/// The expected servers without a file on the hub. A listing that was cut off can't tell that a
/// file isn't there, so then only those that were missing already stay.
fn missing(cfg: &Config, fetched: &Fetched, last: &[Problem]) -> Vec<Problem> {
    let Some(listed) = &fetched.listed else { return Vec::new() };
    let mut out = status::missing(&cfg.expect, listed);
    if fetched.warnings.contains(&fetch::Warning::ListingCut) {
        out.retain(|p| last.iter().any(|l| l.identity() == p.identity()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const UTC: clock::Local = clock::Local { offset: 0 };

    fn problems(cfg: &Config, paths: &Paths, fetched: &Fetched) -> Result<Vec<Problem>> {
        let last = problemlog::last_open(&paths.log, Side::Servers)?;
        let paused = pauses(cfg, &last, fetched);
        let last = resumed(cfg, last, fetched, &paused);
        Ok(found(cfg, last, fetched, &paused).listed)
    }

    fn config(expect: &str) -> Config {
        fetch::parse_config(&format!("hub=10.0.0.1\n{expect}")).unwrap()
    }

    #[test]
    fn an_expected_server_without_a_file_is_missing() {
        let dir = std::env::temp_dir().join(format!("stix-check-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        let now = SystemTime::now();
        // What the hub lists, as `ls -ln` prints it; None when it can't be reached. No file is
        // copied: only the listing counts.
        let check = |expect: &str, listing: Option<&[&str]>, cut: bool| {
            let pulled = listing.map_or_else(
                || crate::pull::Pulled::Failed(fetch::HubError::Unreachable("away".into())),
                |names| {
                    let mut text = "cut off\n".to_string();
                    for n in names {
                        text += &format!("-rw-r----- 1 999 988 900 Dec 27 10:00 /files/{n}\n");
                    }
                    let mut plan = crate::listing::Plan::new(&text, "/files", cut, &crate::listing::Known::new());
                    plan.set_not_reached(plan.take.iter().map(|e| e.name.clone()).collect());
                    crate::pull::Pulled::Listed { plan, hub_now: Some(HubTime(now)), unfinished: false }
                },
            );
            let inc = dir.join("in");
            std::fs::create_dir_all(&inc).unwrap();
            std::fs::create_dir_all(&paths.cache).unwrap();
            let fetched = fetch::take_in(pulled, &paths, &inc, now).unwrap();
            let p = problems(&config(expect), &paths, &fetched).unwrap();
            let logged = problemlog::record(&paths.log, Side::Servers, &p, &Starts::new(), now).unwrap().len();
            let of_kind = p.iter().filter(|p| p.kind == ProblemKind::Missing);
            (of_kind.map(ToString::to_string).collect::<Vec<_>>(), logged)
        };
        let none: Vec<String> = Vec::new();
        let hub = Some(&["a.vitals", "b.vitals"][..]);
        let line = vec!["MISSING  c  no file on the hub".to_string()];
        assert_eq!(check("", hub, false), (none.clone(), 0), "no list");
        assert_eq!(check("expect=a\n", hub, false), (none.clone(), 0), "there, though not copied");
        assert_eq!(check("expect=c\n", None, false).0, none, "hub away: nothing new");
        assert_eq!(check("expect=c\n", hub, true).0, none, "cut listing: nothing new");
        check("expect=c\n", Some(&["c.vitals"]), false);
        assert_eq!(check("expect=a\nexpect=c\nexpect=c\n", hub, false), (line.clone(), 1), "missing, once");
        assert_eq!(check("expect=c\n", hub, false), (line.clone(), 0), "read back from the log");
        assert_eq!(check("expect=c\n", None, false).0, line, "hub away: stays");
        assert_eq!(check("expect=c\n", hub, true).0, line, "cut listing: stays");
        assert_eq!(check("expect=c\n", Some(&["c.txt", "c .vitals"]), false).0, line, "other files don't count");
        assert_eq!(check("expect=c\n", Some(&["c.vitals"]), false).0, none, "it came");
        assert_eq!(check("expect=c\n", Some(&[]), false).0, line, "an empty hub");
        assert_eq!(check("", hub, false).0, none, "taken off the list");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    use crate::fetch::Warning;
    use crate::problemlog::Event;

    /// What everyone reads has the serious problems first; the log has them as they are judged.
    #[test]
    fn serious_problems_come_first() {
        use ProblemKind::{Hub, Logins, Missing, Offline, Smart, Unit, Zfs};
        let dir = std::env::temp_dir().join(format!("stix-check-order-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        let now = SystemTime::now();
        // With the hub away these stay as they are in the log.
        let open = [(Unit, "a"), (Smart, "b"), (Logins, "a"), (Smart, "a"), (Missing, "c"), (Offline, "z"), (Zfs, "b")];
        let open: Vec<Problem> = open.iter().map(|(k, s)| Problem::new(*k, s, "", "x")).collect();
        problemlog::record(&paths.log, Side::Servers, &open, &Starts::new(), now).unwrap();
        let fetched = Fetched {
            servers: Vec::new(),
            hub_error: Some(fetch::HubError::Unreachable("away".into())),
            clock_offset: None,
            hub_now: HubTime(now),
            listed: None,
            paused: crate::paused::List::new(),
            warnings: Vec::new(),
        };
        let check = judged(&config(""), &paths, fetched, now).unwrap();
        let shown: Vec<_> = check.problems.iter().map(|p| (p.kind, p.server.as_str())).collect();
        let serious = [(Hub, "10.0.0.1"), (Offline, "z"), (Zfs, "b"), (Smart, "a"), (Smart, "b")];
        assert_eq!(shown, [&serious[..], &[(Missing, "c"), (Unit, "a"), (Logins, "a")]].concat());
        assert!(status::report(&check.problems, None, UTC, 0).starts_with("HUB      10.0.0.1  "), "and so the text");
        // The log goes by kind alone: MISSING is noticed before ZFS.
        std::fs::remove_file(&paths.log).unwrap();
        let samples = since::tests::file(key::ZFS, &[(0, "not_healthy")], &[]);
        let server = Cached {
            name: "a".into(),
            vitals: Some(samples),
            age: std::time::Duration::ZERO,
            ahead: std::time::Duration::ZERO,
            future: None,
            unreadable: None,
            broken_ago: None,
            newest: None,
            newest_asked: false,
            duplicate: None,
            left_out: false,
        };
        let listed = Some(["a".to_string()].into());
        let fetched = Fetched { servers: vec![server], hub_error: None, listed, ..check.fetched };
        let check = judged(&config("expect=c\n"), &paths, fetched, now).unwrap();
        let kinds: Vec<_> = check.problems.iter().map(|p| p.kind).filter(|k| *k != ProblemKind::Clock).collect();
        assert_eq!(kinds, [Zfs, Missing]);
        let log = problemlog::entries(&paths.log).unwrap();
        let logged: Vec<_> = log.iter().map(|e| e.kind).filter(|k| *k != ProblemKind::Clock).collect();
        assert_eq!(logged, [Missing, Zfs]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A fetch that worked only in part is judged as usual: its HUB lines never lead to
    /// "keep the last problems, judge nothing", and each is logged as a problem of its own.
    #[test]
    fn an_incomplete_fetch_is_still_judged() {
        let dir = std::env::temp_dir().join(format!("stix-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        let cfg = config("");
        let now = SystemTime::now();
        let old = Problem::new(ProblemKind::Unit, "a", "x.service", "x.service failed");
        problemlog::record(&paths.log, Side::Servers, &[old], &Starts::new(), now).unwrap();
        let mut fetched = Fetched {
            servers: Vec::new(),
            hub_error: None,
            clock_offset: Some(0),
            hub_now: HubTime(now),
            listed: Some([].into()),
            paused: crate::paused::List::new(),
            warnings: vec![Warning::LeftOut(1), Warning::Unfinished { missing: 11, of: 12 }],
        };
        let found = problems(&cfg, &paths, &fetched).unwrap();
        let shown: Vec<_> = found.iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            [
                "HUB  10.0.0.1  1 not copied (over 500 files; servers already known go first)",
                "HUB  10.0.0.1  fetch did not finish: 11 of 12 servers not copied",
            ]
        );
        let logged = problemlog::record(&paths.log, Side::Servers, &found, &Starts::new(), now).unwrap();
        let count = |ev| logged.iter().filter(|e| e.event == ev).count();
        assert_eq!((count(Event::Appeared), count(Event::Resolved)), (2, 1), "the old unit problem resolves");
        fetched.warnings = vec![Warning::LeftOut(2), Warning::Unfinished { missing: 3, of: 12 }];
        let found = problems(&cfg, &paths, &fetched).unwrap();
        assert!(found[1].to_string().ends_with("3 of 12 servers not copied"), "{found:?}");
        assert!(
            problemlog::record(&paths.log, Side::Servers, &found, &Starts::new(), now).unwrap().is_empty(),
            "other numbers, the same problem"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder with something in it, in the place of a record about one server: the check goes
    /// on, everything else is judged as usual, and a HUB line says what to move away.
    #[test]
    fn a_folder_among_the_records_stops_nothing() {
        let dir = std::env::temp_dir().join(format!("stix-check-folder-{}", std::process::id()));
        let paths = Paths::under(&dir, None, None);
        let now = SystemTime::now();
        let good = include_str!("../tests/fixtures/healthy-resolute.vitals")
            .replace("end=1", "machine_id=0123456789abcdef0123456789abcdef\nend=1");
        // What the hub has for a, b and c: a file, or nothing at all.
        let check = |files: &[(&str, &str)]| {
            let inc = dir.join("in");
            std::fs::create_dir_all(&inc).unwrap();
            let mut text = String::new();
            for (name, vitals) in files {
                std::fs::write(inc.join(format!("{name}.vitals")), vitals).unwrap();
                text += &format!("-rw-r----- 1 999 988 900 Dec 27 10:00 /files/{name}.vitals\n");
            }
            let plan = crate::listing::Plan::new(&text, "/files", false, &crate::listing::Known::new());
            let pulled = crate::pull::Pulled::Listed { plan, hub_now: Some(HubTime(now)), unfinished: false };
            let fetched = fetch::take_in(pulled, &paths, &inc, now)?;
            let of_hub = |p: &Problem| p.kind == ProblemKind::Hub || p.kind == ProblemKind::Unreadable;
            let found = problems(&config(""), &paths, &fetched)?;
            let lines = found.iter().filter(|p| of_hub(p)).map(ToString::to_string).collect::<Vec<_>>();
            crate::error::Result::Ok((fetched.servers.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), lines))
        };
        let line = |path: &str, more: &str| {
            format!(
                "HUB  10.0.0.1  problems of a may not show: {path} in this computer's stix cache is a folder; \
                 move it away{more}"
            )
        };
        for path in ["a.vitals", ".bad/a.count", ".bad/a.vitals", ".ids/a"] {
            for a in [good.as_str(), "junk"] {
                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(paths.cache.join(path).join("mine")).unwrap();
                for _ in 0..3 {
                    let (servers, lines) = check(&[("a", a), ("b", &good), ("c", "junk")]).unwrap();
                    assert!(servers.contains(&"b".to_string()), "{path}: {servers:?}");
                    assert_eq!(lines[0], line(path, ""), "{path}");
                }
                let (_, lines) = check(&[("a", a), ("b", &good), ("c", "junk")]).unwrap();
                assert!(lines.iter().any(|l| l.starts_with("UNREADABLE  c  ")), "the others as usual: {lines:?}");
                // Its server is gone from the hub: nothing to say, and nothing stops.
                assert_eq!(check(&[("b", &good)]).unwrap(), (vec!["b".to_string()], vec![]), "{path}");
                assert!(paths.cache.join(path).join("mine").exists(), "someone's data stays");
            }
        }
        std::fs::create_dir_all(paths.cache.join(".bad/b.count/mine")).unwrap();
        std::fs::create_dir_all(paths.cache.join(".ids/a/mine")).unwrap();
        let (_, lines) = check(&[("a", &good), ("b", &good)]).unwrap();
        assert_eq!(lines, [line(".ids/a", " (and 1 more)")], "one line, however many");
        // An empty one is in nobody's way.
        let _ = std::fs::remove_dir_all(&dir);
        for path in ["a.vitals", ".bad/a.count", ".bad/a.vitals", ".ids/a"] {
            std::fs::create_dir_all(paths.cache.join(path)).unwrap();
        }
        assert_eq!(check(&[("a", &good)]).unwrap(), (vec!["a".to_string()], vec![]));
        assert!(check(&[("a", "junk")]).is_ok() && check(&[("a", "junk")]).unwrap().1[0].starts_with("UNREADABLE"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder came in the place of a server's good copy. Nothing can be known of it then, so its
    /// open problem isn't resolved, for half an hour; then it is UNREADABLE.
    #[test]
    fn a_folder_in_place_of_the_good_copy_resolves_nothing() {
        let dir = std::env::temp_dir().join(format!("stix-check-blocked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        let from = SystemTime::now();
        let check = |minute: u64, vitals: &str| {
            let now = from + std::time::Duration::from_secs(minute * 60);
            let inc = dir.join("in");
            std::fs::create_dir_all(&inc).unwrap();
            let file = inc.join("a.vitals");
            std::fs::write(&file, vitals).unwrap();
            std::fs::File::options().write(true).open(&file).unwrap().set_modified(now).unwrap();
            let text = "-rw-r----- 1 999 988 900 Dec 27 10:00 /files/a.vitals\n";
            let plan = crate::listing::Plan::new(text, "/files", false, &crate::listing::Known::new());
            let pulled = crate::pull::Pulled::Listed { plan, hub_now: Some(HubTime(now)), unfinished: false };
            let fetched = fetch::take_in(pulled, &paths, &inc, now).unwrap();
            let found = problems(&config(""), &paths, &fetched).unwrap();
            let logged = problemlog::record(&paths.log, Side::Servers, &found, &Starts::new(), now).unwrap();
            // The fixture's time is not this test's: CLOCK is no part of it.
            let of_a = found.iter().filter(|p| p.server == "a").map(|p| p.kind);
            let of_a: Vec<_> = of_a.filter(|k| *k != ProblemKind::Clock).collect();
            (of_a, logged.iter().filter(|e| e.kind == ProblemKind::Unit).count(), fetched.servers.len())
        };
        let failed = include_str!("../tests/fixtures/failed-unit.vitals");
        let (unit, unreadable) = (vec![ProblemKind::Unit], vec![ProblemKind::Unreadable, ProblemKind::Unit]);
        assert_eq!(check(0, failed), (unit.clone(), 1, 1));
        let copy = paths.cache.join("a.vitals");
        std::fs::remove_file(&copy).unwrap();
        std::fs::create_dir_all(copy.join("mine")).unwrap();
        for minute in [10, 20, 30] {
            assert_eq!(check(minute, failed), (unit.clone(), 0, 1), "minute {minute}: still open, and it has its row");
        }
        assert_eq!(check(40, failed).0, unreadable, "after half an hour");
        std::fs::remove_dir_all(&copy).unwrap();
        assert_eq!(check(50, failed).0, unit, "the folder is gone");
        // It was already so when a file that is no good arrives.
        std::fs::remove_file(&copy).unwrap();
        std::fs::create_dir_all(copy.join("mine")).unwrap();
        assert_eq!(check(60, "junk").0, unit, "one bad fetch says nothing");
        assert_eq!(check(70, "junk").0, unreadable);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// One check of the server `a` at this minute, in this folder: its file, and how old that is; no file, or
    /// with `None` a hub that is away. What is listed, and the lines that the log got.
    fn check_a(dir: &std::path::Path, minute: i64, hub: Option<Option<(&str, i64)>>) -> (Vec<Problem>, Vec<String>) {
        let paths = Paths::under(dir, None, None);
        let now = at(minute);
        let inc = dir.join("in");
        std::fs::create_dir_all(&inc).unwrap();
        std::fs::create_dir_all(&paths.cache).unwrap();
        let pulled = match hub {
            None => crate::pull::Pulled::Failed(fetch::HubError::Unreachable("away".into())),
            Some(sent) => {
                if let Some((text, ago)) = sent {
                    let file = inc.join("a.vitals");
                    std::fs::write(&file, text).unwrap();
                    std::fs::File::options().write(true).open(&file).unwrap().set_modified(at(minute - ago)).unwrap();
                }
                let line = sent.map_or("", |_| "-rw-r----- 1 999 988 900 Dec 27 10:00 /files/a.vitals\n");
                let plan = crate::listing::Plan::new(line, "/files", false, &crate::listing::Known::new());
                crate::pull::Pulled::Listed { plan, hub_now: Some(HubTime(now)), unfinished: false }
            }
        };
        let fetched = fetch::take_in(pulled, &paths, &inc, now).unwrap();
        let before = problemlog::entries(&paths.log).unwrap().len();
        let found = judged(&config(""), &paths, fetched, now).unwrap().problems;
        let log = problemlog::entries(&paths.log).unwrap();
        // The file's own time is not this test's.
        let skew = |detail: &str| detail.contains("the hub's");
        let logged = log[before..].iter().filter(|e| !skew(&e.detail)).map(|e| format!("{:?} {:?}", e.event, e.kind));
        (found.into_iter().filter(|p| p.server == "a" && !skew(&p.detail)).collect(), logged.collect())
    }

    fn kinds(problems: &[Problem]) -> Vec<ProblemKind> {
        problems.iter().map(|p| p.kind).collect()
    }

    /// Only the last try says in the log that the hub can't be reached.
    #[test]
    fn a_failure_before_another_try_is_not_recorded() {
        let dir = std::env::temp_dir().join(format!("stix-check-tries-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        let cfg = fetch::parse_config("hub=host.invalid\n").unwrap(); // Fails without touching the network.
        let check = |another: bool| one_try(&cfg, &paths, &fetch::LIMITS, &|_| (), &|| (), &|| another);
        match check(true) {
            Ok(found) => assert!(found.is_none()),
            Err(e) => {
                assert_eq!(e.kind(), ErrorKind::Command, "no sftp here: {e}");
                return;
            }
        }
        assert!(!paths.log.exists());
        let (found, _) = check(false).unwrap().unwrap();
        assert_eq!(kinds(&found.problems), [ProblemKind::Hub]);
        assert_eq!(problemlog::entries(&paths.log).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The cache was lost, and what the server sends since can't be read.
    #[test]
    fn a_file_that_can_not_be_read_ends_nothing() {
        use ProblemKind::{Unit, Unreadable};
        let dir = std::env::temp_dir().join(format!("stix-check-lost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let failed = include_str!("../tests/fixtures/failed-unit.vitals");
        let healthy = include_str!("../tests/fixtures/healthy-resolute.vitals");
        assert_eq!(check_a(&dir, 0, Some(Some((failed, 0)))).1, ["Appeared Unit"]);
        std::fs::remove_dir_all(Paths::under(&dir, None, None).cache).unwrap();
        let mut last = Vec::new();
        for minute in [10, 20, 30, 40] {
            let (now, logged) = check_a(&dir, minute, Some(Some(("junk", 0))));
            assert!(now.iter().any(|p| p.kind == Unit), "minute {minute}: still open");
            assert!(logged.iter().all(|l| l == "Appeared Unreadable"), "minute {minute}: {logged:?}");
            last = kinds(&now);
        }
        assert_eq!(last, [Unreadable, Unit]);
        assert_eq!(
            check_a(&dir, 50, Some(Some((healthy, 0)))),
            (vec![], vec!["Resolved Unreadable".into(), "Resolved Unit".into()])
        );
        assert_eq!(check_a(&dir, 60, Some(Some((failed, 0)))).1, ["Appeared Unit"]);
        std::fs::remove_dir_all(Paths::under(&dir, None, None).cache).unwrap();
        assert_eq!(check_a(&dir, 70, Some(None)), (vec![], vec!["Resolved Unit".into()]), "no file at all is an end");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// With the hub away a problem still says since when its reading is unknown.
    #[test]
    fn the_hub_is_away_and_a_reading_is_unknown() {
        let dir = std::env::temp_dir().join(format!("stix-check-away-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut text = include_str!("../tests/fixtures/failed-unit.vitals").to_string();
        assert_eq!(check_a(&dir, 0, Some(Some((&text, 0)))).1, ["Appeared Unit"]);
        let units = text.lines().find(|l| l.starts_with("failed_units=")).unwrap().to_string();
        text = text.replacen(&format!("\n{units}\n"), "\nfailed_units=unknown\n", 1);
        text = text.replacen("history_1_failed_units=none", &format!("history_1_{units}"), 1);
        text = text.replacen("history_count=", "probes_failed=failed_units:systemctl\nhistory_count=", 1);
        let (held, _) = check_a(&dir, 10, Some(Some((&text, 0))));
        assert!(held[0].unknown.is_some(), "{held:?}");
        assert_eq!(check_a(&dir, 20, None), (held, vec!["Appeared Hub".to_string()]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// OFFLINE stands for a CLOCK line of before, also with the hub away. One that is so now stays beside it.
    #[test]
    fn an_offline_servers_old_clock_line_is_not_listed() {
        use ProblemKind::{Clock, Offline};
        let healthy = include_str!("../tests/fixtures/healthy-resolute.vitals");
        let dir = std::env::temp_dir().join(format!("stix-check-ahead-{}", std::process::id()));
        for (then, listed) in [(100, vec![Offline]), (-12, vec![Clock, Offline])] {
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(kinds(&check_a(&dir, 0, Some(Some((healthy, -12)))).0), [Clock]);
            // Another file, long ago; or the same one, of the future, for 50 minutes.
            let sent = if then > 0 { then } else { -12 + 50 };
            let mut now = kinds(&check_a(&dir, 50, Some(Some((healthy, sent)))).0);
            now.sort();
            let mut want = listed;
            want.sort();
            assert_eq!(now, want);
            let (mut away, logged) = check_a(&dir, 60, None);
            away.sort_by_key(|p| p.kind);
            assert_eq!((kinds(&away), logged), (want, vec!["Appeared Hub".to_string()]));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Its copy is a day old only because it wasn't copied: not OFFLINE, and its open
    /// problem is neither resolved nor logged again.
    #[test]
    fn a_left_out_server_keeps_what_was_shown_last() {
        let dir = std::env::temp_dir().join(format!("stix-check-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        let cfg = config("");
        let now = SystemTime::now();
        let open = Problem::new(ProblemKind::Unit, "a", "x.service", "x.service failed");
        problemlog::record(&paths.log, Side::Servers, std::slice::from_ref(&open), &Starts::new(), now).unwrap();
        let a = Cached {
            name: "a".into(),
            vitals: None,
            age: std::time::Duration::from_secs(24 * 3600),
            ahead: std::time::Duration::ZERO,
            future: None,
            unreadable: None,
            broken_ago: None,
            newest: None,
            newest_asked: false,
            duplicate: None,
            left_out: true,
        };
        let fetched = Fetched {
            servers: vec![a],
            hub_error: None,
            clock_offset: Some(0),
            hub_now: HubTime(now),
            listed: Some(["a".to_string()].into()),
            paused: crate::paused::List::new(),
            warnings: Vec::new(),
        };
        let problems = problems(&cfg, &paths, &fetched).unwrap();
        assert_eq!(problems, [open]);
        assert!(problemlog::record(&paths.log, Side::Servers, &problems, &Starts::new(), now).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The client's own CLOCK line comes from this check's probe alone, also when a left-out
    /// server has the client's name; that server's own CLOCK problem stays.
    #[test]
    fn a_left_out_server_does_not_bring_back_the_clients_clock_line() {
        let dir = std::env::temp_dir().join(format!("stix-check-clock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        let cfg = config("");
        let now = SystemTime::now();
        let me = setup::short_hostname().unwrap();
        let own = Problem::new(ProblemKind::Clock, &me, "", "clock is 7 min ahead of the hub's");
        let client = Problem::new(ProblemKind::Clock, &me, "client", "this client's clock is 9 min behind the hub's");
        problemlog::record(&paths.log, Side::Servers, &[own.clone(), client], &Starts::new(), now).unwrap();
        let mut fetched = Fetched {
            servers: vec![Cached {
                name: me,
                vitals: None,
                age: std::time::Duration::ZERO,
                ahead: std::time::Duration::ZERO,
                future: None,
                unreadable: None,
                broken_ago: None,
                newest: None,
                newest_asked: false,
                duplicate: None,
                left_out: true,
            }],
            hub_error: None,
            clock_offset: Some(0),
            hub_now: HubTime(now),
            listed: Some(["a".to_string()].into()),
            paused: crate::paused::List::new(),
            warnings: Vec::new(),
        };
        assert_eq!(problems(&cfg, &paths, &fetched).unwrap(), std::slice::from_ref(&own));
        fetched.clock_offset = Some(20 * 60);
        let details: Vec<_> = problems(&cfg, &paths, &fetched).unwrap().into_iter().map(|p| p.detail).collect();
        assert_eq!(details.len(), 2, "{details:?}");
        assert!(
            details.contains(&own.detail) && details.contains(&"this client's clock is 20 min behind the hub's".into())
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Judged or passed over, a server with a future-dated copy has one CLOCK line at most,
    /// and passing it over logs nothing.
    #[test]
    fn a_future_file_gives_one_clock_line() {
        let dir = std::env::temp_dir().join(format!("stix-check-future-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        let cfg = config("");
        let now = SystemTime::now();
        // The server's own clock is off as well, by its file's timestamp of years ago.
        let file = std::fs::read_to_string("tests/fixtures/healthy-resolute.vitals").unwrap();
        let a = Cached {
            name: "a".into(),
            vitals: Some(crate::vitals::Vitals::parse(&file).unwrap()),
            age: std::time::Duration::ZERO,
            ahead: std::time::Duration::from_secs(12 * 60),
            future: Some(status::Future {
                ahead: std::time::Duration::from_secs(12 * 60),
                seen_for: std::time::Duration::ZERO,
            }),
            unreadable: None,
            broken_ago: None,
            newest: None,
            newest_asked: false,
            duplicate: None,
            left_out: false,
        };
        let mut fetched = Fetched {
            servers: vec![a],
            hub_error: None,
            clock_offset: Some(0),
            hub_now: HubTime(now),
            listed: Some(["a".to_string()].into()),
            paused: crate::paused::List::new(),
            warnings: Vec::new(),
        };
        let mut lines = || {
            let p = problems(&cfg, &paths, &fetched).unwrap();
            let logged = problemlog::record(&paths.log, Side::Servers, &p, &Starts::new(), now).unwrap().len();
            fetched.servers[0].left_out = true;
            (p.iter().map(ToString::to_string).collect::<Vec<_>>(), logged)
        };
        let clock = vec!["CLOCK  a  file dated 12 min in the future".to_string()];
        assert_eq!(lines(), (clock.clone(), 1), "judged");
        assert_eq!(lines(), (clock, 0), "left out");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A new problem begins with its first sample, but only by a clock that is known to be right.
    #[test]
    fn a_start_needs_a_right_clock() {
        let hub_now = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(since::tests::NOW.unsigned_abs());
        let bad = "not_healthy";
        let samples = since::tests::file(key::ZFS, &[(0, bad), (10, bad), (20, "healthy")], &[]);
        let server = |name: &str, age: u64| Cached {
            name: name.into(),
            vitals: Some(samples.clone()),
            age: std::time::Duration::from_secs(age),
            ahead: std::time::Duration::ZERO,
            future: None,
            unreadable: None,
            broken_ago: None,
            newest: None,
            newest_asked: false,
            duplicate: None,
            left_out: false,
        };
        let zero = std::time::Duration::ZERO;
        let future = Some(status::Future { ahead: zero, seen_for: zero });
        let fetched = Fetched {
            servers: vec![
                server("right", 0),
                server("five_ahead", 300),
                server("six_ahead", 360),
                Cached { future, ..server("future", 0) },
                Cached { unreadable: Some("bad".into()), ..server("unreadable", 0) },
                Cached { vitals: None, ..server("nothing", 0) },
            ],
            hub_error: None,
            clock_offset: Some(0),
            hub_now: HubTime(hub_now),
            listed: None,
            paused: crate::paused::List::new(),
            warnings: Vec::new(),
        };
        let zfs = |name: &str| Problem::new(ProblemKind::Zfs, name, "", "a ZFS pool is not healthy");
        let mut all: Vec<Problem> = fetched.servers.iter().map(|c| zfs(&c.name)).collect();
        all.push(zfs("gone"));
        all.push(Problem::new(ProblemKind::Stale, "right", "", "no vitals for 20 min"));
        let found = starts(&fetched, &all);
        let names: Vec<&str> = found.keys().map(|(_, server, _)| server.as_str()).collect();
        assert_eq!(names, ["five_ahead", "right"]);
        let ten = since::Since::exactly(since::tests::NOW - 600);
        assert!(found.values().all(|s| *s == ten), "{found:?}");
    }

    fn at(minute: i64) -> SystemTime {
        let secs = 1_797_000_000 + minute * 60;
        SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(u64::try_from(secs).unwrap())
    }

    /// A hub with one server, `a`.
    struct Hub {
        dir: std::path::PathBuf,
        paths: Paths,
        /// Whether the hub's clock can be read.
        clock: bool,
    }

    impl Hub {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("stix-check-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let paths = Paths::under(&dir, None, None);
            std::fs::create_dir_all(&paths.cache).unwrap();
            Self { dir, paths, clock: true }
        }

        /// A check at `minute` that copies a file dated `dated` minutes, or with `None` doesn't
        /// reach it: the lines shown, and how many changes were logged.
        fn check(&self, minute: i64, dated: Option<i64>) -> (Vec<String>, usize) {
            let inc = self.dir.join("in");
            std::fs::create_dir_all(&inc).unwrap();
            let name = "a".to_string();
            let mut plan = crate::listing::Plan::default();
            if let Some(dated) = dated {
                let file = inc.join("a.vitals");
                std::fs::copy("tests/fixtures/failed-unit.vitals", &file).unwrap();
                std::fs::File::options().write(true).open(&file).unwrap().set_modified(at(dated)).unwrap();
                plan.take = vec![crate::listing::Entry { name, refused: None, turn: crate::listing::Turn::Usual }];
            } else {
                plan.not_reached = vec![name];
            }
            let hub_now = self.clock.then(|| HubTime(at(minute)));
            let pulled = crate::pull::Pulled::Listed { plan, hub_now, unfinished: false };
            let fetched = fetch::take_in(pulled, &self.paths, &inc, at(minute)).unwrap();
            let cfg = config("");
            let p = problems(&cfg, &self.paths, &fetched).unwrap();
            let logged =
                problemlog::record(&self.paths.log, Side::Servers, &p, &Starts::new(), at(minute)).unwrap().len();
            // The fixture's own problems and its old timestamp are beside the point here.
            let kinds = [ProblemKind::Offline, ProblemKind::Stale, ProblemKind::Hub];
            let of_date = |p: &&Problem| kinds.contains(&p.kind) || p.detail.starts_with("file dated");
            (p.iter().filter(of_date).map(ToString::to_string).collect(), logged)
        }

        fn shown(&self, minute: i64, dated: Option<i64>) -> Vec<String> {
            self.check(minute, dated).0
        }
    }

    impl Drop for Hub {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A client, and what it says and logs at each check of one server.
    struct Client {
        dir: std::path::PathBuf,
        paths: Paths,
    }

    impl Client {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("stix-check-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Self { paths: Paths::under(&dir, None, None), dir }
        }

        /// A check at `minute`, when the newest file is `age` minutes old and has these values, newest first,
        /// of its ZFS pools. `None`: the hub doesn't answer.
        fn check(&self, minute: i64, server: Option<(i64, &[&str])>) -> Vec<String> {
            let offset = clock::epoch(at(minute)) - since::tests::NOW;
            let servers = server.map(|(age, zfs)| {
                let samples: Vec<(i64, &str)> =
                    zfs.iter().enumerate().map(|(n, v)| (age - offset / 60 + n as i64 * 10, *v)).collect();
                Cached {
                    name: "a".into(),
                    vitals: Some(since::tests::file(key::ZFS, &samples, &[(key::PROBES_FAILED, "zfs:zpool")])),
                    age: std::time::Duration::from_secs(u64::try_from(age * 60).unwrap()),
                    ahead: std::time::Duration::ZERO,
                    future: None,
                    unreadable: None,
                    broken_ago: None,
                    newest: None,
                    newest_asked: false,
                    duplicate: None,
                    left_out: false,
                }
            });
            let fetched = Fetched {
                hub_error: servers.is_none().then(|| fetch::HubError::Unreachable("away".into())),
                servers: servers.into_iter().collect(),
                clock_offset: Some(0),
                hub_now: HubTime(at(minute)),
                listed: Some(["a".to_string()].into()),
                paused: crate::paused::List::new(),
                warnings: Vec::new(),
            };
            let check = judged(&config(""), &self.paths, fetched, at(minute)).unwrap();
            let local = clock::Local { offset: 0 };
            check
                .problems
                .iter()
                .map(|p| format!("{} {}", p.label(), p.text(local, clock::epoch(at(minute)))))
                .collect()
        }

        /// The log: the minute, the event and the kind of each line.
        fn log(&self) -> Vec<String> {
            let lines = problemlog::entries(&self.paths.log).unwrap();
            let minute = |e: &problemlog::Entry| (e.at.at - clock::epoch(at(0))) / 60;
            lines.iter().map(|e| format!("{} {:?} {}", minute(e), e.event, e.kind.as_str())).collect()
        }
    }

    impl Drop for Client {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const ZFS: &str = "ZFS a ZFS pool is not healthy";

    /// Nothing is known of an offline server, so what was wrong isn't solved: it isn't listed, and stays
    /// open in the log. Back again, it is judged as any other.
    #[test]
    fn a_server_that_was_offline_with_a_problem() {
        for (back, listed, logged) in [
            ("healthy", vec![], Some("70 Resolved ZFS")),
            ("not_healthy", vec![ZFS.to_string()], None),
            ("unknown", vec![format!("{ZFS}; reading unknown since <{}", clock_at(70))], None),
        ] {
            let c = Client::new(&format!("back-{back}"));
            assert_eq!(c.check(0, Some((0, &["not_healthy", "healthy"]))), [ZFS]);
            assert_eq!(c.check(20, Some((20, &["not_healthy", "healthy"]))), [ZFS, "STALE no vitals for 20 min"]);
            assert_eq!(c.check(40, Some((40, &["not_healthy", "healthy"]))), ["OFFLINE no vitals for 40 min"]);
            // With the hub away the same is shown as before, and nothing is logged of the server.
            assert_eq!(c.check(50, None)[1..], ["OFFLINE no vitals for 40 min"]);
            assert_eq!(c.check(60, Some((60, &["not_healthy", "healthy"]))), ["OFFLINE no vitals for 60 min"]);
            assert_eq!(c.check(70, Some((0, &[back]))), listed, "{back}");
            let mut want = vec!["0 Appeared ZFS", "20 Appeared STALE", "40 Appeared OFFLINE", "40 Resolved STALE"];
            want.extend(["50 Appeared HUB", "60 Resolved HUB", "70 Resolved OFFLINE"]);
            let mut log = c.log();
            log.sort_by_key(|l| l.split(' ').next().unwrap().parse::<i64>().unwrap());
            let of = |kind: &str| log.iter().filter(|l| l.ends_with(kind)).cloned().collect::<Vec<_>>();
            assert_eq!(of("ZFS")[1..], logged.iter().map(ToString::to_string).collect::<Vec<_>>(), "{back}");
            assert_eq!(log.iter().filter(|l| !want.contains(&l.as_str())).count(), logged.iter().count(), "{log:?}");
        }
    }

    fn clock_at(minute: i64) -> String {
        clock::Local { offset: 0 }.time(clock::epoch(at(minute)))
    }

    /// The log of an earlier stix, which called the problems of an offline server resolved.
    #[test]
    fn a_log_that_says_resolved_while_the_server_was_offline() {
        for (back, listed, more) in [
            ("not_healthy", vec![ZFS.to_string()], vec!["50 Appeared ZFS"]),
            ("healthy", vec![], vec![]),
            // Nobody knows of it any more, until the reading is there again.
            ("unknown", vec![], vec![]),
        ] {
            let c = Client::new(&format!("earlier-{back}"));
            let old = |kind, detail: &str| Problem::new(kind, "a", "", detail);
            let (zfs, offline) = (old(ProblemKind::Zfs, "x"), old(ProblemKind::Offline, "no vitals for 40 min"));
            problemlog::record(&c.paths.log, Side::Servers, &[zfs], &Starts::new(), at(0)).unwrap();
            problemlog::record(&c.paths.log, Side::Servers, &[offline], &Starts::new(), at(40)).unwrap();
            assert_eq!(c.check(50, Some((50, &["not_healthy"]))), ["OFFLINE no vitals for 50 min"]);
            assert_eq!(c.log().len(), 3, "nothing is written for that");
            assert_eq!(c.check(60, Some((0, &[back]))), listed);
            let mut want = vec!["0 Appeared ZFS", "40 Appeared OFFLINE", "40 Resolved ZFS"];
            want.extend(more.iter().map(|_| "60 Appeared ZFS").chain(["60 Resolved OFFLINE"]));
            assert_eq!(c.log(), want);
        }
    }

    /// An unknown reading writes nothing into the log; what it hid is solved by a good one alone.
    #[test]
    fn an_unknown_reading_resolves_nothing() {
        let c = Client::new("no-answer");
        let unknown = |minute| vec![format!("{ZFS}; reading unknown since {}", clock_at(minute))];
        c.check(0, Some((0, &["not_healthy", "healthy"])));
        assert_eq!(c.check(10, Some((0, &["unknown", "not_healthy", "healthy"]))), unknown(10));
        assert_eq!(c.check(20, Some((0, &["unknown", "unknown", "not_healthy", "healthy"]))), unknown(10));
        assert_eq!(c.log(), ["0 Appeared ZFS"]);
        // Another client starts now, and knows since when.
        let new = Client::new("no-answer-new");
        assert_eq!(new.check(20, Some((0, &["unknown", "unknown", "not_healthy", "healthy"]))), unknown(10));
        assert_eq!(new.log(), ["0 Appeared ZFS"]);
        assert_eq!(c.check(30, Some((0, &["healthy", "unknown", "unknown", "not_healthy"]))), [""; 0]);
        assert_eq!(c.log(), ["0 Appeared ZFS", "30 Resolved ZFS"]);
    }

    #[test]
    fn the_same_future_date_for_35_minutes_is_offline() {
        // Far ahead, and so near that the clocks catch up with it meanwhile.
        for ahead in [100_000, 20] {
            let hub = Hub::new(&format!("same{ahead}"));
            let clock = hub.shown(0, Some(ahead));
            assert_eq!(clock.len(), 1, "{clock:?}");
            assert_eq!(hub.shown(34, Some(ahead)), clock, "34 minutes");
            let offline = |m| vec![format!("OFFLINE  a  no vitals for {m}"), clock[0].clone()];
            assert_eq!(hub.shown(36, Some(ahead)), offline("36 min"), "36 minutes");
            assert_eq!(hub.shown(60, Some(ahead)), offline("60 min"));
            // A sane date: both lines resolve.
            assert!(hub.shown(70, Some(69)).is_empty());
            assert!(!hub.paths.cache.join(".future").exists());
        }
    }

    #[test]
    fn a_new_future_date_starts_the_35_minutes_afresh() {
        let hub = Hub::new("newdate");
        for minute in (0..=90).step_by(10) {
            assert_eq!(hub.shown(minute, Some(minute + 600)), ["CLOCK  a  file dated 10 h in the future"], "{minute}");
        }
        assert_eq!(hub.shown(125, Some(690)).len(), 1, "35 minutes after the last one");
        assert_eq!(hub.shown(126, Some(690)).len(), 2);
    }

    /// The date was there last night and is still the same: nothing was sent all night.
    #[test]
    fn a_future_date_kept_overnight_is_offline_at_once() {
        let hub = Hub::new("night");
        hub.shown(0, Some(100_000));
        assert_eq!(hub.shown(720, Some(100_000))[0], "OFFLINE  a  no vitals for 12 h");
        let other = Hub::new("night2");
        other.shown(0, Some(100_000));
        assert_eq!(other.shown(720, Some(100_700)), ["CLOCK  a  file dated 69 days in the future"], "a new file");
    }

    #[test]
    fn a_damaged_future_record_counts_from_now() {
        let date = 1_797_000_000 + 100_000 * 60;
        for line in ["", "x", "1 2 3 a", &format!("{date} 9999999999 a"), &format!("{date} -5 a"), "\u{1}\n\n"] {
            let hub = Hub::new("damaged");
            hub.shown(0, Some(100_000));
            std::fs::write(hub.paths.cache.join(".future"), line).unwrap();
            assert_eq!(hub.shown(40, Some(100_000)).len(), 1, "{line:?}");
            assert_eq!(hub.shown(76, Some(100_000)).len(), 2, "{line:?}");
        }
    }

    /// Not copied: the last shown problems stay, as for any server that was not reached.
    #[test]
    fn a_passed_over_future_file_keeps_what_was_shown() {
        let hub = Hub::new("over");
        let clock = hub.shown(0, Some(100_000));
        assert_eq!(hub.shown(30, None), clock);
        assert_eq!(hub.check(40, None), (clock, 0), "past the 35 minutes, but not judged");
        assert_eq!(hub.shown(50, Some(100_000)).len(), 2, "copied again: the same date all along");
    }

    /// A key holder spoils this client's probe file, and a silent server's file
    /// is dated a year ahead. That must not read as "no problems".
    #[test]
    fn a_future_date_shows_while_the_hubs_clock_is_unknown() {
        const YEAR: i64 = 365 * 24 * 60;
        let mut hub = Hub::new("k1");
        hub.clock = false;
        let clock = ["HUB  10.0.0.1  its clock can't be read; ages use this computer's clock".to_string()];
        let first = hub.shown(0, Some(YEAR));
        assert_eq!((&first[..1], first.len()), (&clock[..], 2), "{first:?}");
        assert!(first[1].starts_with("CLOCK  a  file dated 365 days"), "{first:?}");
        let later = hub.shown(36, Some(YEAR));
        assert_eq!((later[1].as_str(), later.len()), ("OFFLINE  a  no vitals for 36 min", 3), "{later:?}");
    }

    #[test]
    fn an_unknown_hub_clock_is_one_line_logged_once() {
        let mut hub = Hub::new("unknown");
        hub.check(0, Some(0));
        hub.clock = false;
        let line = ["HUB  10.0.0.1  its clock can't be read; ages use this computer's clock"];
        let (shown, logged) = hub.check(10, Some(9));
        assert_eq!((shown.as_slice(), logged), (line.map(String::from).as_slice(), 1), "the rest is judged as ever");
        assert_eq!(hub.check(20, Some(19)).1, 0);
        assert_eq!(hub.shown(60, Some(19))[1], "OFFLINE  a  no vitals for 41 min");
        hub.clock = true;
        assert!(hub.shown(70, Some(69)).is_empty());
    }
}
