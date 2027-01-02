//! The header and the foot line: on every page, in both sizes, and in every state of the checks.

use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;

use super::app::{Action, App, Message, Pane, Screen};
use super::frame::{areas, next, opened};
use super::marks::Mark;
use super::mockups::{checked, row_of, sample, sample_app, screens};
use super::tests::{key, screen};
use super::widgets::width;
use crate::check::Check;
use crate::fetch::HubError;
use crate::side::Side;

const SIZES: [(u16, u16); 2] = [(120, 36), (150, 42)];

fn header(a: &App, w: u16, h: u16) -> String {
    screen(a, w, h).lines().next().unwrap().to_string()
}

fn foot(a: &App, w: u16, h: u16) -> String {
    screen(a, w, h).lines().last().unwrap().to_string()
}

/// The part after the computer's name.
fn checks(a: &App) -> String {
    header(a, 120, 36).split_once("laptop-1   ").unwrap().1.to_string()
}

fn unreachable() -> Check {
    let mut c = sample();
    c.fetched.hub_error = Some(HubError::Unreachable("No route to host".into()));
    c
}

/// Every mockup that has a header, and pages of a server and of the log with more to show.
fn pages() -> Vec<App> {
    let mut all: Vec<App> = screens().into_iter().filter(|s| s.2 >= 120).map(|(_, app, ..)| app).collect();
    let mut a = sample_app();
    a.focus = Pane::Servers;
    all.push(a.clone());
    a.srv_sel = a.row_count() - 1;
    all.push(a.clone());
    a.servers[0].ips.clear();
    a.srv_sel = 0;
    all.push(a.clone());
    a.on_key(key(KeyCode::Enter));
    all.push(a);
    let mut a = sample_app();
    a.open(Screen::Log);
    all.push(a.clone());
    let log = screens().into_iter().find(|s| !s.1.log.is_empty()).unwrap().1.log;
    a.log = vec![log; 9].concat();
    all.push(a);
    let busy = all.iter().cloned().map(|a| App { refreshing: true, ..a }).collect::<Vec<_>>();
    all.extend(busy);
    all
}

#[test]
fn the_header_says_where_and_how_it_stands() {
    let mut a = sample_app();
    let right = "laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42";
    let is = |a: &App, left: &str| {
        for (w, h) in SIZES {
            let pad = usize::from(w) - 1 - width(left) - width(right);
            assert_eq!(header(a, w, h), format!("{left}{}{right}", " ".repeat(pad)));
            assert_eq!(screen(a, w, h).lines().nth(1), Some(""), "an empty line under it");
        }
    };
    let count = |mark| a.problems.iter().filter(|p| super::words::kind(p.problem.kind) == mark).count();
    let (serious, warnings) = (count(Mark::Stop), count(Mark::Look));
    assert!(serious > 0 && warnings > 0);
    is(&a, &format!(" stix   Servers ✖ {serious} ! {warnings}"));
    a.focus = Pane::Servers;
    a.srv_sel = row_of(&a, "gw02");
    a.on_key(key(KeyCode::Enter));
    is(&a, " stix   Servers > gw02");
    for (page, name) in [(Screen::Log, "Problem log"), (Screen::Help, "Help"), (Screen::About, "About stix")] {
        a.open(page);
        is(&a, &format!(" stix   Servers > {name}"));
    }
    a.open(Screen::Dashboard);
    a.problems.retain(|p| super::words::kind(p.problem.kind) == Mark::Look);
    is(&a, &format!(" stix   Servers ! {warnings}"));
    a.problems.clear();
    is(&a, " stix   Servers ✓ no problems");
}

/// The time is that of the last check that reached the hub, and before the first nothing is said
/// about the hub or the problems.
#[test]
fn the_header_claims_nothing_that_no_check_found() {
    let mut a = App { machine: "laptop-1".into(), ..App::new("10.8.0.1", sample_app().local, sample_app().now) };
    a.check_started();
    assert_eq!(checks(&a), "● checking");
    assert!(header(&a, 120, 36).starts_with(" stix   Servers    "), "no counts");
    a.waits_for_other.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(checks(&a), "● waiting for another stix");
    a.refreshing = false;
    a.error = Some("could not check: disk full".into());
    a.next_check = Some(a.now + 600);
    assert_eq!(checks(&a), "✖ check failed   next 17:42");
    checked(&mut a, &unreachable());
    assert_eq!(checks(&a), "✖ hub unreachable   next 17:42");

    checked(&mut a, &sample());
    a.now += 600;
    a.check_started();
    assert_eq!(checks(&a), "● hub reachable   ● checking");
    let mut later = unreachable();
    later.at += std::time::Duration::from_secs(600);
    checked(&mut a, &later);
    assert_eq!(checks(&a), "✖ hub unreachable   ! last checked 17:32   next 17:52");
    a.error = Some("could not check: disk full".into());
    assert_eq!(checks(&a), "✖ check failed   ! last checked 17:32   next 17:52");
}

/// After a sleep the network can still be coming up.
#[test]
fn the_header_says_when_it_tries_again() {
    let mut a = App { machine: "laptop-1".into(), ..super::mockups::sample_with_desktops() };
    a.now += 8 * 3600;
    (a.trying_again, a.next_check) = (true, Some(a.now + 60));
    let says = "! hub not reached, trying again at 01:33   ! last checked 17:32";
    assert!(header(&a, 120, 36).ends_with(says), "{}", header(&a, 120, 36));
    a.check_started();
    assert!(header(&a, 120, 36).ends_with("! hub not reached   ● checking"), "{}", header(&a, 120, 36));
}

/// What is kept from before a sleep is never said as if it were so now, on neither page.
#[test]
fn nothing_from_before_a_sleep_looks_fresh() {
    let mut a = super::mockups::sample_with_desktops();
    let page = a.desktops.as_mut().unwrap();
    page.problems.clear();
    page.silent.clear();
    a.problems.clear();
    let claims = ["fresh", "reporting", "reported in the last", "Nothing needs", "✓ no problems", "hub reachable"];
    let (awake, slept) = (a.now, a.now + 8 * 3600);
    for side in [Side::Servers, Side::Desktops] {
        a.side = side;
        (a.asleep_since, a.refreshing) = (None, false);
        a.set_now(awake);
        let s = screen(&a, 120, 36);
        assert!(claims.iter().any(|c| s.contains(c)), "{s}");
        a.asleep_since = Some(awake);
        a.set_now(slept);
        for (refreshing, trying) in [(true, false), (false, true), (true, true)] {
            (a.refreshing, a.trying_again) = (refreshing, trying);
            let s = screen(&a, 120, 36).replace("was fresh", "").replace("was reporting", "");
            let s = s.replace("Only desktops that are reporting are listed here.", "");
            for claim in claims {
                assert!(!s.contains(claim), "{claim}: {s}");
            }
            assert!(s.contains("no problems before this computer slept"), "{s}");
        }
        a.trying_again = false;
    }
}

/// After a sleep the pane claims no more than was known before it.
#[test]
fn what_a_sleep_leaves_of_no_problems() {
    const ALL: &str = "There were no problems before this computer slept";
    const CHECKED: &str = "The last check that worked found no problems";
    const REPORTING: &str = "No problems on desktops that were reporting";
    let mut a = super::mockups::sample_with_desktops();
    a.problems.clear();
    a.asleep_since = Some(a.now);
    let page = a.desktops.as_mut().unwrap();
    page.problems.clear();
    assert!(!page.silent_with_problems().is_empty());
    let says = |a: &App, text: &str| {
        let s = screen(a, 120, 36);
        for other in [ALL, CHECKED, REPORTING] {
            assert_eq!(s.contains(other), other == text, "{other}: {s}");
        }
    };
    says(&a, REPORTING);
    a.error = Some("could not check: disk full".into());
    says(&a, REPORTING);
    a.side = Side::Servers;
    says(&a, CHECKED);
    a.error = None;
    says(&a, ALL);
    a.side = Side::Desktops;
    a.desktops.as_mut().unwrap().silent.clear();
    says(&a, ALL);
    a.hub_error = Some(crate::fetch::HubError::Unreachable("no route".into()));
    says(&a, CHECKED);
}

/// The computer's name gives way first, then the name of what is open; the rest never does.
#[test]
fn long_names_are_cut_with_a_sign() {
    let long = "a-name-that-goes-on-and-on-until-it-is-as-long-as-a-name-can-be";
    let mut a = App { machine: long.repeat(2), ..sample_app() };
    let right = "   ● hub reachable   ✓ checked 17:32   next 17:42";
    a.open(Screen::Detail);
    for (w, h) in SIZES {
        for (open, open_cut) in [("gw02".to_string(), false), (long.to_string(), w == 120), (long.repeat(3), true)] {
            a.detail = Some(open.clone());
            let s = header(&a, w, h);
            assert!(s.ends_with(right) && width(&s) == usize::from(w) - 1, "{s}");
            let left = s.trim_end_matches(right).trim_start_matches(" stix   Servers > ");
            let (what, machine) = left.split_once("   ").unwrap_or_else(|| panic!("no gap: {s}"));
            assert!(machine.trim().starts_with("a-n") && machine.ends_with('…'), "{s}");
            assert_eq!(what.ends_with('…'), open_cut, "{s}");
            assert!(open.starts_with(what.trim_end_matches('…')), "{s}");
        }
    }
    assert_eq!(opened(&a), a.detail.as_deref());
}

/// What a key can change.
fn state(a: &App) -> (Screen, usize, Side, Pane, bool, bool) {
    (a.screen, a.scroll, a.side, a.pane(), a.ping.is_some(), a.confirm_clear)
}

/// Presses the key that the foot line shows as `name`.
fn press(a: &mut App, name: &str) -> Option<Action> {
    let code = match name {
        "Enter" => KeyCode::Enter,
        "Tab" => KeyCode::Tab,
        "Esc" => KeyCode::Esc,
        "F1" => KeyCode::F(1),
        "PgDn" => KeyCode::PageDown,
        "↑↓" => KeyCode::Down,
        "any key" => KeyCode::Char('x'),
        "any other key" => KeyCode::Char('n'),
        one => KeyCode::Char(one.parse().unwrap()),
    };
    a.on_key(key(code))
}

#[test]
fn every_key_in_the_foot_line_does_something() {
    for (a, (w, h)) in pages().into_iter().flat_map(|a| SIZES.map(|size| (a.clone(), size))) {
        let keys = next(&a, Rect::new(0, 0, w, h));
        // A short page that waits for a check has only two that work.
        let fewest = if a.window_open() { 1 } else { 3 - usize::from(a.refreshing) };
        assert!((fewest..=7).contains(&keys.len()), "{keys:?}");
        let text: Vec<String> = keys.iter().map(|(k, does)| format!("{k} {does}")).collect();
        if a.message.is_none() {
            assert_eq!(foot(&a, w, h), format!(" {}", text.join("   ")));
        }
        for (name, does) in keys {
            let mut b = a.clone();
            let action = press(&mut b, name);
            assert!(action.is_some() || state(&b) != state(&a), "{name} {does} on {:?}", a.screen);
            assert!(b.message.is_none(), "{name} {does} on {:?}: {:?}", a.screen, b.message);
            assert!(!(a.refreshing && name == "r"), "a check is running");
        }
    }
}

#[test]
fn the_foot_line_follows_the_selection() {
    let mut a = sample_app();
    assert_eq!(foot(&a, 120, 36), " Enter details   Tab servers   l log   r check now   F1 all keys   q quit");
    a.focus = Pane::Servers;
    assert_eq!(
        foot(&a, 120, 36),
        " Enter details   p ping   Tab problems   l log   r check now   F1 all keys   q quit"
    );
    a.srv_sel = a.row_count() - 1;
    assert_eq!(foot(&a, 120, 36), " Tab problems   l log   r check now   F1 all keys   q quit", "a missing server");
    a.srv_sel = 2;
    a.on_key(key(KeyCode::Enter));
    assert!(foot(&a, 120, 36).ends_with("   p ping   r check now   F1 all keys"));
    a.servers[2].ips = vec!["-oProxyCommand=x".into()];
    assert!(!foot(&a, 120, 36).contains("ping"), "no address");
}

/// On both pages, in both panes, the dashboard names the key that checks now, however narrow the line is.
/// Ping is the first to make room.
#[test]
fn check_now_is_always_in_the_dashboards_foot_line() {
    let mut pings = 0;
    for a in pages().into_iter().filter(|a| a.screen == Screen::Dashboard && !a.window_open() && !a.refreshing) {
        let at = |w| next(&a, Rect::new(0, 0, w, 36));
        let length = |w| width(&at(w).iter().map(|(k, does)| format!(" {k} {does}")).collect::<Vec<_>>().join("  "));
        let all = at(150);
        assert_eq!(at(120), all, "nothing is left out of a window that stix draws in");
        let has_ping = |keys: &[(&str, &str)]| keys.contains(&("p", "ping"));
        pings += usize::from(has_ping(&all));
        for w in (26..=120).rev() {
            let keys = at(w);
            assert!(keys.contains(&("r", "check now")) && keys.contains(&("F1", "all keys")), "{w}: {keys:?}");
            assert!(length(w) <= usize::from(w), "{w}: {keys:?}");
            assert!(keys.len() == all.len() || !has_ping(&keys), "{w}: {keys:?}");
        }
        let without_ping: Vec<_> = all.iter().filter(|k| k.0 != "p").copied().collect();
        assert_eq!(at(80), without_ping, "the others fit in 80 columns");
    }
    assert!(pings >= 2, "on the servers' page and on the desktops'");
}

/// A message has the line to itself, with its mark, on every page, and the next key takes it.
#[test]
fn a_message_takes_the_foot_lines_place() {
    for mut a in pages() {
        a.message = Some(Message::new(Mark::Look, format!("web03 {}", "is not there ".repeat(20))));
        for (w, h) in SIZES {
            let s = foot(&a, w, h);
            assert!(s.starts_with(" ! web03 is not there") && s.ends_with('…'), "{s}");
            assert_eq!(width(&s), usize::from(w));
        }
        a.on_key(key(KeyCode::F(5)));
        assert!(a.message.is_none(), "{:?}", a.screen);
    }
}

/// Header, page and foot line share the screen without a gap or an overlap.
#[test]
fn the_page_is_between_the_header_and_the_foot_line() {
    for (w, h) in SIZES {
        let [header, page, foot] = areas(Rect::new(0, 0, w, h));
        assert_eq!([(header.y, header.height), (foot.y, foot.height)], [(0, 1), (h - 1, 1)]);
        assert_eq!((page.y, page.bottom()), (2, h - 1));
        for a in pages() {
            let s = screen(&a, w, h);
            let line = |y: u16| s.lines().nth(usize::from(y)).unwrap().to_string();
            assert!(line(page.y).starts_with(['╭', '╔']), "{s}");
            // A server's page is as high as what it holds.
            let last = line(page.bottom() - 1);
            assert!(a.screen == Screen::Detail || last.starts_with(['╰', '╚']), "{s}");
        }
    }
}

/// One pane is in use, and a window over the page takes that from it.
#[test]
fn one_pane_is_in_use() {
    for a in pages() {
        let a = App { depth: super::look::Depth::NoColour, ..a };
        // On a server's page nothing can be selected.
        let in_use = usize::from(a.screen != Screen::Detail || a.window_open());
        for (w, h) in SIZES {
            assert_eq!(screen(&a, w, h).matches('╔').count(), in_use, "{:?}", a.screen);
        }
    }
}

/// `r` works on every page, and the help says so; both lines about a window's keys are the same.
#[test]
fn the_help_lists_r_where_it_works() {
    let keys = include_str!("../../share/help.txt").split("\n## Keys\n").nth(1).unwrap().split("\n## ").next().unwrap();
    let (dashboard, pages) = keys.split_once("On the details, log, help and About pages").unwrap();
    for (list, screens) in
        [(dashboard, vec![Screen::Dashboard]), (pages, vec![Screen::Detail, Screen::Log, Screen::Help, Screen::About])]
    {
        assert!(list.contains("\n    r        "), "{list}");
        for screen in screens {
            let mut a = App { screen, ..sample_app() };
            assert_eq!(a.on_key(key(KeyCode::Char('r'))), Some(super::app::Action::Refresh), "{screen:?}");
        }
    }
    let mut a = sample_app();
    a.focus = Pane::Servers;
    a.on_key(key(KeyCode::Char('p')));
    assert_eq!(screen(&a, 120, 36).matches(" any key closes").count(), 2);
}
