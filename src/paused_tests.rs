//! Paused servers over a whole check: what comes from the hub, what is listed, and what the log says.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::check::{self, Check};
use crate::clock::{self, HubTime};
use crate::fetch::{self, HubError, Paths};
use crate::listing::{Known, Plan};
use crate::problemlog;
use crate::pull::Pulled;
use crate::side::Side;

const START: i64 = 1_797_000_000;

fn at(minute: i64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(START + minute * 60).unwrap())
}

/// One client, and what its hub has.
struct World {
    dir: PathBuf,
    paths: Paths,
    /// The list, as the hub has it.
    list: Option<String>,
    /// Each server's report, and when it arrived.
    files: Vec<(&'static str, String, i64)>,
    expect: &'static str,
    /// The hub's clock against this client's, in minutes.
    hub_ahead: i64,
}

impl World {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("stix-paused-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        Self { dir, paths, list: None, files: Vec::new(), expect: "", hub_ahead: 0 }
    }

    /// `web03` reported then, all well or with a pool that isn't.
    fn reported(&mut self, minute: i64, zfs: &str) {
        let time = clock::utc_iso(clock::epoch(at(minute)));
        let healthy = include_str!("../tests/fixtures/healthy-resolute.vitals");
        let set = |line: &str| match line.split_once('=') {
            Some(("timestamp", _)) => format!("timestamp={time}\n"),
            Some(("zfs", _)) => format!("zfs={zfs}\n"),
            Some((key, _)) if key.starts_with("history_") && key.ends_with("_zfs") => format!("{key}={zfs}\n"),
            _ => format!("{line}\n"),
        };
        self.files = vec![("web03", healthy.lines().map(set).collect(), minute)];
    }

    fn paused(&mut self, minute: i64) {
        self.list = Some(format!("web03 {}\n", START + minute * 60));
    }

    fn check(&self, minute: i64) -> Check {
        self.check_with(minute, |plan| plan)
    }

    /// A check at this minute of the hub's clock.
    fn check_with(&self, minute: i64, how: impl FnOnce(Plan) -> Plan) -> Check {
        let inc = self.dir.join("in");
        let _ = fs::remove_dir_all(&inc);
        fs::create_dir_all(&inc).unwrap();
        let mut listing = String::new();
        for (name, text, then) in &self.files {
            let file = inc.join(format!("{name}.vitals"));
            fs::write(&file, text).unwrap();
            fs::File::options().write(true).open(&file).unwrap().set_modified(at(*then)).unwrap();
            listing += &format!("-rw-r----- 1 999 988 900 Dec 27 10:00 /files/{name}.vitals\n");
        }
        if let Some(list) = &self.list {
            fs::write(inc.join(crate::paused::INCOMING), list).unwrap();
        }
        let plan = how(Plan::new(&listing, "/files", false, &Known::new()));
        let pulled = Pulled::Listed { plan, hub_now: Some(HubTime(at(minute))), unfinished: false };
        self.judge(pulled, minute)
    }

    fn away(&self, minute: i64) -> Check {
        self.judge(Pulled::Failed(HubError::Unreachable("away".into())), minute)
    }

    fn judge(&self, pulled: Pulled, minute: i64) -> Check {
        fs::create_dir_all(&self.paths.cache).unwrap();
        let now = at(minute - self.hub_ahead);
        let fetched = fetch::take_in(pulled, &self.paths, &self.dir.join("in"), now).unwrap();
        let config = fetch::parse_config(&format!("hub=10.0.0.1\n{}", self.expect)).unwrap();
        check::judged(&config, &self.paths, fetched, now).unwrap()
    }

    /// `minute event KIND` of every line of the log.
    fn log(&self) -> Vec<String> {
        let minute = |at: i64| (at - START) / 60;
        let line = |e: &problemlog::Entry| format!("{} {:?} {}", minute(e.at.at), e.event, e.kind.as_str());
        problemlog::entries(&self.paths.log).unwrap().iter().map(line).collect()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn lines(c: &Check) -> Vec<String> {
    c.problems.iter().map(ToString::to_string).collect()
}

fn off(c: &Check) -> Vec<(&str, bool)> {
    c.paused.iter().map(|(name, p)| (name.as_str(), p.off)).collect()
}

/// What the log has open, by both of its readings.
fn kinds_open(w: &World) -> Vec<&'static str> {
    let open = problemlog::last_open(&w.paths.log, Side::Servers).unwrap();
    let since = problemlog::open_since(&w.paths.log, Side::Servers).unwrap();
    assert!(open.len() == since.len() && open.iter().all(|p| since.keys().any(|(kind, ..)| *kind == p.kind)));
    open.iter().map(|p| p.kind.as_str()).collect()
}

const NONE: [&str; 0] = [];
const ZFS: &str = "ZFS  web03  a ZFS pool is not healthy";

#[test]
fn a_server_that_is_shut_down_after_the_pause() {
    let mut w = World::new("shut-down");
    w.reported(0, "not_healthy");
    w.paused(5);
    let c = w.check(10);
    assert_eq!((lines(&c), off(&c)), (vec![ZFS.into()], vec![("web03", false)]), "it reports: judged as ever");
    // Its last report comes within the hour, and ends nothing.
    w.reported(20, "not_healthy");
    assert_eq!(lines(&w.check(30)), [ZFS]);
    for minute in [36, 50, 100, 60 * 24 * 40] {
        let c = w.check(minute);
        assert_eq!((lines(&c), off(&c)), (vec![], vec![("web03", true)]), "{minute}: no STALE and no OFFLINE");
        assert_eq!(c.silent.iter().map(ToString::to_string).collect::<Vec<_>>(), [ZFS], "for its own page");
        assert_eq!(c.paused["web03"].since, START + 5 * 60);
    }
    let paused = ["0 Appeared ZFS", "5 Appeared PAUSED"];
    assert_eq!(w.log(), paused, "one line, and its pool isn't solved");
    // The hub away: nothing changes, and nothing turns up as OFFLINE.
    let c = w.away(60 * 24 * 40 + 10);
    assert_eq!((lines(&c), off(&c)), (vec!["HUB  10.0.0.1  unreachable: away".into()], vec![("web03", true)]));
    // It is back: a report after the hour ends the pause at once, though the line is still on the hub.
    let back = 60 * 24 * 40 + 20;
    w.reported(back, "healthy");
    let c = w.check(back + 1);
    assert_eq!((lines(&c), off(&c)), (vec![], vec![]));
    assert_eq!(w.log().iter().filter(|l| l.ends_with("Resolved PAUSED")).count(), 1);
    assert_eq!(lines(&w.check(back + 50)), ["OFFLINE  web03  no vitals for 50 min"], "and off again it is a problem");
}

#[test]
fn an_offline_server_is_paused_and_resumed() {
    let mut w = World::new("offline");
    w.reported(0, "healthy");
    assert_eq!(lines(&w.check(40)), ["OFFLINE  web03  no vitals for 40 min"]);
    w.paused(45);
    assert_eq!(lines(&w.check(50)), NONE);
    assert_eq!(w.log(), ["40 Appeared OFFLINE", "45 Appeared PAUSED"], "the pause alone ends it");
    assert_eq!(kinds_open(&w), ["PAUSED"]);
    assert_eq!(w.away(52).problems.len(), 1, "HUB, and no OFFLINE");
    w.check(55);
    assert_eq!(w.log().iter().filter(|l| !l.ends_with("HUB")).count(), 2, "nothing is said twice");
    assert_eq!(problemlog::clear_keep_open(&w.paths.log).unwrap(), 1);
    assert_eq!((kinds_open(&w), w.log()), (vec!["PAUSED"], vec!["45 Appeared PAUSED".to_string()]));
    w.list = Some(String::new());
    assert_eq!(lines(&w.check(60)), ["OFFLINE  web03  no vitals for 60 min"]);
    assert_eq!(w.log()[1..], ["60 Appeared OFFLINE", "60 Resolved PAUSED"], "a new one");
    assert_eq!(kinds_open(&w), ["OFFLINE"]);
    // Paused anew, by a pause that is older than that OFFLINE, and resumed again.
    w.paused(45);
    w.check(65);
    assert_eq!(kinds_open(&w), ["PAUSED"]);
    w.list = Some(String::new());
    w.check(68);
    assert_eq!(kinds_open(&w), ["OFFLINE"]);
    assert_eq!(w.log().last().unwrap(), "68 Resolved PAUSED");
    assert!(w.log().iter().all(|l| !l.ends_with("Resolved OFFLINE")));
    // Nothing of the old list is kept.
    assert!(off(&w.away(70)).is_empty());
}

#[test]
fn a_server_without_a_report() {
    let mut w = World::new("no-report");
    w.expect = "expect=web03\n";
    assert_eq!(lines(&w.check(5)), ["MISSING  web03  no file on the hub"]);
    w.paused(0);
    let c = w.check(10);
    assert_eq!(w.log()[1..], ["0 Appeared PAUSED"], "ends that one too");
    assert_eq!((lines(&c), off(&c)), (vec![], vec![("web03", true)]), "not MISSING");
    w.expect = "";
    assert_eq!(off(&w.check(20)), [], "a name that nobody here expects gets no row");
    w.expect = "expect=web03\n";
    w.list = None;
    assert_eq!(lines(&w.check(30)), ["MISSING  web03  no file on the hub"]);
}

/// Whatever is wrong with the list, it hides nothing, and says so in one line.
#[test]
fn a_wrong_list_hides_nothing() {
    let mut w = World::new("wrong");
    w.reported(0, "healthy");
    let offline = "OFFLINE  web03  no vitals for 60 min".to_string();
    let hub = |n: &str| format!("HUB  10.0.0.1  {n} of its list of paused servers no longer");
    let later = START + 66 * 60;
    for (list, says) in [
        ("web03\n".to_string(), hub("1 line")),
        ("\u{1b}[2J 5\nweb03 x\n".to_string(), hub("2 lines")),
        (format!("web03 {later}\n"), hub("1 line")),
        ("x".repeat(70_000), "HUB  10.0.0.1  its list of paused servers can't be read".to_string()),
    ] {
        w.list = Some(list);
        let found = lines(&w.check(60));
        assert!(found.len() == 2 && found[0].starts_with(&says) && found[1] == offline, "{found:?}");
    }
    w.list = None;
    let found = lines(&w.check_with(60, |plan| Plan { no_paused: true, ..plan }));
    assert!(found[0].contains("can't be read") && found[1] == offline, "{found:?}");
    assert_eq!(lines(&w.check(60)), [offline], "a hub without a list");
}

/// What counts is the hub's clock. The screens get the time by this client's.
#[test]
fn a_client_whose_clock_is_off() {
    let mut w = World::new("clock");
    w.hub_ahead = 120;
    w.reported(0, "healthy");
    w.paused(50);
    let c = w.check(60);
    assert_eq!((off(&c), c.paused["web03"].since), (vec![("web03", true)], START + (50 - 120) * 60));
    assert!(lines(&c).iter().all(|l| l.starts_with("CLOCK")), "{:?}", lines(&c));
}

/// Not copied by this check, so nothing new is known: it stays as it was.
#[test]
fn a_paused_server_that_was_not_reached() {
    let mut w = World::new("not-reached");
    let late = |mut plan: Plan| {
        plan.set_not_reached(vec!["web03".into()]);
        plan
    };
    w.reported(0, "not_healthy");
    w.check(5);
    w.paused(6);
    let c = w.check_with(20, late);
    assert!(lines(&c).contains(&ZFS.to_string()) && off(&c) == [("web03", false)], "{:?}", lines(&c));
    w.check(30);
    let c = w.check_with(40, late);
    assert_eq!((lines(&c), off(&c)), (vec![], vec![("web03", true)]));
    assert_eq!(w.log(), ["0 Appeared ZFS", "6 Appeared PAUSED"]);
}

#[test]
fn an_older_stix_passes_over_the_line() {
    let w = World::new("log");
    fs::create_dir_all(w.paths.log.parent().unwrap()).unwrap();
    fs::write(&w.paths.log, "# stix-problems/1\n2026-12-27T10:00:00Z\tappeared\tNOSUCH\tweb03\t-\tx\n").unwrap();
    assert_eq!(problemlog::last_open(&w.paths.log, Side::Servers).unwrap(), []);
}
