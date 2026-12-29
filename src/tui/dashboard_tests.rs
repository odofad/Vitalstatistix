//! The dashboard's tables with nothing, a few and hundreds of rows, long names, and scrolling.

use ratatui::crossterm::event::KeyCode;

use super::app::{App, Pane};
use super::look::Depth;
use super::mockups::{checked, sample, sample_app};
use super::tests::{cached, key, screen, vitals};
use super::widgets::width;
use crate::check::Check;
use crate::fetch::Fetched;
use crate::since::Since;
use crate::status::{Problem, ProblemKind};

const SIZES: [(u16, u16); 2] = [(120, 36), (150, 42)];
const COUNTS: [usize; 5] = [0, 1, 14, 40, 500];

/// So many problems and servers, each with its number in its name.
fn many(n: usize, name: impl Fn(usize) -> String) -> Check {
    let servers = (0..n).map(|i| cached(&name(i), vitals("healthy-resolute.vitals", &[]), 1)).collect();
    let kinds = [ProblemKind::Disk, ProblemKind::Logins, ProblemKind::Fail2ban];
    let problems: Vec<Problem> =
        (0..n).map(|i| Problem::new(kinds[i * 3 / n], &name(i), "", format!("problem number {i} of them"))).collect();
    let since = problems
        .iter()
        .map(|p| ((p.kind, p.server.clone(), String::new()), Since::parse("<=2026-12-15T10:31:00Z").unwrap()))
        .collect();
    let base = sample();
    Check { problems, since, fetched: Fetched { servers, ..base.fetched }, ..base }
}

fn app(c: &Check) -> App {
    let mut a = sample_app();
    checked(&mut a, c);
    a
}

/// The columns of a pane on the screen, from its title to its bottom.
fn pane(a: &App, title: &str, w: u16, h: u16) -> Vec<String> {
    let s = screen(a, w, h);
    let left = usize::from(w) * 8 / 15;
    let part = |l: &str| match title {
        "Servers" => l.chars().skip(left).collect::<String>(),
        _ => l.chars().take(left).collect(),
    };
    s.lines()
        .map(part)
        .skip_while(|l| !l.contains(&format!(" {title} ")))
        .take_while(|l| l.starts_with(['╭', '╔', '│', '║']))
        .collect()
}

#[test]
fn any_number_of_rows() {
    for n in COUNTS {
        let mut a = app(&many(n, |i| format!("web{i:03}")));
        for (w, h) in SIZES {
            for depth in [Depth::Exact, Depth::NoColour] {
                a.depth = depth;
                let problems = pane(&a, "Problems", w, h);
                let servers = pane(&a, "Servers", w, h);
                assert!(
                    problems[0].contains(&format!(" Problems {n} ")) && servers[0].contains(&format!(" Servers {n} "))
                );
                let shown = problems.iter().filter(|l| l.contains("problem number")).count();
                let blocks = servers.iter().filter(|l| l.contains("Upgraded")).count();
                let end = |rest: usize| (rest > 0).then(|| format!(" {rest} more below"));
                for (lines, rest) in [(&problems, n - shown), (&servers, n - blocks)] {
                    assert_eq!(lines.iter().any(|l| l.contains(" more ")), rest > 0, "{lines:?}");
                    assert!(end(rest).is_none_or(|e| lines.iter().any(|l| l.contains(&e))), "{lines:?}");
                    let all = lines.iter().map(|l| width(l)).collect::<Vec<_>>();
                    assert!(all.windows(2).all(|p| p[0] == p[1]), "every line reaches the border: {lines:?}");
                }
                assert!(blocks == n.min(if h == 36 { 6 } else { 7 }), "{blocks} of {n} at {w}x{h}");
            }
        }
    }
}

/// Wherever the selection goes, all of its row is on the screen.
#[test]
fn the_selected_row_is_always_whole() {
    for n in COUNTS {
        let mut a = app(&many(n, |i| format!("web{i:03}")));
        for focus in [Pane::Problems, Pane::Servers] {
            a.focus = focus;
            for i in (0..n).step_by(1 + n / 50).chain((0..n).rev().step_by(1 + n / 9)) {
                match focus {
                    Pane::Problems => a.prob_sel = i,
                    Pane::Servers => a.srv_sel = i,
                }
                let (w, h) = SIZES[i % 2];
                let lines = pane(&a, if focus == Pane::Problems { "Problems" } else { "Servers" }, w, h);
                let at = lines
                    .iter()
                    .position(|l| l.contains(&format!("▶ {}", if focus == Pane::Servers { "web" } else { "" })));
                let at = at.unwrap_or_else(|| panic!("{i} of {n}: {lines:?}"));
                assert!(lines[at].contains(&format!("web{i:03} ")), "{i} of {n}: {lines:?}");
                if focus == Pane::Servers {
                    assert!(lines[at + 1].contains("Address") && lines[at + 3].contains("Upgraded"), "{lines:?}");
                } else {
                    assert!(lines[at].contains(&format!("problem number {i} ")), "{lines:?}");
                }
            }
        }
    }
    let mut a = app(&many(40, |i| format!("web{i:03}")));
    a.focus = Pane::Servers;
    for _ in 0..20 {
        a.on_key(key(KeyCode::Down));
    }
    let lines = pane(&a, "Servers", 120, 36).concat();
    assert!(lines.contains("   15 more above, 19 more below "), "{lines}");
    a.prob_sel = 39;
    assert!(pane(&a, "Problems", 120, 36).concat().contains(" 15 more above "));
}

/// One state for each server: a file that can't be read is no fresh one, and offline comes first.
#[test]
fn a_server_that_cant_be_read_has_one_state() {
    let mut a = app(&many(3, |i| format!("web{i}")));
    for (i, age) in [(0, 1), (1, 20), (2, 900)] {
        a.servers[i].unreadable = Some("x".into());
        a.servers[i].seen = a.now - age * 60;
    }
    let s = pane(&a, "Servers", 150, 42).concat();
    for row in ["web0         ✖ unreadable       1 min ago ", "web1         ✖ unreadable       20 min ago "] {
        assert!(s.contains(row), "{row}: {s}");
    }
    assert!(s.contains("web2         ✖ offline  02:32   15 h ago "), "{s}");
    // The Hub box, when it is the hub's own.
    for (i, says) in [(0, "✖ unreadable   1 min ago"), (1, "✖ unreadable   20 min ago"), (2, "✖ offline   15 h ago")]
    {
        a.hub = format!("web{i}");
        let s = pane(&a, "Hub", 150, 42).concat();
        assert!(s.contains(says) && !s.contains("fresh"), "{says}: {s}");
    }
    // And it is none of those that reported.
    a.problems.clear();
    let s = pane(&a, "Problems", 150, 42).concat();
    assert!(s.contains("0 of 3 servers reported"), "{s}");
}

/// Names get what they need up to a limit, and end with a sign past it; the columns line up.
#[test]
fn long_names_keep_the_columns() {
    let long = "a-name-that-goes-on-and-on-until-it-is-as-long-as-a-name-can-be";
    let c = many(14, |i| if i == 3 { long.to_string() } else { format!("web{i:03}") });
    let mut a = app(&c);
    a.servers[0].ips = (1..9).map(|i| format!("10.8.0.{i}")).collect();
    a.servers[1].last_login = super::app::Login::At("somebody-with-a-long-name".into(), a.now);
    a.servers[2].unreadable = Some("x".into());
    a.servers[2].last_upgrade = None;
    for (w, h) in SIZES {
        let problems = pane(&a, "Problems", w, h);
        let column =
            |head: &str, l: &str| l.chars().skip(problems[1].find(head).unwrap() - "│".len() + 1).collect::<String>();
        for l in problems.iter().skip(2).take(14) {
            assert!(column("PROBLEM", l).starts_with("problem nu"), "{problems:?}");
            assert!(l.ends_with(" by 15 Dec │"), "{l}");
        }
        assert!(problems.iter().any(|l| l.contains("  a-name-that-g") && l.contains("…  problem")), "{problems:?}");
        let servers = pane(&a, "Servers", w, h);
        let state = |l: &String| l.chars().position(|c| c == '✓');
        let mut states: Vec<usize> = servers.iter().filter_map(state).collect();
        states.dedup();
        assert_eq!(states.len(), 1, "{servers:?}");
        assert!(servers[1].contains("… ✓ fresh"), "a cut name keeps its distance too: {servers:?}");
        assert!(servers[1].contains("1 min ago "), "{servers:?}");
        assert!(servers[2].contains("10.8.0.1  10.8.0.2  ") && servers[2].contains(" more "), "{servers:?}");
        assert!(!servers[2].contains('…'), "only whole addresses: {servers:?}");
        assert!(servers.iter().any(|l| l.contains("Login  someb") && l.contains("17 Dec 17:32")), "{servers:?}");
        let unreadable = servers.iter().find(|l| l.contains("✖ unreadable       1 min ago ")).unwrap();
        assert!(!unreadable.contains("fresh"), "{servers:?}");
        assert!(servers.iter().any(|l| l.contains("Upgraded     — unknown ")), "{servers:?}");
    }
}

/// The time of the last login stands in one column, whoever it was.
#[test]
fn login_times_line_up() {
    let mut a = sample_app();
    for (w, h) in SIZES {
        for longest in ["admin", "somebody-with-a-long-name"] {
            a.servers[0].last_login = super::app::Login::At(longest.into(), a.now);
            let lines = pane(&a, "Servers", w, h);
            let logins = lines.iter().filter(|l| l.contains(" Dec ") && l.contains("Login  "));
            let mut at: Vec<usize> = logins.map(|l| l.chars().position(|c| c == ':').unwrap()).collect();
            assert!(at.len() > 4 && lines.iter().any(|l| l.contains("Login  ci ")), "{lines:?}");
            at.dedup();
            assert_eq!(at.len(), 1, "{lines:?}");
        }
    }
}

/// "reading unknown since" stands after the problem, and gives way to it where there is no room.
#[test]
fn a_problem_with_an_unknown_reading() {
    let mut c = many(2, |i| format!("web{i:03}"));
    let since = Since::parse("2026-12-17T14:40:00Z");
    c.problems[0] = Problem { unknown: since, ..Problem::new(ProblemKind::Zfs, "web000", "", "not healthy") };
    let long = "a long story ".repeat(12);
    c.problems[1] = Problem { unknown: since, ..Problem::new(ProblemKind::App, "web001", "", long.trim()) };
    let a = app(&c);
    for (w, h) in SIZES {
        let lines = pane(&a, "Problems", w, h);
        let row = |name: &str| lines.iter().find(|l| l.contains(name)).unwrap();
        assert!(row("web000").contains("not healthy; reading unknown since 16:40"), "{lines:?}");
        assert!(row("web001").contains("a long story a long") && !row("web001").contains("reading"), "{lines:?}");
        assert!(lines.windows(2).all(|p| width(&p[0]) == width(&p[1])), "{lines:?}");
    }
}

/// Nothing is claimed that isn't so.
#[test]
fn without_a_problem() {
    let says = |a: &App| -> Vec<String> {
        let lines = pane(a, "Problems", 120, 36);
        lines[1..5].iter().map(|l| l.trim_matches(['│', ' ']).to_string()).collect()
    };
    let none = |n| Check { problems: Vec::new(), ..many(n, |i| format!("web{i:03}")) };
    let mut a = app(&none(9));
    let all = ["✓ Nothing needs attention", "", "All 9 servers reported in the last 15 minutes."];
    assert_eq!(says(&a)[..3], all);
    assert_eq!(says(&a)[3], "Resolved problems are in the log.");
    a.servers[0].seen -= 20 * 60;
    assert_eq!(says(&a)[2], "8 of 9 servers reported in the last 15 minutes.");
    a.servers[1].held = Some(crate::status::State::Fresh);
    assert_eq!(says(&a)[2], "7 of 9 servers reported in the last 15 minutes.", "this check left one out");
    a.error = Some("could not check: x".into());
    assert_eq!(says(&a)[0], "! The last check that worked found no problems");
    assert_eq!(says(&app(&none(1)))[2], "The one server reported in the last 15 minutes.");
    assert_eq!(says(&app(&none(0)))[2], "No server has a file on the hub yet.");
}

/// How long an offline server has been up is not known.
#[test]
fn a_silent_server_is_not_said_to_be_up() {
    let mut a = sample_app();
    a.srv_sel = a.servers.iter().position(|s| s.name == "nas01").unwrap();
    let lines = pane(&a, "Servers", 120, 36);
    let at = lines.iter().position(|l| l.contains("nas01        ✖ offline  16:45   47 min ago ")).unwrap();
    assert!(lines[at + 2].contains("Up           —         Login  admin  15 Dec 10:00"), "{lines:?}");
}
