//! `docs/mockups/stix.md` is drawn by this code: the screens below, with placeholder
//! servers, at 150×42 and 120×36. The test fails when the drawing and the file differ;
//! `STIX_WRITE_MOCKUPS=1 cargo test mockups` writes the file again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use ratatui::crossterm::event::KeyCode;

use super::app::{App, Pane};
use super::desktops::DesktopsPage;
use super::look::Depth;
use super::pulse::Art;
use super::splash_tests::{self, asking};
use super::tests::{cached, key, screen, vitals};
use crate::check::{Check, Pause};
use crate::clock::{HubTime, Local};
use crate::desktops::{self, Desktop, Desktops, Seen};
use crate::fetch::{Cached, Fetched, HubError};
use crate::problemlog::{Entry, Event};
use crate::side::Side;
use crate::since::Since;
use crate::status::{self, HubView, ProblemKind, ServerView};

/// 2026-12-17 15:32 UTC; the placeholder screens run at UTC+2 (17:32).
const NOW: i64 = 1_797_521_520;

fn server(name: &str, age_min: u64, ips: &str, login: &str, edits: &[(&str, &str)]) -> Cached {
    let mut e: Vec<(&str, &str)> = vec![
        ("hostname", name),
        ("ips", ips),
        ("last_login", login),
        ("last_upgrade", "2026-12-14T06:00:00Z"),
        ("updates_available", "no"),
        ("uptime", "41d 2h"),
        ("sudo_recent", "admin 2026-12-17T14:11:00Z|admin 2026-12-17T14:14:00Z"),
    ];
    e.extend_from_slice(edits);
    cached(name, vitals("healthy-resolute.vitals", &e), age_min)
}

/// What one of them reports about its web pages: every kind of note.
const WEB_PAGES: [(&str, &str); 11] = [
    ("web_1_name", "Forgejo"),
    ("web_1_addr", "http://10.8.0.12:3000"),
    ("web_2_name", "CUPS"),
    ("web_2_addr", "http://localhost:631"),
    ("web_2_note", "local"),
    ("web_3_name", "Open WebUI"),
    ("web_3_addr", ""),
    ("web_3_note", "unknown"),
    ("web_4_name", "Router"),
    ("web_4_addr", "https://router.example.org/login"),
    ("web_4_note", "hand"),
];

/// Nine placeholder servers with most kinds of problem.
pub(super) fn sample() -> Check {
    let servers = vec![
        server("hub01", 1, "10.8.0.1", "admin 2026-12-17T07:05:00Z", &[]),
        server(
            "store01",
            2,
            "10.8.0.12 192.168.1.50",
            "admin 2026-12-17T12:22:00Z",
            &[
                &[
                    ("zfs", "not_healthy"),
                    ("smart", "warning"),
                    ("updates_available", "yes"),
                    ("uptime", "14d 3h"),
                    ("app_magvault", "problem"),
                    ("app_magvault_problems", "pool-02 drive EXAMPLE0001 failing"),
                ][..],
                &WEB_PAGES,
            ]
            .concat(),
        ),
        server(
            "gw02",
            2,
            "10.8.0.20 203.0.113.7",
            "admin 2026-12-17T14:10:00Z",
            &[("failed_logins", "14"), ("fail2ban", "banned 3"), ("uptime", "62d 9h"), ("home_pct", "48")],
        ),
        server(
            "build01",
            3,
            "10.8.0.31",
            "ci 2026-12-17T15:02:00Z",
            &[
                ("nproc", "8"),
                ("load", "19.5"),
                ("timestamp", "2026-12-19T10:20:00Z"),
                ("history_1_timestamp", "2026-12-19T10:10:00Z"),
                ("history_2_timestamp", "2026-12-19T10:00:00Z"),
                ("history_1_load", "18.2"),
                ("history_2_load", "17.9"),
                ("mem_used_pct", "93"),
                ("history_1_mem_used_pct", "92"),
                ("history_2_mem_used_pct", "95"),
                ("uptime", "5d 1h"),
            ],
        ),
        server(
            "media01",
            3,
            "10.8.0.40 192.168.1.60",
            "admin 2026-12-16T19:48:00Z",
            &[("failed_units", "jellyfin.service"), ("root_pct", "93")],
        ),
        server(
            "ai01",
            4,
            "10.8.0.55",
            "admin 2026-12-17T11:40:00Z",
            &[
                ("timestamp", "2026-12-19T10:20:00Z"),
                ("history_1_timestamp", "2026-12-19T10:10:00Z"),
                ("history_2_timestamp", "2026-12-19T10:00:00Z"),
                ("gpu_util", "91"),
                ("history_1_gpu_util", "88"),
                ("history_2_gpu_util", "90"),
                ("uptime", "3d 20h"),
            ],
        ),
        server("pve02", 26, "10.8.0.14 192.168.1.51", "admin 2026-12-09T18:11:00Z", &[("updates_available", "yes")]),
        server("nas01", 47, "10.8.0.16", "admin 2026-12-15T08:00:00Z", &[]),
        server("backup02", 15 * 60, "10.8.0.18", "none", &[]),
    ];
    let views: Vec<ServerView<'_>> = servers
        .iter()
        .map(|c| ServerView {
            name: &c.name,
            vitals: c.vitals.as_ref(),
            age: c.age,
            future: c.future,
            unreadable: None,
            // build01's clock runs 7 minutes fast.
            skew: (c.name == "build01").then_some(7 * 60 + 12),
            duplicate: None,
        })
        .collect();
    let mut problems = status::judge(HubView { address: "10.8.0.1", error: None }, &views);
    let listed: BTreeSet<_> = servers.iter().map(|c| c.name.clone()).collect();
    problems.extend(status::missing(&["web03".to_string()].into(), &listed));
    status::sort_stable(&mut problems);
    status::serious_first(&mut problems);
    let since: BTreeMap<_, _> = problems
        .iter()
        .map(|p| {
            let (k, s, sub) = p.identity();
            ((k, s.to_string(), sub.to_string()), appeared(k, s))
        })
        .collect();
    let fetched = all_fetched(servers, listed);
    Check { fetched, problems, since, silent: Vec::new(), paused: BTreeMap::new(), at: now(), log_error: None }
}

/// A fetch that went well, now.
fn all_fetched(servers: Vec<Cached>, listed: BTreeSet<String>) -> Fetched {
    Fetched {
        servers,
        hub_error: None,
        clock_offset: Some(0),
        hub_now: HubTime(now()),
        listed: Some(listed),
        paused: crate::paused::List::new(),
        warnings: Vec::new(),
    }
}

/// The same with three of them paused: one is off and had a problem, one was never heard from, and one still
/// has to be shut down. `calm` leaves out every problem.
pub(super) fn sample_paused(calm: bool) -> Check {
    let mut c = sample();
    let heard = crate::clock::epoch(now()) - 2 * 60;
    let pause = |t: &str, off: bool| Pause {
        since: crate::clock::parse_utc_iso(t).unwrap(),
        off,
        heard: (!off).then_some(heard),
    };
    c.paused = BTreeMap::from([
        ("backup02".into(), pause("2026-12-17T00:20:00Z", true)),
        ("gw02".into(), pause("2026-12-17T15:05:00Z", false)),
        ("web03".into(), pause("2026-11-11T08:00:00Z", true)),
    ]);
    let full = server("backup02", 15 * 60, "10.8.0.18", "none", &[("root_pct", "92")]);
    c.fetched.servers.iter_mut().filter(|s| s.name == "backup02").for_each(|s| *s = full.clone());
    let off = |p: &status::Problem| ["backup02", "web03"].contains(&p.server.as_str());
    c.problems.retain(|p| !calm && !off(p));
    c.silent = vec![status::Problem::new(ProblemKind::Disk, "backup02", "", "root disk 92% full")];
    let since = Since::parse("2026-12-15T04:10:00Z").unwrap();
    c.since.insert((ProblemKind::Disk, "backup02".into(), String::new()), since);
    c
}

/// Every server there is, switched off: one of them had a problem.
pub(super) fn sample_all_paused() -> Check {
    let mut c = sample_paused(true);
    c.fetched.servers.retain(|s| ["backup02", "gw02"].contains(&s.name.as_str()));
    c.paused.retain(|name, pause| {
        (pause.off, pause.heard) = (true, None);
        name != "web03"
    });
    c
}

/// The same without a problem, also none at a last report.
pub(super) fn sample_paused_well() -> Check {
    let mut c = sample_paused(true);
    c.silent.clear();
    let well = server("backup02", 15 * 60, "10.8.0.18", "none", &[]);
    c.fetched.servers.iter_mut().filter(|s| s.name == "backup02").for_each(|s| *s = well.clone());
    c
}

/// When each server's problems appeared.
fn appeared(kind: ProblemKind, server: &str) -> Since {
    let at = match server {
        // The samples say nothing about an app's records: the check's time.
        "store01" if kind == ProblemKind::App => "2026-12-17T15:10:00Z",
        "backup02" => "2026-12-16T10:31:00Z",
        "nas01" => "2026-12-17T14:58:00Z",
        "pve02" => "2026-12-17T15:22:00Z",
        "store01" => "2026-12-17T14:50:00Z",
        "media01" => "<=2026-12-17T14:40:00Z",
        "gw02" => "2026-12-17T15:05:00Z",
        _ => "2026-12-17T15:00:00Z",
    };
    Since::parse(at).unwrap()
}

/// Six placeholder desktops: three that report, two that are off, and one that never came.
pub(super) fn sample_desktops() -> Desktops {
    let desktop = |name: &str, age_min: u64, ip: &str, login: &str, edits: &[(&str, &str)]| {
        let sudo = [("sudo_recent", "none"), ("uptime", "0d 8h")];
        server(name, age_min, ip, login, &[&sudo[..], edits].concat())
    };
    let servers = vec![
        desktop("edit01", 1, "10.8.0.101", "user1 2026-12-17T07:02:00Z", &[("home_pct", "93")]),
        desktop(
            "edit02",
            2,
            "10.8.0.102",
            "user2 2026-12-17T06:44:00Z",
            &[("smart", "warning"), ("updates_available", "yes"), ("uptime", "2d 7h")],
        ),
        desktop(
            "sound01",
            6,
            "10.8.0.105 192.168.1.71",
            "admin 2026-12-17T12:20:00Z",
            &[
                &[
                    ("last_login_via", "ssh"),
                    ("failed_units", "jackd.service"),
                    ("failed_units_ignored", "cups.service"),
                    ("fail2ban", "banned 2"),
                ][..],
                &WEB_PAGES[2..5],
            ]
            .concat(),
        ),
        desktop(
            "grade01",
            4287,
            "10.8.0.110",
            "user2 2026-12-14T06:15:00Z",
            &[("zfs", "not_healthy"), ("last_upgrade", "2026-12-02T06:00:00Z")],
        ),
        desktop(
            "render03",
            52_340,
            "10.8.0.113",
            "user3 2026-11-10T07:30:00Z",
            &[("last_upgrade", "2026-11-08T06:00:00Z")],
        ),
    ];
    let row = |c: &Cached| {
        let then = NOW - i64::try_from(c.age.as_secs()).unwrap();
        let reports = c.age < status::FRESH_UNDER;
        let seen = if reports { Seen::Reporting(then) } else { Seen::Last(then) };
        Desktop { name: c.name.clone(), seen, open: usize::from(c.name == "grade01"), long_ago: c.name == "render03" }
    };
    let never = Desktop { name: "cut04".into(), seen: Seen::Never, open: 0, long_ago: false };
    let rows: Vec<Desktop> = servers.iter().map(row).chain([never]).collect();
    // edit02's clock runs 9 minutes slow.
    let judge = |c: &Cached| {
        let skew = (c.name == "edit02").then_some(-9 * 60);
        let view = ServerView { age: Duration::ZERO, skew, ..crate::check::view(c, HubTime(now())) };
        let mut found = status::judge(HubView { address: "", error: None }, &[view]);
        found.retain(|p| desktops::counts(p.kind));
        found
    };
    let of = |reports: bool| {
        let some = servers.iter().filter(|c| (c.age < status::FRESH_UNDER) == reports);
        let mut found: Vec<_> = some.flat_map(judge).collect();
        status::sort_stable(&mut found);
        status::serious_first(&mut found);
        found
    };
    let (problems, silent) = (of(true), of(false));
    let at = |kind: ProblemKind| match kind {
        ProblemKind::Smart => "2026-12-17T07:10:00Z",
        ProblemKind::Disk => "2026-12-16T10:31:00Z",
        ProblemKind::Unit => "2026-12-17T14:40:00Z",
        ProblemKind::Zfs => "2026-12-14T09:30:00Z",
        _ => "2026-12-17T15:20:00Z",
    };
    let since = problems.iter().chain(&silent).map(|p| {
        let (k, s, sub) = p.identity();
        ((k, s.to_string(), sub.to_string()), Since::parse(at(k)).unwrap())
    });
    let since = since.collect();
    let listed = servers.iter().map(|c| c.name.clone()).collect();
    let fetched = all_fetched(servers, listed);
    Desktops { rows, problems, silent, since, fetched, at: now(), log_error: None }
}

fn now() -> std::time::SystemTime {
    UNIX_EPOCH + Duration::from_secs(u64::try_from(NOW).unwrap_or(0))
}

fn entry(at: &str, ev: Event, kind: ProblemKind, server: &str, subject: &str, detail: &str) -> Entry {
    let at = Since::parse(at).unwrap();
    let side = Side::Servers;
    Entry { at, event: ev, side, kind, server: server.into(), subject: subject.into(), detail: detail.into() }
}

fn sample_log() -> Vec<Entry> {
    use Event::{Appeared as A, Resolved as R};
    use ProblemKind::{Gpu, Offline, Smart, Stale, Unit, Zfs};
    vec![
        entry("2026-12-16T21:10:00Z", A, Unit, "media01", "plex.service", "plex.service failed"),
        entry("2026-12-16T21:40:00Z", R, Unit, "media01", "plex.service", "plex.service failed"),
        entry("2026-12-17T09:22:00Z", A, Stale, "pve02", "", "no vitals for 16 min"),
        entry("2026-12-17T09:48:00Z", R, Stale, "pve02", "", "no vitals for 16 min"),
        entry("2026-12-17T12:02:00Z", A, Gpu, "ai01", "", "GPU 91% busy"),
        entry("2026-12-17T13:20:00Z", R, Gpu, "ai01", "", "GPU 91% busy"),
        entry("<=2026-12-17T14:40:00Z", A, Unit, "media01", "jellyfin.service", "jellyfin.service failed"),
        entry("2026-12-17T14:58:00Z", A, Offline, "nas01", "", "no vitals for 36 min"),
        entry("2026-12-17T14:50:00Z", A, Zfs, "store01", "", "a ZFS pool is not healthy"),
        entry("2026-12-17T14:50:00Z", A, Smart, "store01", "", "a drive reports a SMART failure"),
    ]
}

/// One whole check, as the loop runs it.
pub(super) fn checked(a: &mut App, c: &Check) {
    a.check_started();
    a.next_check = Some(a.now + 600);
    a.set_check(c);
    a.refreshing = false;
}

pub(super) fn sample_app() -> App {
    let mut a = App::new("10.8.0.1", Local { offset: 7200 }, NOW);
    a.machine = "laptop-1".into();
    checked(&mut a, &sample());
    a
}

/// The same on a client that reads the desktops too, with their page open.
pub(super) fn sample_with_desktops() -> App {
    let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
    a.set_desktops(&sample_desktops());
    a.on_key(key(KeyCode::Char('2')));
    a
}

/// A heading, what is drawn under it, and in what size.
pub(super) type Drawing = (String, App, u16, u16);

/// A server's row. The list is sorted, so its place depends on the names.
pub(super) fn row_of(a: &App, name: &str) -> usize {
    a.servers.iter().position(|s| s.name == name).unwrap()
}

/// Every screen in the file.
pub(super) fn screens() -> Vec<Drawing> {
    let mut out = Vec::new();
    for (w, h) in [(150, 42), (120, 36)] {
        let mut a = sample_app();
        a.prob_sel = 3;
        out.push((format!("Dashboard, {w}x{h}"), a.clone(), w, h));
        a.focus = Pane::Servers;
        a.srv_sel = row_of(&a, "gw02");
        a.on_key(key(KeyCode::Enter));
        out.push((format!("Server detail (Enter or d), {w}x{h}"), a.clone(), w, h));
        a.on_key(key(KeyCode::Esc));
        a.on_key(key(KeyCode::Char('l')));
        a.log = sample_log();
        out.push((format!("Full log (l), {w}x{h}"), a.clone(), w, h));
        a.on_key(key(KeyCode::Char('c')));
        if w == 150 {
            out.push((format!("Clear the log (c on the log screen), {w}x{h}"), a.clone(), w, h));
        }
    }
    let mut a = sample_app();
    a.focus = Pane::Servers;
    a.srv_sel = row_of(&a, "store01");
    a.on_key(key(KeyCode::Enter));
    out.push(("Server detail with an app and hardware problems, 120x36".into(), a.clone(), 120, 36));
    a.detail = Some("nas01".into());
    out.push(("Server detail of an offline server, 120x36".into(), a.clone(), 120, 36));
    let mut a = sample_app();
    a.focus = Pane::Servers;
    a.srv_sel = row_of(&a, "gw02");
    a.on_key(key(KeyCode::Char('p')));
    if let Some(p) = &mut a.ping {
        p.done = true;
        p.lines = [
            "PING 10.8.0.20 (10.8.0.20) 56(84) bytes of data.",
            "64 bytes from 10.8.0.20: icmp_seq=1 ttl=64 time=0.412 ms",
            "64 bytes from 10.8.0.20: icmp_seq=2 ttl=64 time=0.388 ms",
            "64 bytes from 10.8.0.20: icmp_seq=3 ttl=64 time=0.401 ms",
            "64 bytes from 10.8.0.20: icmp_seq=4 ttl=64 time=0.395 ms",
            "",
            "--- 10.8.0.20 ping statistics ---",
            "4 packets transmitted, 4 received, 0% packet loss, time 3004ms",
        ]
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| (*l).to_string())
        .collect::<Vec<_>>();
    }
    out.push(("Ping (p), 150x42".into(), a.clone(), 150, 42));
    let mut a = sample_app();
    a.on_key(key(KeyCode::F(1)));
    out.push(("Help (F1 or ?), 120x36, first page".into(), a.clone(), 120, 36));
    a.on_key(key(KeyCode::Char('a')));
    out.push(("About (a in help), 120x36".into(), a.clone(), 120, 36));
    let mut a = sample_app();
    a.focus = Pane::Servers;
    a.srv_sel = a.row_count() - 1;
    a.on_key(key(KeyCode::Enter));
    out.push(("Enter on an expected server without a file, 120x36".into(), a.clone(), 120, 36));
    let mut a = sample_app();
    checked(&mut a, &sample_paused(false));
    a.focus = Pane::Servers;
    a.srv_sel = a.row_count() - 1;
    out.push(("Dashboard with paused servers, 120x36".into(), a.clone(), 120, 36));
    a.srv_sel = row_of(&a, "backup02");
    a.on_key(key(KeyCode::Enter));
    out.push(("Server detail of a paused server, 120x36".into(), a.clone(), 120, 36));
    let mut a = sample_app();
    checked(&mut a, &sample_paused(true));
    out.push(("Paused servers, one with a problem, and no other, 120x36".into(), a.clone(), 120, 36));
    checked(&mut a, &sample_paused_well());
    out.push(("Paused servers and no problem, 120x36".into(), a.clone(), 120, 36));
    checked(&mut a, &sample_all_paused());
    out.push(("Every server paused, 120x36".into(), a.clone(), 120, 36));
    // The hub away: HUB plus the problems shown last time, as `check::run` builds it.
    let mut c = sample();
    let failure =
        HubError::Unreachable("ssh: connect to host 10.8.0.1 port 22: No route to host; Connection closed".into());
    let hub = status::judge(HubView { address: "10.8.0.1", error: Some(&failure.detail()) }, &[]);
    c.problems = status::with_last_shown(hub, c.problems.clone());
    status::serious_first(&mut c.problems);
    c.since.insert((ProblemKind::Hub, "10.8.0.1".into(), String::new()), Since::parse("2026-12-17T15:31:00Z").unwrap());
    c.fetched.hub_error = Some(failure);
    let mut a = sample_app();
    checked(&mut a, &c);
    out.push(("Hub unreachable, 120x36".into(), a.clone(), 120, 36));
    out.extend(desktops_screens());
    let mut a = sample_app();
    a.depth = Depth::NoColour;
    out.push(("Dashboard in a terminal without colours, 120x36".into(), a.clone(), 120, 36));
    out.push(("Terminal too small".into(), a.clone(), 100, 12));
    out
}

fn desktops_screens() -> Vec<Drawing> {
    let mut out: Vec<Drawing> = Vec::new();
    for (w, h) in [(150, 42), (120, 36)] {
        let mut a = sample_with_desktops();
        out.push((format!("Desktops page (2), {w}x{h}"), a.clone(), w, h));
        if w == 150 {
            continue;
        }
        a.on_key(key(KeyCode::Tab));
        a.select(3);
        out.push((format!("Desktops page, further down, {w}x{h}"), a.clone(), w, h));
        a.on_key(key(KeyCode::Enter));
        out.push((format!("Detail of a desktop that doesn't report, {w}x{h}"), a.clone(), w, h));
        a.on_key(key(KeyCode::Esc));
        a.select(2);
        a.on_key(key(KeyCode::Enter));
        out.push((format!("Detail of a desktop that reports, {w}x{h}"), a, w, h));
    }
    let mut found = sample_desktops();
    found.problems.clear();
    let mut a = sample_with_desktops();
    a.set_desktops(&Desktops { silent: Vec::new(), ..found.clone() });
    out.push(("Desktops page without problems, 120x36".into(), a, 120, 36));
    let mut a = sample_with_desktops();
    a.set_desktops(&found);
    out.push(("Desktops page while only a silent one had a problem, 120x36".into(), a, 120, 36));
    found.rows.retain(|d| !matches!(d.seen, Seen::Reporting(_)));
    found.fetched.servers.retain(|c| found.rows.iter().any(|d| d.name == c.name));
    let mut a = sample_with_desktops();
    a.set_desktops(&found);
    out.push(("Desktops page while none is reporting, 120x36".into(), a, 120, 36));
    let mut a = sample_with_desktops();
    a.on_key(key(KeyCode::Char('1')));
    out.push(("Dashboard of a client that reads desktops too, 120x36".into(), a, 120, 36));
    let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
    let nobody = Fetched { servers: Vec::new(), listed: Some(BTreeSet::new()), ..sample_desktops().fetched };
    let none = || Vec::new();
    let (since, at) = (BTreeMap::new(), now());
    a.set_desktops(&Desktops {
        rows: Vec::new(),
        problems: none(),
        silent: none(),
        since,
        fetched: nobody,
        at,
        log_error: None,
    });
    a.on_key(key(KeyCode::Char('2')));
    out.push(("Desktops page before any desktop has reported, 120x36".into(), a, 120, 36));
    out
}

const HEAD: &str = "\
# Vitalstatistix (stix) TUI mockups (ratatui)

> **Drawn by the code.** Every screen below is the real dashboard drawn into ratatui's test
> backend with placeholder servers (`src/tui/mockups.rs`); a test fails when the code and this
> file differ. After a deliberate change: `STIX_WRITE_MOCKUPS=1 cargo test mockups`.
> Colours do not show here. The marks carry the same: ✓ is green, ● blue, ! yellow, ✖ red, ○ and
> — grey. Values are bright, labels and times grey, borders dark. The pane in use has a blue border
> and title, or a double border in a terminal without colours, as in the last drawing. The selected
> row stands on a bar.

Behaviour source of truth is `docs/PLAN.md`; the help text is `share/help.txt`. Exception-only:
the Problems list shows only what is wrong; every server stays visible in the Servers pane.

## Layout

- **Header**, on every page: the page and what is open on it, on the dashboard with how many
  problems are serious (✖) and how many are warnings (!); then this computer's name, whether the
  hub can be reached, and when stix last checked and checks next. After a check that failed it
  shows the time of the last good one.
- **Foot line**, on every page: the keys that do something right now, the likeliest first. A
  message takes its place until the next key.
- **Hub:** the age of the hub's own file (the server whose IPs include the hub address), the
  problems of the hub machine itself, and what the HUB lines say. When the hub can't be reached
  or the check failed: why, that the last reports are still shown, and what to do.
- **Problems:** current problems only, the serious ones (✖) first, each group by kind, then
  server; an app's lines in the app's own order. SINCE is a time, or a date after 24 hours;
  \"<16:45\" and \"by 16 Dec\" when no older sample says that it wasn't there yet. Without a
  problem: how many servers reported.
- **Servers:** every server with a file, freshest first; four lines each, in columns that line up.
  After them, with a ! and not counted, the expected servers without one, by name.
- In both lists ▶ keeps its place while the other one is in use; the bar is on the one in use.
- A server that is paused on the hub is grey (○) in its usual place, with when that was; in yellow at the
  end of that line: how many problems it had at its last report, and the days once they are 30. While one
  had a problem there is no green tick (\"○ 1 paused with a problem\"), and Problems names it. Nor is there
  one when all are paused: then the header says \"— none reporting\". How many reported leaves them out.
- **Detail** (Enter or d, from either pane): every value of the server's file, its app health,
  recent sudo use (who and when, never the command) and its current problems, each in a pane. A
  value that is a problem has the mark of that problem. The values of a server that is offline,
  can't be read or was left out are all in grey, marks too, under a line with their time. The problems are there with all their
  text. The programs on it with a web
  page have a pane below that, when there are any. When the page is higher than the screen, the last row counts the lines that don't show.
- **Desktops** (2; 1 is the servers), only on a client that reads them: Problems of the desktops that
  are reporting, with two lines at the bottom about the others, and every desktop with a file, the last
  heard from first, then the expected ones that never reported. Silence is no problem: \"reporting\" is
  blue and \"last seen\" grey. In yellow at the end of that line: how many problems it had then, and the
  days once they are 30. A green tick only while one is
  reporting and no silent one had a problem (\"○ 1 silent with a problem\"); else \"— none yet\" or \"— none reporting\" in the header and a grey line in Problems. The
  readings of a silent one are grey, without that line. The header has both pages with their counts, the open one bold; each keeps its
  selection.
- **Log** (l or L): a table whose heads stay when it scrolls; long texts go on in the next line.
  The last noticed first, in local time; a problem found late can carry an
  earlier time than the line below it, or \"before\" one. c clears but keeps open
  problems (asks first), e exports to `~/stix-log-<date>-<time>.txt`, with -2, -3 …
  after the time when that is there.
- **Ping** (p, Servers pane or Detail): 4 packets to the server's first address, WireGuard first.
- **Help** (F1 or ?) and **About** (a in help).
- **Splash:** the first screen, for about 3 seconds or until any key, which does nothing else. The
  first check runs behind it. It shows once per login of the user, and never tells of a failure.
- Below 120x36 the screen says so instead of drawing, and only q and Ctrl-C do anything.

## Keys

| Key | Meaning |
|-----|---------|
| Esc | Back (detail, log, help, about); any key closes the ping overlay |
| Ctrl-C | Quit, from every page and window |
| q | Quit (dashboard only) |
| Up / Down / Home | Move in the focused pane; scroll a page (also PgUp / PgDn / End) |
| Tab / Left / Right | Switch panes |
| Enter / d | Detail |
| p | Ping |
| r | Check the hub now (also every 10 minutes) |
| 1 / 2 | Servers / Desktops, from the lists and the log; only with desktops |
| l / L | Log; there c clear, e export |
| F1 / ? | Help; there a About |
";

/// Stands for the version, so that a new version, or a nightly's own, changes no drawing.
const VERSION: &str = "X.Y.Z";

/// The About page's line as it is with [`VERSION`]; the frame stays where it is.
fn without_version(line: &str) -> String {
    let about = |version: &str| format!("Version    {version}, built from commit ");
    let parts = line.split_once(&about(env!("CARGO_PKG_VERSION")));
    let Some((start, end)) = parts.and_then(|(start, end)| Some((start, end.strip_suffix('│')?))) else {
        return line.to_string();
    };
    let text = format!("{start}{}{}", about(VERSION), end.trim_end());
    format!("{text:<w$}│", w = line.chars().count() - 1)
}

fn document() -> String {
    let mut doc = HEAD.to_string();
    for (title, a, w, h) in screens() {
        let s = screen(&a, w, h);
        let s = s.split('\n').map(without_version).collect::<Vec<_>>().join("\n");
        doc.push_str(&format!("\n## {title}\n\n```text\n{s}\n```\n"));
    }
    for (title, art, w, h) in [
        ("Splash, 120x36, while the hub is asked", Art::Braille, 120, 36),
        ("Splash, 150x42", Art::Braille, 150, 42),
        ("Splash on the Linux console, 120x36", Art::HalfBlocks, 120, 36),
        ("Splash without UTF-8, 120x36", Art::None, 120, 36),
    ] {
        let s = splash_tests::screen(&asking(), art, w, h);
        doc.push_str(&format!("\n## {title}\n\n```text\n{s}\n```\n"));
    }
    doc
}

#[test]
fn mockups() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/mockups/stix.md");
    let want = document();
    if std::env::var_os("STIX_WRITE_MOCKUPS").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    if have != want {
        let at = have.lines().zip(want.lines()).position(|(a, b)| a != b).unwrap_or(0);
        panic!(
            "docs/mockups/stix.md differs from the drawing at line {}:\n file: {:?}\n code: {:?}\n\
             If the change is meant, run: STIX_WRITE_MOCKUPS=1 cargo test mockups",
            at + 1,
            have.lines().nth(at).unwrap_or(""),
            want.lines().nth(at).unwrap_or("")
        );
    }
}
