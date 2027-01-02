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

/// What a server's file on the hub is.
#[derive(Debug, Clone)]
enum Sent {
    Text(String),
    /// Over the limit, so it isn't copied.
    Huge,
    Folder,
}

/// One client, and what its hub has.
struct World {
    dir: PathBuf,
    paths: Paths,
    /// The list, as the hub has it.
    list: Option<String>,
    /// Each server's report, and when it arrived.
    files: Vec<(&'static str, Sent, i64)>,
    /// Whether the listing tells when.
    times: bool,
    /// By so many seconds after the full minute a pause is set and a check runs.
    second: i64,
    expect: &'static str,
    /// The hub's clock against this client's, in minutes.
    hub_ahead: i64,
}

impl World {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("stix-paused-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let paths = Paths::under(&dir, None, None);
        Self { dir, paths, list: None, files: Vec::new(), times: true, second: 0, expect: "", hub_ahead: 0 }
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
        self.sent(minute, Sent::Text(healthy.lines().map(set).collect()));
    }

    /// A report that is cut off.
    fn broken(&mut self, minute: i64) {
        self.sent(minute, Sent::Text("schema=1\n".into()));
    }

    fn sent(&mut self, minute: i64, what: Sent) {
        self.files = vec![("web03", what, minute)];
    }

    fn paused(&mut self, minute: i64) {
        self.list = Some(format!("web03 {}\n", START + minute * 60 + self.second));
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
        for (name, what, then) in &self.files {
            let (mode, size) = match what {
                Sent::Text(_) => ("-rw-r-----", 900),
                Sent::Huge => ("-rw-r-----", 70_000),
                Sent::Folder => ("drwxr-x---", 1),
            };
            let time = if self.times { listed_time(*then, minute - self.hub_ahead) } else { "? ? ?".to_string() };
            listing += &format!("{mode} 1 999 988 {size} {time} /files/{name}.vitals\n");
        }
        if let Some(list) = &self.list {
            fs::write(inc.join(crate::paused::INCOMING), list).unwrap();
        }
        let plan = how(Plan::new(&listing, "/files", false, &Known::new()));
        for (name, what, then) in &self.files {
            if let (Sent::Text(text), true) = (what, plan.wanted().contains(name)) {
                let file = inc.join(format!("{name}.vitals"));
                fs::write(&file, text).unwrap();
                fs::File::options().write(true).open(&file).unwrap().set_modified(at(*then)).unwrap();
            }
        }
        let hub_now = Some(HubTime(at(minute) + Duration::from_secs(self.second.unsigned_abs())));
        let pulled = Pulled::Listed { plan, hub_now, unfinished: false };
        self.judge(pulled, minute)
    }

    fn away(&self, minute: i64) -> Check {
        self.judge(Pulled::Failed(HubError::Unreachable("away".into())), minute)
    }

    fn judge(&self, pulled: Pulled, minute: i64) -> Check {
        fs::create_dir_all(&self.paths.cache).unwrap();
        let now = at(minute - self.hub_ahead) + Duration::from_secs(self.second.unsigned_abs());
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

/// As sftp writes it, by the clock of the client: without the hour for what is ahead of that.
fn listed_time(minute: i64, now: i64) -> String {
    let time = clock::utc_iso(clock::epoch(at(minute)));
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!(
        "{} {} {}",
        month[time[5..7].parse::<usize>().unwrap() - 1],
        time[8..10].trim_start_matches('0'),
        if minute > now { &time[..4] } else { &time[11..16] }
    )
}

/// A check whose time ran out before this server's turn.
fn late(mut plan: Plan) -> Plan {
    plan.set_not_reached(vec!["web03".into()]);
    plan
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

/// This client's clock is behind, so sftp leaves out the hour of what just came: that isn't the file from before.
#[test]
fn a_client_whose_clock_is_behind() {
    for (behind, what) in [(1, Sent::Huge), (2, Sent::Huge), (3, Sent::Folder), (5, Sent::Huge), (600, Sent::Huge)] {
        let mut w = World::new("behind");
        w.hub_ahead = behind;
        w.reported(0, "healthy");
        w.paused(5);
        assert_eq!(off(&w.check(40)), [("web03", true)], "a copied file has its time");
        for minute in (100..700).step_by(10) {
            w.sent(minute, what.clone());
            let c = w.check(minute + 1);
            assert_eq!(off(&c), [], "{what:?} at {minute}, {behind} min behind");
        }
        // Paused anew and off: once the listing has the hour again, it is known.
        // Hours behind, that takes as long, and until then it isn't hidden.
        w.paused(700);
        assert_eq!(off(&w.check(720)).is_empty(), behind > 30, "{behind} min behind");
        assert_eq!(off(&w.check(690 + behind + 20)), [("web03", true)], "{behind} min behind");
    }
}

/// A report that arrives between the listing and the copy has the time of the copy.
#[test]
fn a_report_that_is_newer_than_the_listing() {
    let mut w = World::new("newer");
    w.reported(0, "healthy");
    w.paused(5);
    w.check(40);
    w.reported(100, "healthy");
    let before = |mut plan: Plan| {
        plan.times.insert("web03".into(), listed_time(0, 100));
        plan
    };
    assert_eq!(off(&w.check_with(101, before)), []);
}

/// Not copied by this check, so nothing new is known: it stays as it was.
#[test]
fn a_paused_server_that_was_not_reached() {
    let mut w = World::new("not-reached");
    w.reported(0, "not_healthy");
    w.check(5);
    w.paused(6);
    w.times = false;
    let c = w.check_with(20, late);
    assert!(lines(&c).contains(&ZFS.to_string()) && off(&c) == [("web03", false)], "{:?}", lines(&c));
    w.times = true;
    assert_eq!(off(&w.check_with(21, late)), [("web03", true)], "the listing tells that nothing came");
    w.times = false;
    w.check(30);
    let c = w.check_with(40, late);
    assert_eq!((lines(&c), off(&c)), (vec![], vec![("web03", true)]));
    assert_eq!(w.log(), ["0 Appeared ZFS", "6 Appeared PAUSED"]);
}

/// It is back after the hour, and nothing that it sends can be read: that ends the pause as well.
#[test]
fn a_server_that_comes_back_unreadable() {
    for (n, what) in [Sent::Text("schema=1\n".into()), Sent::Huge, Sent::Folder].into_iter().enumerate() {
        let mut w = World::new(&format!("unreadable-{n}"));
        w.reported(0, "healthy");
        w.paused(5);
        assert_eq!(off(&w.check(40)), [("web03", true)]);
        w.sent(100, what.clone());
        for minute in [101, 111, 121] {
            let c = w.check(minute);
            assert_eq!(off(&c), [], "{what:?} at {minute}");
            assert!(lines(&c)[0].starts_with("OFFLINE  web03"), "{:?}", lines(&c));
        }
        assert_eq!(off(&w.away(131)), [], "{what:?}, and the hub away");
        // Nothing tells when it came.
        w.list = Some(format!("web03 {}\n", START + 90 * 60));
        w.times = false;
        let none = matches!(what, Sent::Text(_));
        assert_eq!(off(&w.check(141)).is_empty(), !none, "{what:?}");
    }
}

/// Reports that can't be read are reports: the server isn't off.
#[test]
fn unreadable_reports_in_the_first_hour() {
    for what in [Sent::Text("schema=1\n".into()), Sent::Huge] {
        let mut w = World::new("first-hour");
        w.reported(0, "healthy");
        w.check(5);
        w.paused(6);
        for minute in [10, 20, 30, 40, 50] {
            w.sent(minute, what.clone());
            let c = w.check(minute + 2);
            assert_eq!(off(&c), [("web03", false)], "{what:?} at {minute}");
            assert_eq!(c.paused["web03"].heard.map(|t| (t - START) / 60), Some(minute), "{what:?}");
            assert_eq!(minute < 15, lines(&c).is_empty(), "{:?}", lines(&c));
        }
        // And shut down: now it is silent.
        assert_eq!(off(&w.check(70)), [("web03", true)]);
    }
}

/// The pause is over and this check didn't copy the file, or the hub is away: it was silent, and it is said.
#[test]
fn a_pause_that_ends_without_a_copy() {
    for times in [true, false] {
        let mut w = World::new("no-copy");
        w.reported(0, "not_healthy");
        w.check(3);
        w.paused(5);
        w.check(40);
        w.times = times;
        w.list = Some(String::new());
        let c = w.check_with(50, late);
        assert_eq!((lines(&c), off(&c)), (vec!["OFFLINE  web03  no vitals for 50 min".into()], vec![]), "{times}");
        assert_eq!(kinds_open(&w), ["ZFS", "OFFLINE"]);
        let said = lines(&w.away(60));
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[1].starts_with("OFFLINE  web03"), "{said:?}");
    }
    // The listing tells that it reports again.
    let mut w = World::new("no-copy-fresh");
    w.reported(0, "not_healthy");
    w.check(3);
    w.paused(5);
    w.check(40);
    w.reported(108, "not_healthy");
    assert_eq!(lines(&w.check_with(110, late)), [ZFS]);
    // Only the kept list is gone, with the hub away.
    let mut w = World::new("no-list");
    w.reported(0, "healthy");
    w.paused(5);
    w.check(40);
    fs::remove_file(w.paths.cache.join(crate::paused::INCOMING)).unwrap();
    assert!(lines(&w.away(50))[1].starts_with("OFFLINE  web03"));
}

/// The times in the list that is kept for while the hub is away are looked at as well.
#[test]
fn a_kept_list_with_a_wrong_time() {
    let mut w = World::new("kept");
    w.reported(0, "healthy");
    w.paused(5);
    w.check(40);
    for (time, paused) in [(i64::MAX, 0), (START + 3 * 24 * 3600, 0), (START + 300, 1)] {
        fs::write(w.paths.cache.join(crate::paused::INCOMING), format!("web03 {time}\n")).unwrap();
        assert_eq!(off(&w.away(50)).len(), paused, "{time}");
    }
}

/// A file that is dated ahead says nothing about silence, until it has stayed the same for long enough.
#[test]
fn a_paused_server_dated_ahead() {
    let mut w = World::new("ahead");
    w.reported(20, "healthy");
    w.paused(5);
    assert_eq!(off(&w.check(10)), [("web03", false)]);
    assert_eq!(off(&w.check(20)), [("web03", false)]);
    assert_eq!(off(&w.check(26)), [("web03", true)]);
    w.broken(60);
    assert_eq!(off(&w.check(50)), [("web03", false)], "of a file that can't be read nobody knows");
}

#[test]
fn a_pause_hides_only_silence() {
    made_up_checks(1000, 20_270_102);
}

/// `cargo test --release a_pause_in_10000_checks -- --ignored`.
#[test]
#[ignore = "takes half a minute"]
fn a_pause_in_10000_checks() {
    made_up_checks(10_000, 1);
}

/// Checks of made-up days against a simple model of them: a pause hides only silence, and whatever it hides or
/// stops hiding is said.
fn made_up_checks(n: i64, mut seed: u64) {
    let end_of_day = |minute: i64| (START / 60 + minute).div_euclid(24 * 60) * 24 * 60 + 24 * 60 - 1 - START / 60;
    let mut random = |n: i64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        i64::try_from((seed >> 33) % u64::try_from(n).unwrap()).unwrap()
    };
    let (mut checks, mut times_off, mut ends) = (0, 0, 0);
    while checks < n {
        let mut w = World::new(&format!("model-{n}"));
        // Then the minutes of the listing and the seconds of a file say the same.
        w.second = 59;
        w.hub_ahead = random(6);
        w.reported(0, "healthy");
        w.check(1);
        let (mut minute, mut arrived, mut pause) = (1, 0, None::<i64>);
        // What this client knows: the newest file it took in, if it knows when that came; the list; was it off.
        let (mut taken, mut kept, mut was_off) = (Some(0), None::<i64>, false);
        let mut story = Vec::new();
        for _ in 0..50 {
            minute += 1 + random(25);
            match random(8) {
                0 => (pause, _) = (Some(minute), w.paused(minute)),
                1 => (pause, w.list) = (None, Some(String::new())),
                _ => {}
            }
            minute += random(20);
            let came = random(9);
            if came < 5 {
                arrived = minute;
                match came {
                    0 | 1 => w.reported(minute, "healthy"),
                    2 => w.broken(minute),
                    3 => w.sent(minute, Sent::Huge),
                    _ => w.sent(minute, Sent::Folder),
                }
                minute += random(4);
            }
            w.times = random(4) != 0;
            let (away, not_reached) = (random(6) == 0, random(4) == 0);
            let c = match (away, not_reached) {
                (true, _) => w.away(minute),
                (false, true) => w.check_with(minute, late),
                (false, false) => w.check(minute),
            };
            checks += 1;
            let sent = match &w.files[0].1 {
                Sent::Text(_) => "text",
                Sent::Huge => "huge",
                Sent::Folder => "folder",
            };
            let times = w.times;
            story.push(format!(
                "{minute}: pause {pause:?}, {sent} from {arrived}, times {times}, away {away}, not reached {not_reached}, behind {}",
                w.hub_ahead
            ));

            let copied = !not_reached && matches!(w.files[0].1, Sent::Text(_));
            // Without the hour it can be as late as the end of the day.
            let no_hour = !copied && arrived > minute - w.hub_ahead;
            let came = if no_hour { end_of_day(arrived) } else { arrived };
            if !away && !not_reached {
                taken = (copied || w.times).then_some(came);
            }
            let known = if !away && w.times { Some(came) } else { taken };
            let over = |since: i64| known.is_some_and(|t| t > since + 60);
            let list = if away { kept } else { pause }.filter(|since| !over(*since));
            kept = list;
            let asked = !away && (w.times || !not_reached);
            let want = list.is_some() && known.is_some_and(|t| if asked { minute - t >= 15 } else { was_off });
            let is_off = c.paused.get("web03").is_some_and(|p| p.off);
            let says = || format!("{}\n{:?}\n{:?}", story.join("\n"), lines(&c), w.log());
            assert_eq!(is_off, want, "{}", says());
            // Whatever the model: nothing that came within the last minutes is hidden.
            assert!(!(is_off && asked && minute - arrived < 15), "{}", says());
            let said = c.problems.iter().any(|p| p.server == "web03");
            assert!(!(is_off && said), "{}", says());
            if was_off && !is_off {
                ends += 1;
                let quiet = known.is_none_or(|t| minute - t > 35);
                assert!(said || !quiet, "{}", says());
            }
            if asked && !not_reached && !is_off && minute - arrived > 35 {
                assert!(said, "{}", says());
            }
            let open = kinds_open(&w);
            assert_eq!(open.contains(&"PAUSED"), is_off, "{}", says());
            assert!(!(is_off && open.contains(&"OFFLINE")), "{}", says());
            times_off += i64::from(is_off);
            was_off = is_off;
        }
    }
    assert!(times_off > n / 10 && ends > n / 40, "{times_off} times off, {ends} ends");
}

#[test]
fn an_older_stix_passes_over_the_line() {
    let w = World::new("log");
    fs::create_dir_all(w.paths.log.parent().unwrap()).unwrap();
    fs::write(&w.paths.log, "# stix-problems/1\n2026-12-27T10:00:00Z\tappeared\tNOSUCH\tweb03\t-\tx\n").unwrap();
    assert_eq!(problemlog::last_open(&w.paths.log, Side::Servers).unwrap(), []);
}
