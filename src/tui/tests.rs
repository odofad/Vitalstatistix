//! Dashboard tests: drawn into ratatui's test backend at the mockup sizes
//! (120×36 and 150×42), plus the keys.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;

use super::app::{Action, App, Pane};
use super::view::draw;
use crate::check::Check;
use crate::clock::{self, Local};
use crate::fetch::{Cached, Fetched};
use crate::status::{self, HubView, ServerView};
use crate::vitals::Vitals;

/// 2026-12-19 13:46:00 UTC; the screen runs at UTC+2.
const NOW: i64 = 1_797_687_960;
const MIN: u64 = 60;

/// A real fixture with some values replaced.
fn vitals(name: &str, edits: &[(&str, &str)]) -> Vitals {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    let mut text = fs::read_to_string(p).unwrap();
    for (k, v) in edits {
        let prefix = format!("{k}=");
        let old = text.lines().find(|l| l.starts_with(&prefix)).unwrap().to_string();
        text = text.replacen(&format!("{old}\n"), &format!("{k}={v}\n"), 1);
    }
    Vitals::parse(&text).unwrap()
}

fn cached(name: &str, v: Vitals, age_min: u64) -> Cached {
    Cached { name: name.into(), vitals: Some(v), age: Duration::from_secs(age_min * MIN), unreadable: None }
}

/// The testbed: the hub, one server with a failed unit, one stale server.
fn testbed(hub_error: Option<&str>) -> Check {
    let servers = vec![
        cached(
            "sillyhub",
            vitals("healthy-resolute.vitals", &[("ips", "10.77.0.1 192.168.122.10"), ("updates_available", "no")]),
            2,
        ),
        cached(
            "sillyserver1",
            vitals(
                "failed-unit.vitals",
                &[
                    ("ips", "10.77.0.2 192.168.122.11"),
                    ("last_login", "ubuntu 2026-12-19T13:40:00Z"),
                    ("last_upgrade", "2026-12-18T09:00:00Z"),
                ],
            ),
            1,
        ),
        cached("sillyserver2", vitals("healthy-resolute.vitals", &[("ips", "10.77.0.3")]), 20),
    ];
    let views: Vec<ServerView<'_>> = servers
        .iter()
        .map(|c| ServerView { name: &c.name, vitals: c.vitals.as_ref(), age: c.age, unreadable: None })
        .collect();
    let problems = status::judge(HubView { address: "10.77.0.1", error: hub_error }, &views);
    let mut since = BTreeMap::new();
    for p in &problems {
        let (k, s, sub) = p.identity();
        since.insert((k, s.to_string(), sub.to_string()), "2026-12-19T13:45:43Z".to_string());
    }
    let fetched = Fetched { servers, hub_error: hub_error.map(str::to_string) };
    Check { fetched, problems, since, at: UNIX_EPOCH + Duration::from_secs(u64::try_from(NOW).unwrap()) }
}

fn app(c: &Check) -> App {
    let mut a = App::new("10.77.0.1", Local { offset: 7200 }, NOW);
    a.set_check(c);
    a
}

fn screen(a: &App, w: u16, h: u16) -> String {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    let buf = t.backend().buffer();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>().trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

#[test]
fn dashboard_at_both_mockup_sizes() {
    let a = app(&testbed(None));
    for (w, h) in [(150, 42), (120, 36)] {
        let s = screen(&a, w, h);
        for want in [
            "┌ Time ─",
            "2026-12-19  15:46",
            "Vitalstatistix  ·  stix ",
            "● reachable   sillyhub file: fresh 2m ago",
            "Hub problems: none",
            "╔ Problems (2) ",
            "▶ STALE     sillyserver2  no vitals for 20 min",
            "  UNIT      sillyserver1  stix-fail.service failed",
            "stix-fail.service failed",
            "STALE",
            "no vitals for 20 min",
            "Current problems only. Resolved ones are logged.",
            "┌ Servers (3) ─",
            "▶ sillyserver1  fresh    15:45 · 1m ago",
            "10.77.0.2  192.168.122.11",
            "up 0d 0h   last login: ubuntu  2026-12-19 15:40",
            "updates: 2026-12-18  (updates available)",
            "sillyserver2  stale    15:26 · 20m ago",
            " =====",
            "fresh → stale → offline",
            "←→ / Tab pane · ↑↓ move",
            "checked 15:46 · next 15:56",
        ] {
            assert!(s.contains(want), "{w}x{h} lacks {want:?}:\n{s}");
        }
        assert_eq!(s.contains("since 15:45 ║"), w == 150, "since only in the wide layout");
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines.len(), usize::from(h));
        assert!(lines.iter().all(|l| l.chars().count() <= usize::from(w)));
    }
}

#[test]
fn servers_freshest_first() {
    let a = app(&testbed(None));
    let names: Vec<&str> = a.servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["sillyserver1", "sillyhub", "sillyserver2"]);
}

#[test]
fn unreachable_hub_shows_its_reason() {
    let reason = "ssh: connect to host 10.77.0.1 port 22: No route to host; scp: Connection closed";
    let a = app(&testbed(Some(reason)));
    let s = screen(&a, 150, 42);
    assert!(s.contains("● unreachable   10.77.0.1"), "{s}");
    assert!(s.contains("No route to host"), "{s}");
    assert!(s.contains("HUB"), "{s}");
}

#[test]
fn before_the_first_check() {
    let a = App::new("10.77.0.1", Local { offset: 0 }, NOW);
    let s = screen(&a, 120, 36);
    assert!(s.contains("○ checking 10.77.0.1"), "{s}");
    assert!(s.contains("Problems (0)"), "{s}");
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
    assert!(s.contains("▶ UNIT"), "{s}");
}

#[test]
fn selection_follows_the_server_across_checks() {
    let c = testbed(None);
    let mut a = app(&c);
    a.focus = Pane::Servers;
    a.srv_sel = 2;
    assert_eq!(a.servers[2].name, "sillyserver2");
    a.set_check(&c);
    assert_eq!(a.servers[a.srv_sel].name, "sillyserver2");
}

#[test]
fn ages_tick_between_checks() {
    let mut a = app(&testbed(None));
    a.now = NOW + 17 * 60;
    let s = screen(&a, 150, 42);
    assert!(s.contains("sillyserver1  stale    15:45 · 18m ago"), "{s}");
    assert_eq!(clock::ago(18 * 60), "18m");
}
