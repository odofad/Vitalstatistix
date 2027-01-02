//! Dashboard tests: drawn into ratatui's test backend at the mockup sizes
//! (120×36 and 150×42), plus the keys.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;

use super::app::{Action, App, Message, Pane, Screen};
use super::marks::Mark;
use super::view::draw;
use crate::check::Check;
use crate::clock::{HubTime, Local};
use crate::fetch::{Cached, Fetched, HubError};
use crate::since::Since;
use crate::status::{self, HubView, Problem, ProblemKind, ServerView, State};
use crate::vitals::Vitals;

/// 2026-12-19 13:46:00 UTC; the screen runs at UTC+2.
const NOW: i64 = 1_797_687_960;
const MIN: u64 = 60;

/// A real fixture with some values replaced (or added, before `history_count`).
pub(super) fn vitals(name: &str, edits: &[(&str, &str)]) -> Vitals {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    let mut text = fs::read_to_string(p).unwrap();
    for (k, v) in edits {
        let prefix = format!("{k}=");
        match text.lines().find(|l| l.starts_with(&prefix)).map(str::to_string) {
            Some(old) => text = text.replacen(&format!("{old}\n"), &format!("{k}={v}\n"), 1),
            None => text = text.replacen("history_count=", &format!("{k}={v}\nhistory_count="), 1),
        }
    }
    Vitals::parse(&text).unwrap()
}

pub(super) fn cached(name: &str, v: Vitals, age_min: u64) -> Cached {
    Cached {
        name: name.into(),
        vitals: Some(v),
        age: Duration::from_secs(age_min * MIN),
        ahead: Duration::ZERO,
        future: None,
        unreadable: None,
        broken_ago: None,
        newest: None,
        newest_asked: false,
        duplicate: None,
        left_out: false,
    }
}

/// The testbed: the hub, one server with a failed unit, one stale server.
fn testbed(hub_error: Option<&str>) -> Check {
    let servers = vec![
        cached(
            "hub01-ex",
            vitals("healthy-resolute.vitals", &[("ips", "10.0.0.1 10.0.0.20"), ("updates_available", "no")]),
            2,
        ),
        cached(
            "node01.local",
            vitals(
                "failed-unit.vitals",
                &[
                    ("ips", "10.0.0.2 10.0.0.21"),
                    ("last_login", "ubuntu 2026-12-19T13:40:00Z"),
                    ("last_upgrade", "2026-12-18T09:00:00Z"),
                ],
            ),
            1,
        ),
        cached("node02.local", vitals("healthy-resolute.vitals", &[("ips", "10.0.0.3")]), 20),
    ];
    let views: Vec<ServerView<'_>> = servers
        .iter()
        .map(|c| ServerView {
            name: &c.name,
            vitals: c.vitals.as_ref(),
            age: c.age,
            future: c.future,
            unreadable: None,
            skew: None,
            duplicate: None,
        })
        .collect();
    let hub_failure = hub_error.map(|r| HubError::Unreachable(r.to_string()));
    let detail = hub_failure.as_ref().map(HubError::detail);
    let problems = status::judge(HubView { address: "10.0.0.1", error: detail.as_deref() }, &views);
    let mut since = BTreeMap::new();
    for p in &problems {
        let (k, s, sub) = p.identity();
        since.insert((k, s.to_string(), sub.to_string()), Since::parse("2026-12-19T13:45:43Z").unwrap());
    }
    let fetched = Fetched {
        servers,
        hub_error: hub_failure,
        clock_offset: Some(0),
        hub_now: HubTime(UNIX_EPOCH + Duration::from_secs(u64::try_from(NOW).unwrap())),
        listed: None,
        paused: crate::paused::List::new(),
        warnings: Vec::new(),
    };
    Check {
        fetched,
        problems,
        since,
        silent: Vec::new(),
        paused: BTreeMap::new(),
        at: UNIX_EPOCH + Duration::from_secs(u64::try_from(NOW).unwrap()),
        log_error: None,
    }
}

fn app(c: &Check) -> App {
    let mut a = App::new("10.0.0.1", Local { offset: 7200 }, NOW);
    super::mockups::checked(&mut a, c);
    a
}

pub(super) fn drawn(a: &App, w: u16, h: u16) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

pub(super) fn screen(a: &App, w: u16, h: u16) -> String {
    let buf = drawn(a, w, h);
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>().trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn said(a: &App) -> Option<&str> {
    a.message.as_ref().map(|m| m.text.as_str())
}

pub(super) fn key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

#[test]
fn dashboard_at_both_mockup_sizes() {
    let a = app(&testbed(None));
    for (w, h) in [(150, 42), (120, 36)] {
        let s = screen(&a, w, h);
        for want in [
            " stix   Servers ! 2   ",
            "   ● hub reachable   ✓ checked 15:46   next 15:56",
            "╭─ Hub ─",
            "│ hub01-ex file  ✓ fresh   2 min ago ",
            "│ Hub problems   none ",
            "╭─ Problems 2 ─",
            "│     KIND   SERVER        PROBLEM  ",
            "  SINCE │",
            "│ ▶ ! STALE  node02.local  no vitals for 20 min ",
            "│   ! UNIT   node01.local  stix-fail.service failed ",
            "│ Current problems only. Resolved ones are in the log. ",
            "╭─ Servers 3 ─",
            "│ ▶ node01.local ✓ fresh    15:45   1 min ago ",
            "│   Address      10.0.0.2  10.0.0.21 ",
            "│   Up           0d 0h     Login  ubuntu  19 Dec 15:40 ",
            "│   Upgraded     18 Dec 2026   ! updates waiting ",
            "│   node02.local ! stale    15:26   20 min ago ",
            "\n Enter details   Tab servers   l log   r check now   F1 all keys   q quit",
        ] {
            assert!(s.contains(want), "{w}x{h} lacks {want:?}:\n{s}");
        }
        assert!(s.contains(" 15:45 │"), "{w}x{h}: since when, at both sizes:\n{s}");
        assert!(!s.contains("==="), "{s}");
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines.len(), usize::from(h));
        assert!(lines.iter().all(|l| l.chars().count() <= usize::from(w)));
    }
}

#[test]
fn unknown_upgrade_date_and_waiting_updates_read_as_two_facts() {
    let a = app(&testbed(None));
    let s = screen(&a, 150, 42);
    // node02.local's fixture has no last upgrade but updates waiting.
    assert!(s.contains("Upgraded     — unknown     ! updates waiting"), "{s}");
    assert!(!s.contains("unknown  (updates"), "{s}");
}

#[test]
fn servers_freshest_first() {
    let a = app(&testbed(None));
    let names: Vec<&str> = a.servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["node01.local", "hub01-ex", "node02.local"]);
}

#[test]
fn unreachable_hub_shows_its_reason() {
    let reason = "ssh: connect to host 10.0.0.1 port 22: No route to host; scp: Connection closed";
    let a = app(&testbed(Some(reason)));
    let s = screen(&a, 150, 42);
    assert!(s.contains("✖ The hub 10.0.0.1 can't be reached. "), "{s}");
    assert!(s.contains("No route to host"), "{s}");
    assert!(s.contains("HUB"), "{s}");
}

#[test]
fn before_the_first_check() {
    let a = App::new("10.0.0.1", Local { offset: 0 }, NOW);
    let s = screen(&a, 120, 36);
    assert!(s.contains("● checking 10.0.0.1"), "{s}");
    assert!(s.contains("Problems 0"), "{s}");
}

/// A first check that was lost isn't running any more.
#[test]
fn after_a_lost_first_check() {
    let mut a = App::new("10.0.0.1", Local { offset: 0 }, NOW);
    a.error = Some("the check stopped (src/pull.rs:7): x".into());
    let s = screen(&a, 120, 36);
    assert!(!s.contains("checking"), "{s}");
    assert_eq!(s.matches("○ not checked yet").count(), 2, "the Hub box says why: {s}");
    assert!(s.contains("✖ The check stopped (src/pull.rs:7): x "), "{s}");
}

#[test]
fn too_small_says_so() {
    let a = app(&testbed(None));
    let s = screen(&a, 100, 30);
    assert!(s.contains("The terminal is 100×30; stix needs at least 120×36."), "{s}");
}

#[test]
fn keys_move_switch_and_quit() {
    let mut a = app(&testbed(None));
    assert_eq!(a.focus, Pane::Problems);
    assert_eq!(a.on_key(key(KeyCode::Down)), None);
    assert_eq!(a.prob_sel, 1);
    a.on_key(key(KeyCode::Down));
    assert_eq!(a.prob_sel, 1, "stops at the last problem");
    a.on_key(key(KeyCode::Tab));
    assert_eq!(a.focus, Pane::Servers);
    a.on_key(key(KeyCode::Down));
    a.on_key(key(KeyCode::Down));
    a.on_key(key(KeyCode::Down));
    assert_eq!(a.srv_sel, 2);
    a.on_key(key(KeyCode::Up));
    assert_eq!(a.srv_sel, 1);
    a.on_key(key(KeyCode::Left));
    assert_eq!(a.focus, Pane::Problems);
    assert_eq!(a.on_key(key(KeyCode::Char('r'))), Some(Action::Refresh));
    assert_eq!(a.on_key(key(KeyCode::Char('q'))), Some(Action::Quit));
    let s = screen(&a, 150, 42);
    assert!(s.contains("▶ ! UNIT"), "{s}");
}

#[test]
fn selection_follows_the_server_across_checks() {
    let c = testbed(None);
    let mut a = app(&c);
    a.focus = Pane::Servers;
    a.srv_sel = 2;
    assert_eq!(a.servers[2].name, "node02.local");
    a.set_check(&c);
    assert_eq!(a.servers[a.srv_sel].name, "node02.local");
}

#[test]
fn ages_tick_between_checks() {
    let mut a = app(&testbed(None));
    a.now = NOW + 17 * 60;
    let s = screen(&a, 150, 42);
    assert!(s.contains("node01.local ! stale    15:45   18 min ago "), "{s}");
}

/// The state shown for node01.local, whose copy is dated `ahead_min` in the future, with or
/// without an open CLOCK problem.
fn state_of_future_file(ahead_min: u64, clock_open: bool, left_out: bool, hub_error: Option<&str>) -> State {
    let mut c = testbed(hub_error);
    let s = &mut c.fetched.servers[1];
    (s.age, s.ahead, s.left_out) = (Duration::ZERO, Duration::from_secs(ahead_min * MIN), left_out);
    s.future = (ahead_min > 0).then_some(status::Future { ahead: s.ahead, seen_for: Duration::ZERO });
    if clock_open {
        c.problems.push(Problem::new(ProblemKind::Clock, "node01.local", "", "worded in any way"));
    }
    let a = app(&c);
    a.state(a.servers.iter().find(|s| s.name == "node01.local").unwrap())
}

#[test]
fn a_server_with_a_future_file_is_not_fresh() {
    let away = Some("Connection timed out");
    assert_eq!(state_of_future_file(12, true, false, None), State::Stale);
    // It wasn't judged this time: the open problem says it was stale, and still is.
    assert_eq!(state_of_future_file(12, true, true, None), State::Stale, "left out");
    assert_eq!(state_of_future_file(12, true, false, away), State::Stale, "hub away");
    // Shown as fresh before, so that stays; and a clock that is off makes no row stale.
    assert_eq!(state_of_future_file(12, false, true, None), State::Fresh, "left out");
    assert_eq!(state_of_future_file(0, true, false, None), State::Fresh, "the server's own clock");
    assert_eq!(state_of_future_file(0, true, true, away), State::Fresh, "the server's own clock");
    let mut c = testbed(None);
    let s = &mut c.fetched.servers[1];
    (s.age, s.ahead) = (Duration::ZERO, Duration::from_secs(12 * MIN));
    s.future = Some(status::Future { ahead: s.ahead, seen_for: Duration::ZERO });
    c.problems.push(Problem::new(ProblemKind::Clock, "node01.local", "", "x"));
    let s = screen(&app(&c), 150, 42);
    assert!(s.contains("node01.local ! stale    15:58   in the future "), "its own time, not now: {s}");
}

#[test]
fn a_left_out_server_keeps_its_last_state() {
    let mut c = testbed(None);
    let i = c.fetched.servers.iter().position(|s| s.name == "node02.local").unwrap();
    c.fetched.servers[i].age = Duration::from_secs(24 * 3600);
    c.fetched.servers[i].left_out = true;
    // testbed() judged it stale, and that problem is still in the list.
    let a = app(&c);
    let row = a.servers.iter().find(|s| s.name == "node02.local").unwrap();
    assert_eq!(a.state(row), crate::status::State::Stale, "a day old, but not offline");
}

fn press(a: &mut App, keys: &[KeyCode]) -> Vec<Action> {
    keys.iter().filter_map(|k| a.on_key(key(*k))).collect()
}

#[test]
fn f1_opens_help_a_opens_about_esc_goes_back() {
    let mut a = app(&testbed(None));
    press(&mut a, &[KeyCode::F(1)]);
    assert_eq!(a.screen, Screen::Help);
    let s = screen(&a, 150, 42);
    for want in ["Servers > Help", "╭─ Help ─", "stix in a nutshell", "a about stix", "Esc back"] {
        assert!(s.contains(want), "help lacks {want:?}:\n{s}");
    }
    press(&mut a, &[KeyCode::Char('a')]);
    assert_eq!(a.screen, Screen::About);
    let s = screen(&a, 150, 42);
    for want in ["About stix", "V I T A L S T A T I S T I X", "Apache License 2.0", "Rust crates", "OpenSSH"] {
        assert!(s.contains(want), "about lacks {want:?}:\n{s}");
    }
    press(&mut a, &[KeyCode::Esc]);
    assert_eq!(a.screen, Screen::Help);
    press(&mut a, &[KeyCode::Esc]);
    assert_eq!(a.screen, Screen::Dashboard);
    press(&mut a, &[KeyCode::Char('?')]);
    assert_eq!(a.screen, Screen::Help);
    assert!(press(&mut a, &[KeyCode::Char('q')]).is_empty(), "q quits only on the dashboard");
}

#[test]
fn about_is_the_logo_and_the_text_as_one_centred_block() {
    let logo = crate::about::LOGO.map(str::to_string);
    let text: Vec<String> = logo.into_iter().chain([String::new()]).chain(crate::about::short()).collect();
    let block = text.iter().map(|l| ratatui::text::Line::raw(l.as_str()).width()).max().unwrap();
    for (w, h) in [(120, 36), (150, 42)] {
        let mut a = app(&testbed(None));
        press(&mut a, &[KeyCode::F(1), KeyCode::Char('a')]);
        let s = screen(&a, w, h);
        // Inside the border, between the header and the foot line.
        let (inner_w, inner_h) = (usize::from(w) - 2, usize::from(h) - 5);
        let (left, top) = ((inner_w - block) / 2, (inner_h - text.len()) / 2);
        let rows: Vec<String> = s.lines().skip(3).map(|l| l.chars().skip(1).take(inner_w).collect()).collect();
        assert!(rows[..top].iter().all(|r| r.trim().is_empty()), "{w}x{h}:\n{s}");
        for (row, line) in rows[top..].iter().zip(&text) {
            assert_eq!(row.trim_end(), format!("{}{line}", " ".repeat(left)).trim_end(), "{w}x{h}");
        }
    }
}

#[test]
fn about_that_does_not_fit_starts_at_the_edge_and_scrolls() {
    let lines = |n: usize, w: usize| (0..n).map(|i| ratatui::text::Line::raw(format!("{i:<w$}"))).collect::<Vec<_>>();
    let text = |l: &ratatui::text::Line| l.to_string();
    let wide = super::pages::centred_block(lines(2, 90), 80, 10);
    assert_eq!(text(&wide[4]).len(), 90, "no left pad when the block is wider");
    let tall = super::pages::centred_block(lines(30, 10), 80, 10);
    assert_eq!((tall.len(), text(&tall[0]).trim()), (30, "0"), "no top pad and no dead line when it is taller");
    assert!(text(&tall[0]).starts_with(&" ".repeat(35)));
}

#[test]
fn every_help_line_fits_the_narrow_page() {
    let help = include_str!("../../share/help.txt");
    for l in help.lines() {
        assert!(l.chars().count() <= 112, "too long for 120 columns: {l}");
    }
}

#[test]
fn detail_shows_the_selected_server() {
    let mut a = app(&testbed(None));
    a.focus = Pane::Servers;
    press(&mut a, &[KeyCode::Enter]);
    assert_eq!((a.screen, a.detail.as_deref()), (Screen::Detail, Some("node01.local")));
    for (w, h) in [(150, 42), (120, 36)] {
        let s = screen(&a, w, h);
        for want in [
            "Servers > node01.local ",
            "│ Hostname        test-a ",
            "│ State           ✓ fresh ",
            "│ Load            0.74   1 core ",
            "│ Failed units    ! stix-fail.service ",
            "│ Last login      ubuntu   19 Dec 2026 15:40 ",
            "╭─ Recent sudo ─",
            "╭─ Problems 1 ─",
            "stix-fail.service failed",
        ] {
            assert!(s.contains(want), "{w}x{h} detail lacks {want:?}:\n{s}");
        }
    }
    press(&mut a, &[KeyCode::Esc]);
    assert_eq!(a.screen, Screen::Dashboard);
    // From the Problems pane, Enter opens the problem's server.
    a.focus = Pane::Problems;
    a.prob_sel = 0;
    press(&mut a, &[KeyCode::Char('d')]);
    assert_eq!(a.detail.as_deref(), Some("node02.local"));
}

#[test]
fn detail_shows_a_home_disk_of_its_own() {
    for (home, want) in [(None, ""), (Some("100"), "✖ 100 %"), (Some("unknown"), "— unknown")] {
        let file = if home.is_some() { "separate-home.vitals" } else { "hung-zpool.vitals" };
        let v =
            vitals(file, &[("root_pct", "16"), ("home_pct", home.unwrap_or("0"))][..1 + usize::from(home.is_some())]);
        let mut c = testbed(None);
        c.fetched.servers = vec![cached("a", v, 1)];
        c.problems.clear();
        let mut a = app(&c);
        a.focus = Pane::Servers;
        press(&mut a, &[KeyCode::Enter]);
        for (w, h) in [(120, 36), (150, 42)] {
            let s = screen(&a, w, h);
            assert!(s.contains("│ Root disk       16 % "), "{w}x{h}: {s}");
            assert_eq!(s.contains(&format!("│ Home disk       {want} ")), home.is_some(), "{w}x{h}: {s}");
        }
    }
}

/// A log line's columns stay apart, also when a name fills its own.
#[test]
fn a_long_name_in_the_log_keeps_its_distance() {
    let mut a = app(&testbed(None));
    a.log = vec![crate::problemlog::Entry {
        at: Since::parse("2026-12-19T13:46:00Z").unwrap(),
        event: crate::problemlog::Event::Appeared,
        side: crate::side::Side::Servers,
        kind: ProblemKind::App,
        server: "s".repeat(20),
        subject: "resolve-sync|down".into(),
        detail: "down".into(),
    }];
    a.screen = Screen::Log;
    let s = screen(&a, 120, 36);
    assert!(s.contains(&format!("  RESOLVE-SYNC  {}  ! APPEARED  down ", "s".repeat(20))), "{s}");
}

/// A problem that was there in the oldest sample: "before" a time, in the column, the log and
/// its export, with every column in line and nothing past the edge.
#[test]
fn before_a_time() {
    let mut c = testbed(None);
    let unit = Problem::new(ProblemKind::Unit, "node01.local", "u.service", "u".repeat(60));
    c.problems.push(unit.clone());
    let key = |p: &Problem| (p.kind, p.server.clone(), p.subject.clone());
    for (time, says) in [("<=2026-12-19T13:45:43Z", "<15:45"), ("<=2026-12-18T13:45:43Z", "by 18 Dec")] {
        c.since.insert(key(&unit), Since::parse(time).unwrap());
        let a = app(&c);
        for (w, h) in [(120, 36), (150, 42)] {
            let s = screen(&a, w, h);
            // The detail goes up to the time, however long that is.
            assert!(s.contains(&format!("… {says} │")) && s.contains(" 15:45 │"), "{s}");
        }
    }
    // Of a detail that is too long beside it, the end goes, and with a sign.
    let mut few = c.clone();
    let logins = "14 failed SSH logins in the last hour";
    few.problems = vec![Problem::new(ProblemKind::Logins, "gateway02", "", logins)];
    few.since.insert(key(&few.problems[0]), Since::parse("<=2026-12-19T13:45:43Z").unwrap());
    for (w, h) in [(120, 36), (150, 42)] {
        let s = screen(&app(&few), w, h);
        assert_eq!(
            (s.contains(logins), s.contains("14 failed SSH logins in the l… <15:45 │")),
            (w == 150, w == 120),
            "{s}"
        );
    }
    let mut a = app(&c);
    a.log = [
        ("2026-12-19T13:40:00Z", "exact"),
        ("<=2026-12-19T11:45:43Z", "today"),
        ("<=2026-12-18T20:30:00Z", "last night"),
    ]
    .map(|(time, detail)| crate::problemlog::Entry {
        at: Since::parse(time).unwrap(),
        event: crate::problemlog::Event::Appeared,
        side: crate::side::Side::Servers,
        kind: ProblemKind::Unit,
        server: "node01.local".into(),
        subject: "u.service".into(),
        detail: detail.into(),
    })
    .to_vec();
    a.screen = Screen::Log;
    let line = |time: &str, detail: &str| format!("│ {time:>24}  UNIT  node01.local  ! APPEARED  {detail}");
    for (w, h) in [(120, 36), (150, 42)] {
        let s = screen(&a, w, h);
        for l in [
            "│ WHEN                      KIND  SERVER        WHAT ".to_string(),
            line("before 18 Dec 2026 22:30", "last night"),
            line("before 13:45", "today"),
            line("19 Dec 2026 15:40", "exact"),
        ] {
            assert!(s.contains(&l), "{l}: {s}");
        }
    }
    // An export is read on another day, and stays as it was.
    let text = "stix problem log, exported (local time, newest first)\n\n\
                \x20 date and time            event     kind       server          detail\n\
                \x20 before 2026-12-18 22:30  APPEARED  UNIT       node01.local    last night\n\
                \x20 before 2026-12-19 13:45  APPEARED  UNIT       node01.local    today\n\
                \x20 2026-12-19 15:40         APPEARED  UNIT       node01.local    exact\n";
    assert_eq!(super::pages::log_text(&a), text);
}

/// Not `syncstix healthok`: a name of eight letters fills its column.
#[test]
fn an_apps_name_never_runs_into_its_state() {
    let long = "a".repeat(32);
    for names in [&["demo"][..], &["syncstix"], &["demo", "syncstix"], &["demo", &long]] {
        let widest = names.iter().map(|n| n.len()).max().unwrap();
        let mut extra: Vec<(String, &str)> = names.iter().map(|n| (format!("app_{n}"), "ok")).collect();
        extra.push((format!("app_{}_problems", names[0]), "none"));
        let extra: Vec<(&str, &str)> = extra.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let mut c = testbed(None);
        c.fetched.servers = vec![cached("a", vitals("healthy-resolute.vitals", &extra), 1)];
        c.problems = names.iter().map(|n| Problem::new(ProblemKind::App, "a", format!("{n}|down"), "down")).collect();
        let mut a = app(&c);
        a.focus = Pane::Servers;
        press(&mut a, &[KeyCode::Enter]);
        for (w, h) in [(120, 36), (150, 42)] {
            let s = screen(&a, w, h);
            for n in names {
                let gap = " ".repeat(16.max(widest + 2) - n.len());
                assert!(s.contains(&format!("│ {n}{gap}✓ ok")), "{w}x{h} {n}:\n{s}");
                // A long one goes on in the next line.
                let label = &n.to_uppercase()[..n.len().min(12)];
                assert!(s.contains(&format!("│ ! {label}  ")), "{w}x{h} {label} beside its problem:\n{s}");
            }
        }
    }
}

/// A machine whose drives nobody checks must not read as one without a problem.
#[test]
fn detail_says_when_smart_is_not_checked() {
    let units: Vec<String> = (0..12).map(|i| format!("u{i}.service")).collect();
    let v = vitals("healthy-resolute.vitals", &[("smart", "not_present")]);
    let mut c = testbed(None);
    c.fetched.servers = vec![cached("a", v, 1)];
    c.problems = units.iter().map(|u| status::Problem::new(status::ProblemKind::Unit, "a", u, "x failed")).collect();
    let mut a = app(&c);
    a.focus = Pane::Servers;
    press(&mut a, &[KeyCode::Enter]);
    for (w, h) in [(120, 36), (150, 42)] {
        let s = screen(&a, w, h);
        assert!(s.contains("│ SMART           — not checked: no disk smartctl can read "), "{w}x{h}: {s}");
    }
}

#[test]
fn l_opens_the_log_from_the_dashboard_only() {
    for l in ['l', 'L'] {
        let mut a = app(&testbed(None));
        assert!(screen(&a, 120, 36).contains("   l log   "), "the foot line names it");
        assert_eq!(press(&mut a, &[KeyCode::Char(l)]), [Action::LoadLog], "{l}");
        assert_eq!(a.screen, Screen::Log);
        for other in [Screen::Log, Screen::Detail, Screen::Help, Screen::About] {
            a.open(other);
            assert!(press(&mut a, &[KeyCode::Char(l)]).is_empty(), "{l} on {other:?}");
            assert_eq!(a.screen, other);
        }
    }
}

#[test]
fn log_screen_clear_asks_first() {
    let mut a = app(&testbed(None));
    assert_eq!(press(&mut a, &[KeyCode::Char('L')]), [Action::LoadLog]);
    assert_eq!(a.screen, Screen::Log);
    a.log = vec![crate::problemlog::Entry {
        at: Since::parse("2026-12-19T13:45:43Z").unwrap(),
        event: crate::problemlog::Event::Appeared,
        side: crate::side::Side::Servers,
        kind: crate::status::ProblemKind::Unit,
        server: "node01.local".into(),
        subject: "stix-fail.service".into(),
        detail: "stix-fail.service failed".into(),
    }];
    let s = screen(&a, 150, 42);
    assert!(s.contains("19 Dec 2026 15:45  UNIT  node01.local  ! APPEARED  stix-fail.service failed"), "{s}");
    assert!(press(&mut a, &[KeyCode::Char('c')]).is_empty());
    assert!(screen(&a, 150, 42).contains("Clear the problem log?"));
    assert!(press(&mut a, &[KeyCode::Char('n')]).is_empty(), "anything but y keeps it");
    assert_eq!(press(&mut a, &[KeyCode::Char('c'), KeyCode::Char('y')]), [Action::ClearLog]);
    assert_eq!(press(&mut a, &[KeyCode::Char('e')]), [Action::ExportLog]);
    assert!(super::pages::log_text(&a).contains("APPEARED  UNIT"));
}

#[test]
fn ping_only_a_real_address() {
    let mut a = app(&testbed(None));
    assert!(press(&mut a, &[KeyCode::Char('p')]).is_empty(), "p works in the Servers pane");
    a.focus = Pane::Servers;
    assert_eq!(press(&mut a, &[KeyCode::Char('p')]), [Action::Ping("10.0.0.2".parse().unwrap())]);
    assert!(screen(&a, 150, 42).contains("╭─ Ping node01.local 10.0.0.2"));
    press(&mut a, &[KeyCode::Char('x')]);
    assert!(a.ping.is_none(), "any key closes");
    a.servers[0].ips = vec!["-oProxyCommand=x".into()];
    assert!(press(&mut a, &[KeyCode::Char('p')]).is_empty());
    assert_eq!(said(&a), Some("node01.local reports no address to ping"));
}

/// The lines of the Hub box, without its border.
fn hub_box(a: &App, w: u16, h: u16) -> Vec<String> {
    let s = screen(a, w, h);
    let inner = |l: &str| l.split('│').nth(1).unwrap_or_default().trim().to_string();
    s.lines().skip(3).take(3).map(inner).collect()
}

/// The problems of the hub's machine and what a HUB line says each have a line, and what doesn't
/// fit is counted.
#[test]
fn nothing_is_cut_from_the_hub_box_without_a_sign() {
    let hub = |subject: &str, detail: &str| Problem::new(ProblemKind::Hub, "10.0.0.1", subject, detail);
    let own = |kind, subject: &str, detail: &str| Problem::new(kind, "hub01-ex", subject, detail);
    let waits = "old reports may look new: .waits in this computer's stix cache is a folder; move it away";
    let mut c = testbed(None);
    c.problems = vec![hub("times", waits), own(ProblemKind::Disk, "", "root disk 93% full")];
    for (w, h) in [(120, 36), (150, 42)] {
        let lines = hub_box(&app(&c), w, h);
        assert_eq!(lines[1], "Hub problems   ✖ DISK root disk 93% full", "{w}");
        assert!(lines[2].starts_with("✖ old reports may look new: .waits in this c"), "{w}: {lines:?}");
    }
    // Too many for either line.
    c.problems.push(hub("clock", "its clock can't be read; ages use this computer's clock"));
    c.problems.push(hub("listing", "too many files in the folder to list them all"));
    for i in 1..=4 {
        let unit = format!("backup{i}.service");
        c.problems.push(own(ProblemKind::Unit, &unit, &format!("{unit} failed")));
    }
    let mut a = app(&c);
    let lines = hub_box(&a, 120, 36);
    assert_eq!(lines[1], "Hub problems   ✖ DISK root disk 93% full  +4 more");
    assert!(lines[2].starts_with("✖ old reports may look new:") && lines[2].ends_with("…  +2 more"), "{lines:?}");
    let below = |a: &App| screen(a, 120, 36).lines().position(|l| l.contains("╭─ Problems ")).unwrap();
    assert_eq!(below(&a), 7, "the box is as high as its lines");
    a.problems.clear();
    assert_eq!(below(&a), 6);
}

/// Without a new answer the Hub box says what is so, that the last reports still show, and what
/// to do; a long reason goes on in the next line.
#[test]
fn the_hub_box_says_why_there_is_no_answer() {
    let box_of = |a: &App| -> Vec<String> {
        let s = screen(a, 120, 36);
        let inner = |l: &str| l.split('│').nth(1).map(|l| l.trim().to_string());
        s.lines().skip(3).take_while(|l| !l.starts_with('╰')).filter_map(inner).collect()
    };
    let mut a = app(&testbed(Some("ssh: connect to host 10.0.0.1 port 22: No route to host; Connection closed")));
    let hub = [
        "✖ The hub 10.0.0.1 can't be reached.",
        "ssh: connect to host 10.0.0.1 port 22: No route to host;",
        "Connection closed",
        "The last reports are still shown. F1 says under HUB what",
        "to do. r checks again.",
    ];
    assert_eq!(box_of(&a), hub);
    a.hub_error = Some(HubError::FolderUnreadable("No such file".into()));
    assert_eq!(box_of(&a)[..2], ["✖ The hub 10.0.0.1 answers, but its folder can't be read.", "No such file"]);
    a.error = Some(format!("could not check: {}", "a long story ".repeat(40)));
    let lines = box_of(&a);
    assert!(lines[0].starts_with("✖ Could not check: a long story a"), "{lines:?}");
    assert!(lines.len() == 5 && lines[2].ends_with('…'), "three lines of it: {lines:?}");
    assert_eq!(lines[3], "The last reports are still shown. F1 says under");
    a.servers.clear();
    a.no_file.clear();
    assert!(!box_of(&a).concat().contains("still shown"), "there is none");
}

/// The Hub box and the Problems pane agree about the hub.
#[test]
fn the_hub_box_says_what_a_hub_line_says() {
    let hub_line = |a: &App| {
        let s = screen(a, 150, 42);
        s.lines()
            .find_map(|l| l.split_once("Hub problems   ").map(|(_, r)| r.split('│').next().unwrap().trim().to_string()))
    };
    let mut c = testbed(None);
    assert_eq!(hub_line(&app(&c)).unwrap(), "none");
    c.problems.insert(0, Problem::new(ProblemKind::Hub, "10.0.0.1", "listing", "too many files"));
    assert_eq!(hub_line(&app(&c)).unwrap(), "✖ too many files");
    c.problems.push(Problem::new(ProblemKind::Disk, "hub01-ex", "", "root disk 93% full"));
    assert_eq!(hub_line(&app(&c)).unwrap(), "✖ DISK root disk 93% full", "its machine first");
    c.fetched.servers.clear();
    assert_eq!(hub_line(&app(&c)).unwrap(), "✖ too many files", "without the hub's own file too");
    // Not reached: the reason stands there in red, so "none" would be wrong.
    let mut c = testbed(Some("No route to host"));
    assert_eq!(hub_line(&app(&c)), None);
    c.problems.push(Problem::new(ProblemKind::Disk, "hub01-ex", "", "root disk 93% full"));
    assert_eq!(hub_line(&app(&c)), None, "its line in Problems");
}

/// The testbed with these servers expected, and not there.
fn with_missing(names: &[&str]) -> Check {
    let mut c = testbed(None);
    c.problems.extend(names.iter().map(|n| Problem::new(ProblemKind::Missing, n, "", "no file on the hub")));
    c
}

#[test]
fn a_missing_server_has_a_row_after_the_others() {
    let a = app(&with_missing(&["web03", "backup09"]));
    for (w, h) in [(120, 36), (150, 42)] {
        let s = screen(&a, w, h);
        assert!(s.contains("Servers 3 ─"), "only those with a file count: {s}");
        let rows = ["node02.local ", "backup09     ! no file on the hub", "web03        ! no file on the hub"];
        let pane = usize::from(w) * 53 / 100;
        let lines: Vec<String> = s.lines().map(|l| l.chars().skip(pane).collect()).collect();
        let at = |name: &str| lines.iter().position(|l| l.contains(name));
        assert!(rows.windows(2).all(|r| at(r[0]).unwrap() < at(r[1]).unwrap()), "{s}");
        let row = at("backup09").unwrap();
        for (n, want) in ["Address      —  ", "Up           —         Login  —", "Upgraded     —  "].iter().enumerate()
        {
            assert!(lines[row + 1 + n].contains(want), "{s}");
        }
    }
    let none =
        app(&Check { fetched: Fetched { servers: Vec::new(), ..testbed(None).fetched }, ..with_missing(&["web03"]) });
    let s = screen(&none, 150, 42);
    assert!(s.contains("Servers 0 ─") && s.contains("web03") && !s.contains("No server has"), "{s}");
}

#[test]
fn a_missing_server_looks_like_its_problem() {
    let buf = drawn(&app(&with_missing(&["web03"])), 150, 42);
    let colour = |text: &str| {
        let at =
            |x: u16, y| (0..).zip(text.chars()).all(|(i, c)| x + i < 150 && buf[(x + i, y)].symbol() == c.to_string());
        (0..42).flat_map(|y| (0..150).map(move |x| (x, y))).find(|&(x, y)| at(x, y)).map(|p| buf[p].fg)
    };
    let problem = colour("! MISSING");
    assert!(problem.is_some() && problem == Mark::Look.style().fg);
    assert_eq!(colour("! no file on the hub"), problem);
}

#[test]
fn a_missing_server_opens_nothing_and_says_why() {
    let mut a = app(&with_missing(&["web03"]));
    let why = Some("web03 has no file on the hub");
    a.focus = Pane::Servers;
    press(&mut a, &[KeyCode::Down; 9]);
    assert_eq!(a.srv_sel, 3, "the cursor reaches it");
    for k in [KeyCode::Enter, KeyCode::Char('d'), KeyCode::Char('p')] {
        assert!(press(&mut a, &[k]).is_empty());
        assert_eq!((a.screen, said(&a)), (Screen::Dashboard, why), "{k:?}");
        assert!(a.ping.is_none() && screen(&a, 120, 36).contains("web03 has no file on the hub"));
        press(&mut a, &[KeyCode::Home]);
        assert_eq!(a.message, None, "gone at the next key");
        press(&mut a, &[KeyCode::Down; 9]);
    }
    a.focus = Pane::Problems;
    press(&mut a, &[KeyCode::Down; 9]);
    press(&mut a, &[KeyCode::Enter]);
    assert_eq!((a.screen, said(&a)), (Screen::Dashboard, why), "its line in Problems");
}

/// Another stix is checking: the header says that this check waits, and the keys work.
#[test]
fn a_check_that_waits_says_so_and_takes_keys() {
    let mut a = app(&testbed(None));
    a.check_started();
    assert!(screen(&a, 120, 36).contains("   ● checking\n"));
    a.waits_for_other.store(true, std::sync::atomic::Ordering::Relaxed);
    let s = screen(&a, 120, 36);
    assert!(s.contains("q quit") && s.contains("   ● waiting for another stix\n") && !s.contains("checking"), "{s}");
    press(&mut a, &[KeyCode::F(1), KeyCode::Esc]);
    assert_eq!(press(&mut a, &[KeyCode::Char('q')]), [Action::Quit]);
    a.check_started();
    assert!(screen(&a, 120, 36).contains("   ● checking\n"), "the next check begins afresh");
}

/// A check can end between the key and the next frame: what the key said must still be drawn. It
/// answers the key, so a check that starts leaves it too; the next key takes it, and so does
/// leaving the page. Only what is about a check goes with the next one.
#[test]
fn a_check_leaves_what_a_key_said() {
    let missing = with_missing(&["web03"]);
    let mut a = app(&missing);
    a.focus = Pane::Servers;
    a.check_started();
    press(&mut a, &[KeyCode::Down; 9]);
    press(&mut a, &[KeyCode::Char('p')]);
    let says = |a: &App, what: &str| screen(a, 120, 36).lines().last().unwrap().contains(what);
    for _ in 0..2 {
        super::mockups::checked(&mut a, &missing);
        assert!(says(&a, "web03 has no file on the hub"));
        a.check_started();
        assert!(says(&a, "web03 has no file on the hub"));
    }
    press(&mut a, &[KeyCode::Up]);
    assert_eq!(a.message, None);
    a.open(Screen::Log);
    a.message = Some(Message::new(Mark::Good, "exported to ~/a.txt"));
    a.check_started();
    assert!(says(&a, "✓ exported to ~/a.txt"), "on a page too");
    a.open(Screen::Dashboard);
    assert_eq!(a.message, None, "with its page");
    a.message = Some(Message::new(Mark::Look, "a check is running").about_check());
    a.set_check(&missing);
    assert!(says(&a, "! a check is running"), "nobody may have seen it yet");
    a.check_started();
    assert_eq!(a.message, None);
}

#[test]
fn the_selection_stays_on_a_missing_server_that_reports() {
    let missing = with_missing(&["web02", "web03"]);
    let mut a = app(&missing);
    a.focus = Pane::Servers;
    a.srv_sel = 4;
    a.set_check(&missing);
    assert_eq!(a.srv_sel, 4);
    let mut c = with_missing(&["web02"]);
    c.fetched.servers.push(cached("web03", vitals("healthy-resolute.vitals", &[]), 0));
    press(&mut a, &[KeyCode::Enter]);
    a.set_check(&c);
    assert_eq!(a.servers[a.srv_sel].name, "web03");
    press(&mut a, &[KeyCode::Enter]);
    assert_eq!(a.detail.as_deref(), Some("web03"));
    press(&mut a, &[KeyCode::Esc]);
    a.set_check(&missing);
    assert_eq!(a.srv_sel, 4, "and back");
}
