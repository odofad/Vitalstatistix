//! The pages: a server's page with nothing, little and far too much on it, the log's table, the
//! keys in the help, and the windows.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use super::app::{App, Pane, Ping, ProblemRow, Screen};
use super::look::{self, Depth};
use super::marks::Mark;
use super::mockups::{
    checked, row_of, sample, sample_all_paused, sample_app, sample_paused, sample_paused_well, sample_with_desktops,
};
use super::pages::max_scroll;
use super::tests::{cached, drawn, key, screen, vitals};
use crate::check::{Check, Pause};
use crate::fetch::{Cached, HubError};
use crate::problemlog::{Entry, Event};
use crate::side::Side;
use crate::since::Since;
use crate::status::{self, Problem, ProblemKind};

const SIZES: [(u16, u16); 2] = [(120, 36), (150, 42)];

/// The page of a server whose file has these values, with the problems that they raise.
fn page(edits: &[(&str, &str)]) -> App {
    let server = cached("web01", vitals("healthy-resolute.vitals", edits), 1);
    let problems = status::content_problems("web01", server.vitals.as_ref().unwrap());
    page_of(server, problems)
}

fn page_of(server: Cached, problems: Vec<Problem>) -> App {
    let mut c = Check { problems, ..sample() };
    c.fetched.servers = vec![server];
    let since = Since::parse("<=2026-12-16T20:30:00Z").unwrap();
    c.since = c.problems.iter().map(|p| ((p.kind, p.server.clone(), p.subject.clone()), since)).collect();
    let mut a = sample_app();
    checked(&mut a, &c);
    a.detail = Some("web01".into());
    a.screen = Screen::Detail;
    a
}

/// All of the page, from the top to where it ends, read by scrolling; borders and spaces between
/// words don't count.
fn whole(a: &App, w: u16, h: u16) -> String {
    let mut a = a.clone();
    let last = max_scroll(&a, Rect::new(0, 0, w, h));
    let mut rows = Vec::new();
    let step = usize::from(h) - 6;
    for top in (0..last).step_by(step).chain([last]) {
        a.scroll = top;
        let s = screen(&a, w, h);
        let body: Vec<String> = s.lines().skip(2).take(usize::from(h) - 3).map(str::to_string).collect();
        rows.truncate(top);
        rows.extend(body);
        // The last row counts what is still to come.
        rows.truncate(rows.len() - usize::from(last > 0));
    }
    let half = usize::from(w) / 2;
    let column = |from: usize| -> String {
        rows.iter().map(|l| l.chars().skip(from).take(half).collect::<String>() + "\n").collect()
    };
    let text = column(0) + &column(half);
    text.split(|c: char| c.is_whitespace() || "│║╭╮╰╯─".contains(c))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A reading that is a problem has that problem's mark, and no other has one.
#[test]
fn a_reading_has_the_mark_of_its_problem() {
    let old = [
        ("timestamp", "2026-12-19T10:20:00Z"),
        ("history_1_timestamp", "2026-12-19T10:10:00Z"),
        ("history_2_timestamp", "2026-12-19T10:00:00Z"),
    ];
    let long = |k: &'static [(&'static str, &'static str)]| [&old[..], k].concat();
    for (edits, line) in [
        (vec![("root_pct", "93")], "│ Root disk       ✖ 93 % "),
        (vec![("root_pct", "89")], "│ Root disk       89 % "),
        (vec![("home_pct", "93")], "│ Home disk       ✖ 93 % "),
        (vec![("failed_logins", "5")], "│ Failed logins   ! 5 in the last hour "),
        (vec![("failed_logins", "4")], "│ Failed logins   4 in the last hour "),
        (vec![("fail2ban", "banned 3")], "│ fail2ban        ! 3 addresses banned "),
        (vec![("failed_units", "a.service b.service")], "│ Failed units    ! a.service   ! b.service "),
        (vec![("zfs", "not_healthy")], "│ ZFS             ✖ not healthy "),
        (vec![("smart", "warning")], "│ SMART           ✖ a drive is failing   checked daily "),
        (vec![("smart", "warning"), ("smart_warning", "power loss expected")], "  power loss expected "),
        (vec![("smart", "warning"), ("smart_warning", "")], "│ SMART           ! a drive reports a warning "),
        (
            vec![("smart", "warning"), ("smart_last_seen", "2026-12-14")],
            "│ SMART           ! a drive that was failing is gone ",
        ),
        (vec![("smart", "warning"), ("smart_last_seen", "2026-12-14")], "  last seen 14 Dec 2026 "),
        (
            vec![("smart", "warning"), ("smart_last_seen", "2026-12-14")],
            "│ if the drive was replaced or removed on purpose: ",
        ),
        (
            vec![("smart", "warning"), ("smart_last_seen", "2026-12-14")],
            "│ sudo /usr/lib/stix/collect_vitals.sh --forget-drives ",
        ),
        (
            vec![("smart", "warning"), ("smart_unsure", "failing")],
            "│ SMART           ✖ a drive is failing   checked daily ",
        ),
        (vec![("smart", "warning"), ("smart_unsure", "maybe")], "│ SMART           ! a listed drive may be failing "),
        (vec![("smart", "warning"), ("smart_unsure", "failing")], "│ if no listed drive is failing: "),
        (
            vec![("smart", "warning"), ("smart_unsure", "failing")],
            "│ sudo /usr/lib/stix/collect_vitals.sh --forget-drives ",
        ),
        (
            vec![("smart", "warning"), ("smart_unsure", "maybe")],
            "│ sudo /usr/lib/stix/collect_vitals.sh --forget-drives ",
        ),
        (vec![("app_demo", "problem"), ("app_demo_problems", "down")], "│ demo            ! problem   down "),
        // Once over the limit is no problem yet; half an hour is.
        (vec![("mem_used_pct", "93")], "│ Memory used     93 % "),
        (
            long(&[("mem_used_pct", "93"), ("history_1_mem_used_pct", "92"), ("history_2_mem_used_pct", "95")]),
            "│ Memory used     ! 93 % ",
        ),
        (
            long(&[("gpu_util", "91"), ("history_1_gpu_util", "88"), ("history_2_gpu_util", "90")]),
            "│ GPU             ! 91 % ",
        ),
        (
            long(&[("nproc", "8"), ("load", "19.5"), ("history_1_load", "18.2"), ("history_2_load", "17.9")]),
            "│ Load            ! 19.5   8 cores ",
        ),
        (vec![("gpu_util", "not_present")], "│ GPU             — none fitted "),
        (
            vec![("gpu_util", "not_present"), ("gpu_card", "Intel")],
            "│ GPU             — not checked: no supported GPU tool ",
        ),
        (vec![("gpu_util", "not_present"), ("gpu_card", "Intel")], " Intel "),
        (vec![("gpu_util", "7"), ("gpu_card", "Intel")], "│ GPU             7 % "),
        (vec![("updates_available", "yes")], "   ! updates waiting "),
        (vec![("updates_available", "no")], "   none waiting "),
    ] {
        let a = page(&edits);
        for (w, h) in SIZES {
            let s = screen(&a, w, h);
            assert!(s.contains(line), "{line}: {s}");
            assert!(s.contains(&format!("─ Problems {} ─", a.problems.len())), "{s}");
        }
    }
}

/// The name of a graphics card takes no more room than the collector gives it, whatever the report holds.
#[test]
fn a_long_name_of_a_graphics_card_is_cut() {
    let shown = |n: usize| {
        let a = page(&[("gpu_util", "not_present"), ("gpu_card", &"¤".repeat(n))]);
        SIZES.map(|(w, h)| whole(&a, w, h).matches('¤').count())
    };
    assert_eq!((shown(80), shown(81), shown(2000)), ([80; 2], [79; 2], [79; 2]));
}

/// Far too much of everything: all of it is there when one scrolls, and the last row counts what
/// is still to come.
#[test]
fn nothing_vanishes_from_a_full_page() {
    let ips: Vec<String> =
        (1..40).map(|i| format!("10.8.0.{i}")).chain(["2001:db8:1234:5678:9abc:def0:1234:5678".into()]).collect();
    let units: Vec<String> = (0..30).map(|i| format!("a-unit-with-a-long-name-{i}.service")).collect();
    let sudo: Vec<String> = (10..40).map(|i| format!("person{i} 2026-12-17T14:{i}:00Z")).collect();
    let apps: Vec<(String, String)> = (0..16)
        .flat_map(|i| {
            let name = format!("app_{}{i}", "n".repeat(28));
            let says = (0..5).map(|r| format!("record {r} of app {i} {}", "goes on ".repeat(9).trim_end()));
            [(name.clone(), "problem".to_string()), (name + "_problems", says.collect::<Vec<_>>().join("|"))]
        })
        .collect();
    let (ips, units, sudo) = (ips.join(" "), units.join(" "), sudo.join("|"));
    let mut edits = vec![
        ("ips", ips.as_str()),
        ("failed_units", &units),
        ("sudo_recent", &sudo),
        ("apps_dir", "unsafe"),
        ("last_login", "somebody 2026-12-17T14:10:00Z"),
    ];
    edits.extend(apps.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    let a = page(&edits);
    for (w, h) in SIZES {
        let last = max_scroll(&a, Rect::new(0, 0, w, h));
        assert!(last > 0 && screen(&a, w, h).contains(&format!(" {last} more lines below")), "{}", screen(&a, w, h));
        let end = screen(&App { scroll: last, ..a.clone() }, w, h);
        assert!(end.contains(&format!(" {last} more lines above")) && !end.contains("below"), "{end}");
        let all = whole(&a, w, h);
        assert!(!all.contains('…'), "{all}");
        let words = ips.split(' ').chain(units.split(' ')).chain(["somebody", "person10", "person39"]);
        assert!(
            words.clone().all(|word| all.contains(word)),
            "{:?}",
            words.filter(|w| !all.contains(w)).collect::<Vec<_>>()
        );
        assert!((0..16).all(|i| all.matches(&format!(" of app {i} ")).count() >= 5), "{all}");
        // Each record is in Apps, and whole in Problems too.
        assert_eq!(all.matches("goes").count(), 2 * 16 * 5 * 9, "{all}");
    }
}

/// A desktop says when its last login wasn't one at the screen.
#[test]
fn a_last_login_over_ssh_says_so() {
    let login = ("last_login", "ann 2026-12-17T14:10:00Z");
    let line = |edits: &[(&str, &str)]| {
        let all = whole(&page(edits), 120, 36);
        all.lines().find(|l| l.contains("Last login")).unwrap_or_default().to_string()
    };
    assert!(line(&[login, ("last_login_via", "ssh")]).contains("over ssh"), "{}", line(&[login]));
    assert!(!line(&[login]).contains("ssh"));
    assert!(!line(&[login, ("last_login_via", "x")]).contains("over"), "no other word is known");
}

/// No file, none that can be read, an old one, or the hub away.
#[test]
fn a_server_that_says_little() {
    let vitals =
        || vitals("healthy-resolute.vitals", &[("sudo_recent", "none"), ("last_login", "none"), ("ips", "unknown")]);
    let problem = |kind, detail: &str| vec![Problem::new(kind, "web01", "", detail)];
    let never =
        Cached { vitals: None, unreadable: Some("last line is not end=1".into()), ..cached("web01", vitals(), 1) };
    let gone = App {
        servers: Vec::new(),
        ..page_of(cached("web01", vitals(), 1), problem(ProblemKind::Missing, "no file on the hub"))
    };
    let mut away = page_of(cached("web01", vitals(), 1), Vec::new());
    away.hub_error = Some(HubError::Unreachable("No route to host".into()));
    for (a, wants) in [
        (
            page_of(never, problem(ProblemKind::Unreadable, "last line is not end=1")),
            &[
                "│ Unreadable      ✖ last line is not end=1 ",
                "│ Readings        ○ no readable file from this server yet ",
                "─ Problems 1 ─",
                "│ ✖ UNREADABLE  last line",
            ][..],
        ),
        (
            page_of(cached("web01", vitals(), 900), problem(ProblemKind::Offline, "no vitals for 15 h")),
            &["│ State           ✖ offline ", "   15 h ago ", " as of its last report, 17 Dec 2026 02:32 "],
        ),
        (App { vitals: Default::default(), ..gone }, &["│ ! no file on the hub ", "│ ! MISSING  no file on the hub "]),
        (
            away,
            &[
                "✖ hub unreachable",
                "│ State           ✓ fresh ",
                "│ Last login      none ",
                "│ Addresses       — unknown ",
                "│ none  ",
                "│ ✓ none ",
            ],
        ),
    ] {
        for (w, h) in SIZES {
            for depth in [Depth::Exact, Depth::NoColour] {
                let s = screen(&App { depth, ..a.clone() }, w, h);
                assert!(wants.iter().all(|want| s.contains(want)), "{wants:?}: {s}");
                assert!(!s.contains(['╔', '▶']), "nothing to select, so no pane is in use: {s}");
            }
        }
    }
}

/// Its files arrive, and none can be read: that is its state, and never a good one.
#[test]
fn the_state_of_an_unreadable_server() {
    let of = |age, broken_ago| {
        let unreadable = Some("last line is not end=1".into());
        page_of(
            Cached { unreadable, broken_ago, ..cached("web01", vitals("healthy-resolute.vitals", &[]), age) },
            Vec::new(),
        )
    };
    for (age, broken_ago, state) in [
        (1, Some(0), "✖ unreadable   file arrived 17:32 "),
        (20, Some(60), "✖ unreadable   file arrived 17:31 "),
        (20, Some(86_400), "✖ unreadable   file arrived 16 Dec 17:32 "),
        (1, None, "✖ unreadable   "),
        // As its problems say, which leave out everything else.
        (900, Some(0), "✖ offline   "),
    ] {
        for (w, h) in SIZES {
            let s = screen(&of(age, broken_ago), w, h);
            assert!(s.contains(&format!("│ State           {state}")), "{state}: {s}");
            assert!(!s.contains("✓ fresh") && !s.contains("! stale"), "{s}");
            assert!(s.contains("│ Unreadable      ✖ last line is not end=1 "), "{s}");
        }
    }
}

/// Readings from before never look as if they were so now: one line says when they were taken,
/// and none of them stands out, marks included. The words and marks are the same.
#[test]
fn web_pages_have_a_pane_of_their_own_under_the_readings() {
    let address = format!("https://web.example.org/{}", "path/".repeat(35));
    let web = [
        ("web_1_name", "Forgejo"),
        ("web_1_addr", "http://10.8.0.12:3000"),
        ("web_2_name", "CUPS"),
        ("web_2_addr", "http://localhost:631"),
        ("web_2_note", "local"),
        ("web_3_name", "Open WebUI"),
        ("web_3_addr", ""),
        ("web_3_note", "unknown"),
        ("web_4_name", "Bad"),
        ("web_4_addr", "http://ann:x@a"),
        ("web_5_name", "Long"),
        ("web_5_addr", &address),
        ("web_5_note", "hand"),
    ];
    let a = page(&web);
    for (w, h) in SIZES {
        let last = App { scroll: max_scroll(&a, Rect::new(0, 0, w, h - 3)), ..a.clone() };
        let s = screen(&last, w, h);
        for line in [
            "╭─ Web pages ──",
            "── reported 17 Dec 2026 17:31 ─╮",
            "│ Forgejo     http://10.8.0.12:3000  ",
            "│ CUPS        http://localhost:631  ",
            "  this machine only ",
            "│ Open WebUI  — port unknown  ",
            "│ Long        https://web.example.org/path/",
        ] {
            assert!(s.contains(line), "{line}: {s}");
        }
        assert!(!s.contains("Bad") && !s.contains("ann"), "{s}");
        let long = s.lines().find(|l| l.contains("│ Long ")).unwrap();
        assert!(long.ends_with("… │") && !long.contains("by hand"), "the note went, then the path's end: {long}");
    }
    assert!(!whole(&page(&[]), 120, 36).contains("Web pages"), "nothing reported, no pane");
    // From an offline server: all quiet, marks too.
    let old = page_of(cached("web01", vitals("healthy-resolute.vitals", &web), 900), Vec::new());
    let old = App { scroll: max_scroll(&old, Rect::new(0, 0, 120, 33)), ..old };
    let (s, buf) = (screen(&old, 120, 36), drawn(&old, 120, 36));
    let top = s.lines().position(|l| l.contains("─ Web pages ")).unwrap();
    let texts = (top + 1..34).flat_map(|y| (1..119).map(move |x| (x, y as u16))).map(|p| &buf[p]);
    let colours: BTreeSet<String> =
        texts.filter(|c| !" │─╭╮╰╯".contains(c.symbol())).map(|c| format!("{:?}", c.fg)).collect();
    assert_eq!(colours.len(), 1, "{colours:?} {s}");
}

/// The line of a web page whose name is `x`, on a page of 120 columns.
fn web_line(address: &str, note: &str) -> String {
    let a = page(&[("web_1_name", "x"), ("web_1_addr", address), ("web_1_note", note)]);
    let s = screen(&App { scroll: max_scroll(&a, Rect::new(0, 0, 120, 33)), ..a.clone() }, 120, 36);
    let mut lines = s.lines().skip_while(|l| !l.contains("─ Web pages ")).skip(1);
    let line = lines.next().unwrap().trim_matches(['│', ' ']).to_string();
    assert!(lines.next().unwrap().starts_with('╰'), "one line: {s}");
    line
}

#[test]
fn a_web_address_shows_its_host_whole_or_not_at_all() {
    // Between the borders: a space, the name, two spaces, 113 columns, a space.
    let host = |w: usize| format!("http://{}.example.org:3000", "h".repeat(w - 24));
    let row = |rest: &str| format!("x  {rest}");
    let fills = host(113);
    assert_eq!(fills.len(), 113);
    assert_eq!(web_line(&fills, "local"), row(&fills), "it fills the line, so the note goes");
    assert_eq!(web_line(&host(114), "local"), row("address too long to show"));
    // The note goes first, then the end of the path.
    let with_note = host(94);
    assert_eq!(web_line(&with_note, "local"), row(&format!("{with_note}  this machine only")));
    assert_eq!(web_line(&host(95), "local"), row(&host(95)));
    let long = format!("{}/{}", host(40), "path/".repeat(30));
    assert_eq!(web_line(&long, "hand"), row(&format!("{}…", &long[..112])));
    // At least the first sign of the path stands behind the host.
    assert_eq!(web_line(&format!("{}/path", host(111)), ""), row(&format!("{}/…", host(111))));
    assert_eq!(web_line(&format!("{}/path", host(112)), ""), row("address too long to show"));
    assert_eq!(web_line(&format!("{fills}/"), ""), row("address too long to show"));
}

#[test]
fn old_readings_are_quiet() {
    let bad = [("zfs", "not_healthy"), ("root_pct", "93"), ("app_web", "problem"), ("sudo_recent", "none")];
    let of = |age, change: fn(&mut Cached)| {
        let mut server = cached("web01", vitals("healthy-resolute.vitals", &bad), age);
        change(&mut server);
        page_of(server, vec![Problem::new(ProblemKind::Offline, "web01", "", "a problem now")])
    };
    let now = of(1, |_| ());
    let left_out = of(20, |s| s.left_out = true);
    let unreadable = of(1, |s| s.unreadable = Some("last line is not end=1".into()));
    for (a, line) in [
        (&now, None),
        (&of(20, |_| ()), None),
        (&of(900, |_| ()), Some("as of its last report, 17 Dec 2026 02:32 ")),
        (&left_out, Some("as of its last report, 17 Dec 2026 17:12 ")),
        (&unreadable, Some("as of its last readable report, 17 Dec 2026 17:31 ")),
    ] {
        for (w, h) in SIZES {
            let (s, buf) = (screen(a, w, h), drawn(a, w, h));
            for reading in ["✖ not healthy", "✖ 93 %", "! problem", "— none fitted", "Hostname        test-a"] {
                assert!(s.contains(reading), "{reading}: {s}");
            }
            assert_eq!(s.contains(" as of "), line.is_some(), "{s}");
            assert!(line.is_none_or(|l| s.contains(l)), "{s}");
            // From the line on to the end of the left column, and the two upper panes on the right.
            let rows: Vec<&str> = s.lines().collect();
            let row = |what: &str| rows.iter().position(|l| l.contains(what)).unwrap();
            let left = (row(" Hostname ")..usize::from(h) - 1).map(|y| (0..w / 2, y));
            let right = (3..row("─ Problems ")).map(|y| (w / 2..w, y));
            let colours: BTreeSet<String> = left
                .chain(right)
                .flat_map(|(xs, y)| xs.map(move |x| (x, y as u16)))
                .map(|p| &buf[p])
                .filter(|c| !" │─╭╮╰╯".contains(c.symbol()))
                .map(|c| format!("{:?}", c.fg))
                .collect();
            assert_eq!(colours.len() == 1, line.is_some(), "{colours:?}: {s}");
        }
    }
}

/// The whole text and the whole time of each problem.
#[test]
fn a_servers_problems_are_not_cut() {
    let long = "a long story ".repeat(12);
    let mut problems = vec![Problem::new(ProblemKind::App, "web01", "an-app-with-a-long-name|x", long.trim())];
    problems.push(Problem::new(ProblemKind::Unit, "web02", "u", "of another server"));
    let a = page_of(cached("web01", vitals("healthy-resolute.vitals", &[]), 1), problems);
    for (w, h) in SIZES {
        let all = whole(&a, w, h);
        assert!(!all.contains('…') && !all.contains("another server"), "{all}");
        assert_eq!(all.matches("story").count(), 12, "{all}");
        assert!(screen(&a, w, h).contains("  before 16 Dec 2026 22:30 │"), "{}", screen(&a, w, h));
        assert!(all.contains("! AN-APP-WITH-") && all.contains("A-LONG-NAME"), "{all}");
    }
}

/// A problem whose reading is unknown says since when, after what it was.
#[test]
fn a_problem_with_an_unknown_reading() {
    let mut p = Problem::new(ProblemKind::Zfs, "web01", "", "not healthy");
    p.unknown = Since::parse("2026-12-17T14:40:00Z");
    let a = page_of(cached("web01", vitals("healthy-resolute.vitals", &[]), 1), vec![p]);
    for (w, h) in SIZES {
        let all = whole(&a, w, h);
        assert!(all.contains("✖ ZFS not healthy before 16 Dec 2026 22:30 reading unknown since 16:40"), "{all}");
    }
}

fn log(n: usize) -> App {
    let entry = |i: usize| Entry {
        at: Since::parse("2026-12-17T14:40:00Z").unwrap(),
        event: if i.is_multiple_of(2) { Event::Appeared } else { Event::Resolved },
        side: Side::Servers,
        kind: ProblemKind::App,
        server: if i == 0 { "s".repeat(63) } else { "web01".into() },
        subject: if i == 0 { "an-app-with-a-long-name|x".into() } else { "demo|x".into() },
        detail: if i == 0 { "a long story ".repeat(20) } else { format!("entry {i}") },
    };
    App { screen: Screen::Log, log: (0..n).map(entry).collect(), ..sample_app() }
}

/// The log's heads stay where they are, long texts go on in the next line, and End is the end.
#[test]
fn the_log_is_a_table() {
    for (w, h) in SIZES {
        assert!(screen(&log(0), w, h).contains("│ The log is empty. "));
        for n in [1, 14, 500] {
            let mut a = log(n);
            let heads = |a: &App| screen(a, w, h).lines().nth(3).unwrap().to_string();
            let top = heads(&a);
            assert!(
                top.starts_with("│ WHEN ") && ["  KIND ", "  SERVER ", "  WHAT "].iter().all(|x| top.contains(x)),
                "{top}"
            );
            // The oldest, which is the long one, is the last.
            a.scroll = max_scroll(&a, Rect::new(0, 0, w, h));
            let s = screen(&a, w, h);
            assert_eq!(heads(&a), top);
            assert_eq!(s.matches("story").count(), 20, "{s}");
            let server: usize = s.split(|c| c != 's').map(str::len).filter(|n| *n > 2).sum();
            assert_eq!(server, 63, "{s}");
            assert!(s.contains("AN-APP-WITH-") && s.contains("A-LONG-NAME") && !s.contains('…'), "{s}");
            if n == 500 {
                assert!(s.lines().rev().nth(2).unwrap().contains("  "), "{s}");
                assert!(!s.lines().rev().nth(2).unwrap()[3..].trim_matches(['│', ' ']).is_empty(), "no dead line: {s}");
            }
        }
        let event = |mark: Mark, word: &str| format!("  {} {word}  entry ", mark.symbol());
        let s = screen(&log(14), w, h);
        assert!(s.contains(&event(Mark::Look, "APPEARED")) && s.contains(&event(Mark::Good, "RESOLVED")), "{s}");
    }
}

/// Only the entries that show are written: scrolling moves the same lines, also through an entry
/// of many lines.
#[test]
fn the_log_scrolls_line_by_line() {
    for (w, h) in SIZES {
        let mut a = log(60);
        a.log.swap(0, 57);
        let last = max_scroll(&a, Rect::new(0, 0, w, h));
        let rows = |a: &App| screen(a, w, h).lines().skip(4).take(usize::from(h) - 6).map(str::to_string).collect();
        let mut before: Vec<String> = rows(&a);
        assert!(last > 5, "{last}");
        for scroll in 1..=last {
            a.scroll = scroll;
            let now: Vec<String> = rows(&a);
            assert_eq!(now[..now.len() - 1], before[1..], "{scroll}");
            before = now;
        }
        // Further than the end is the end.
        a.scroll = last + 9;
        assert_eq!(rows(&a), before);
    }
}

/// The bold words of each line on the screen.
fn bold(a: &App, w: u16, h: u16) -> Vec<String> {
    let buf = drawn(a, w, h);
    let line = |y: u16| -> String {
        let cell = |x: u16| &buf[(x, y)];
        let shown = |x| if cell(x).modifier.contains(Modifier::BOLD) { cell(x).symbol() } else { "\u{1}" };
        (1..w - 1)
            .map(shown)
            .collect::<String>()
            .split('\u{1}')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("|")
    };
    (2..h - 1).map(line).filter(|l| !l.is_empty()).collect()
}

#[test]
fn every_key_in_the_help_looks_like_one() {
    let mut a = App { screen: Screen::Help, ..sample_app() };
    let mut found = Vec::new();
    for top in 0..=max_scroll(&a, Rect::new(0, 0, 120, 36)) {
        a.scroll = top;
        let all = bold(&a, 120, 36);
        found.extend(if top == 0 { all } else { all.last().cloned().into_iter().collect() });
    }
    found.dedup();
    for want in [
        "stix in a nutshell",
        "Enter",
        "F1",
        "Tab, Left, Right",
        "Up, Down, Home",
        "Enter or d",
        "l or L",
        "F1 or ?",
        "Up, Down, PgUp, PgDn, Home, End",
        "Esc",
        "a",
        "q",
        "r",
        "l",
        "e",
        "c",
        "Troubleshooting",
    ] {
        assert!(found.iter().any(|f| f == want), "{want}: {found:?}");
    }
    let short: Vec<&String> = found.iter().filter(|f| f.chars().count() <= 2).collect();
    assert!(short.iter().all(|f| ["r", "l", "e", "c", "p", "a", "q", "F1"].contains(&f.as_str())), "{short:?}");
}

/// Lines of ping are whole in its window, on the dashboard and over a page.
#[test]
fn the_windows_hold_their_text() {
    let mut a = sample_app();
    a.focus = Pane::Servers;
    let line = "64 bytes from 2001:db8:1234:5678:9abc:def0:1234:5678: icmp_seq=1 ttl=64 time=0.412 ms";
    a.ping = Some(Ping { target: "n".repeat(70), lines: vec![line.into()], done: true });
    for open in [Screen::Dashboard, Screen::Detail] {
        a.screen = open;
        a.detail = Some("gw02".into());
        for (w, h) in SIZES {
            let s = screen(&a, w, h);
            assert!(
                line.split(' ').all(|word| s.contains(word)) && s.contains("n… ─") == (open == Screen::Dashboard),
                "{s}"
            );
            assert!(s.contains("  any key closes "), "{s}");
            assert_eq!(bold(&a, w, h).last().unwrap(), "any key");
        }
    }
    a.ping = None;
    a.on_key(key(KeyCode::Esc));
    a.screen = Screen::Log;
    a.on_key(key(KeyCode::Char('c')));
    assert!(screen(&a, 120, 36).contains("  y clear   any other key keep it "));
    assert_eq!(bold(&a, 120, 36), ["Clear the problem log?", "y|any other key"]);
}

/// A character of two or more columns that a window covers a part of is gone: that part would be
/// drawn over the window's border.
#[test]
fn a_window_cuts_no_character_in_two() {
    let ping = || Some(Ping { target: "web01 10.8.0.1".into(), lines: vec!["x".into(); 30], done: true });
    // Of two, three and four columns.
    for (text, shows) in [("日本語", "日 本 語 "), ("\u{17d8}", "\u{17d8}  \u{17d8}  "), ("क्ष्म्य", "क्ष्म्य   क्ष्म्य   ")]
    {
        let units = text.repeat(150);
        let page = page(&[("failed_units", &units)]);
        // The window is 90 wide, and starts within the values of the panes on the left, each time
        // a column further.
        for w in (140..=150).step_by(2) {
            let under = screen(&page, w, 42);
            assert!(under.contains(shows), "{under}");
            let x = (w - 90) / 2;
            for (a, rows) in
                [(App { ping: ping(), ..page.clone() }, 35), (App { confirm_clear: true, ..page.clone() }, 7)]
            {
                let buf = drawn(&a, w, 42);
                let edge: String = (0..rows).map(|y| buf[(x, (42 - rows) / 2 + y)].symbol()).collect();
                let sides = "│".repeat(usize::from(rows) - 2);
                assert_eq!(edge, format!("╭{sides}╰"), "{w}\n{}", screen(&a, w, 42));
            }
        }
    }
}

/// Every page and every window, with nothing in it and with far too much.
fn every_page() -> Vec<App> {
    let nothing = Check { problems: Vec::new(), ..sample() };
    let mut empty = sample_app();
    checked(
        &mut empty,
        &Check { fetched: crate::fetch::Fetched { servers: Vec::new(), ..nothing.fetched }, ..nothing },
    );
    let name = "日本語-a-server-with-a-very-long-name.of.a.deep.domain.example.org";
    let long = "日本語 text without an end ".repeat(12);
    let address = format!("https://a/{}", "x".repeat(190));
    let web = [
        ("web_1_name", "x"),
        ("web_1_addr", ""),
        ("web_1_note", "unknown"),
        ("web_2_name", "y"),
        ("web_2_addr", &address),
    ];
    let lots =
        [("ips", long.trim()), ("failed_units", long.trim()), ("app_web", "problem"), ("app_web_problems", &long)];
    let lots = [&lots[..], &web[..]].concat();
    let server = cached(name, vitals("healthy-resolute.vitals", &lots), 1);
    let mut problems = status::content_problems(name, server.vitals.as_ref().unwrap());
    problems.push(Problem::new(ProblemKind::Hub, "hub", "", long.clone()));
    let mut full = page_of(server, problems);
    full.detail = Some(name.into());
    let entry = |event| Entry {
        at: Since::parse("<=2025-12-16T20:30:00Z").unwrap(),
        event,
        side: Side::Servers,
        kind: ProblemKind::App,
        server: name.into(),
        subject: long.clone(),
        detail: long.clone(),
    };
    full.log = vec![entry(Event::Appeared), entry(Event::Resolved)];
    let mut unread = full.clone();
    unread.vitals.clear();
    let mut away = full.clone();
    away.error = Some(long.clone());
    let fresh = App::new("10.8.0.1", crate::clock::Local { offset: 0 }, 0);
    let ping = |lines: Vec<String>, done| Some(Ping { target: format!("{name} 10.8.0.1"), lines, done });
    let mut all = vec![
        App { ping: ping(Vec::new(), false), screen: Screen::Dashboard, ..full.clone() },
        App { ping: ping(vec![long.clone(); 9], true), screen: Screen::Detail, ..full.clone() },
        App { confirm_clear: true, screen: Screen::Log, ..full.clone() },
        App { screen: Screen::Dashboard, ..away },
        unread,
    ];
    // These two say the same whatever the data.
    all.extend([Screen::Help, Screen::About].map(|screen| App { screen, ..full.clone() }));
    for data in [fresh, empty, full] {
        all.extend([Screen::Dashboard, Screen::Detail, Screen::Log].map(|screen| App { screen, ..data.clone() }));
    }
    all
}

/// The run loop measures a page before anything looks at the size of the window, and a window can
/// have any size: none may end the program.
fn takes_sizes(sizes: &[(u16, u16)]) {
    let pages = every_page();
    let next = AtomicUsize::new(0);
    // One size for all the pages: ratatui then divides the window once and not for each of them.
    let work = || {
        while let Some(&(w, h)) = sizes.get(next.fetch_add(1, Ordering::Relaxed)) {
            for app in &pages {
                let last = max_scroll(app, Rect::new(0, 0, w, h));
                drawn(&App { scroll: last, ..app.clone() }, w, h);
            }
        }
    };
    thread::scope(|s| (0..4).for_each(|_| drop(s.spawn(work))));
}

/// Every width, every height, and all the small windows.
#[test]
fn every_page_takes_every_width_and_height() {
    let small = (1..=30).flat_map(|w| (1..=6).map(move |h| (w, h)));
    let sizes: Vec<_> = small.chain((1..=160).map(|w| (w, 36))).chain((1..=50).map(|h| (120, h))).collect();
    takes_sizes(&sizes);
}

/// All 8000 sizes: `cargo test --release every_page_takes_every_size -- --ignored`.
#[test]
#[ignore = "takes minutes"]
fn every_page_takes_every_size() {
    takes_sizes(&(1..=160).flat_map(|w| (1..=50).map(move |h| (w, h))).collect::<Vec<_>>());
}

/// What the row of a paused server says, in the smallest window and with names of any length.
#[test]
fn a_paused_server_in_the_list() {
    let row = |a: &App, name: &str| {
        let s = screen(a, 120, 36);
        let found = |l: &&str| l.contains(&format!(" {name} ")) && !l.contains("servers are paused:");
        s.lines().find(found).unwrap_or_else(|| panic!("{name}: {s}")).to_string()
    };
    let long = |n: usize| format!("web03{}", "x".repeat(n - 5));
    for (n, says) in
        [(12, "○ paused since 11 Nov 2026  ! 36 days"), (16, "○ paused since 11 Nov   ! 36 days"), (20, "! 36 days")]
    {
        let (name, mut c, mut a) = (long(n), sample_paused(true), sample_app());
        let pause = c.paused.remove("web03").unwrap();
        c.paused.insert(name.clone(), pause);
        checked(&mut a, &c);
        a.focus = Pane::Servers;
        a.srv_sel = a.row_count() - 1;
        assert!(row(&a, &name).contains(says) && row(&a, &name).contains("○ paused"), "{}", row(&a, &name));
    }
    // One that still reports is judged as ever; the note goes first when its row has no room.
    let mut a = sample_app();
    checked(&mut a, &sample_paused(true));
    assert!(row(&a, "gw02").contains("✓ fresh    2 min ago  pause set 17:05"), "{}", row(&a, "gw02"));
    let mut c = sample_paused(true);
    c.fetched.servers[0].name = "hub01xxxxxxxxxxxx".into();
    checked(&mut a, &c);
    assert!(!row(&a, "gw02").contains("pause set"), "{}", row(&a, "gw02"));
    // Silent between two checks: it is off then, and its page says so too.
    checked(&mut a, &sample_paused(true));
    let with_problem = status::Problem::new(ProblemKind::Logins, "gw02", "", "14 failed SSH logins in the last hour");
    a.problems = vec![ProblemRow { problem: with_problem, since: None }];
    a.set_now(a.now + 20 * 60);
    assert!(a.problems.is_empty(), "its problems go with it");
    assert!(row(&a, "gw02").contains("○ paused since 17 Dec    ! 2 problems"), "{}", row(&a, "gw02"));
    assert!(screen(&a, 120, 36).contains("3 servers are paused: backup02, gw02, web03"));
    a.focus = Pane::Servers;
    a.srv_sel = row_of(&a, "gw02");
    a.on_key(key(KeyCode::Enter));
    let s = screen(&a, 120, 36);
    assert!(s.contains("○ paused since 17 Dec 2026 17:05") && s.contains("LOGINS"), "by its last report: {s}");
}

/// A problem that a paused server had takes the tick away, here and in the top line, on both pages.
#[test]
fn a_paused_server_that_had_a_problem() {
    let mut a = sample_app();
    checked(&mut a, &sample_paused(true));
    a.focus = Pane::Servers;
    a.srv_sel = row_of(&a, "backup02");
    let s = screen(&a, 120, 36);
    for text in [
        "Servers ○ 1 paused with a problem ",
        "│ No problems on servers that are reporting. ",
        "│ paused with a problem when last seen: backup02 ",
        "│ 2 servers are paused: backup02, web03 ",
        "○ paused since 17 Dec     ! 1 problem ",
    ] {
        assert!(s.contains(text), "{text}: {s}");
    }
    assert!(!s.contains("Nothing needs attention") && !s.contains("✓ no problems"), "{s}");
    // This client never saw it report: its file says the same.
    a.silent.clear();
    assert_eq!(a.paused_with_problems(), ["backup02"]);
    // Both marks when there is room, else the problem.
    a.paused.get_mut("backup02").unwrap().since -= 40 * 24 * 3600;
    assert!(screen(&a, 160, 36).contains("! 1 problem  ! 40 days"), "{}", screen(&a, 160, 36));
    // A check that failed says so first.
    a.error = Some("could not check".into());
    let s = screen(&a, 120, 36);
    assert!(
        s.contains("The last check that worked found no problems") && s.contains("when last seen: backup02"),
        "{s}"
    );

    checked(&mut a, &sample_paused_well());
    let s = screen(&a, 120, 36);
    assert!(s.contains("✓ Nothing needs attention") && s.contains("Servers ✓ no problems"), "{s}");
    assert!(s.contains("2 servers are paused: backup02, web03") && !s.contains("when last seen"), "{s}");

    checked(&mut a, &sample_paused(true));
    a.srv_sel = row_of(&a, "backup02");
    a.on_key(key(KeyCode::Enter));
    let s = screen(&a, 120, 36);
    assert!(s.contains("Problems at its last report") && !s.contains("as of its last report"), "{s}");
}

/// That no server has a problem says nothing then: no tick anywhere.
#[test]
fn every_server_is_paused() {
    let mut a = sample_app();
    checked(&mut a, &sample_all_paused());
    a.silent.clear();
    let s = screen(&a, 120, 36);
    let nobody = "│ No server is reporting; 2 are paused: backup02, gw02 ";
    assert!(s.contains("Servers — none reporting ") && s.contains(nobody), "{s}");
    assert!(s.contains("│ paused with a problem when last seen: ") && !s.contains("✓ no problems"), "{s}");
    assert!(!s.contains("Nothing needs") && !s.contains("in the last 15 minutes"), "{s}");
    // One of them still reports: it counts, and isn't among the paused.
    let heard = Some(a.now - 60);
    *a.paused.get_mut("gw02").unwrap() = Pause { since: a.now - 120, off: false, heard };
    let s = screen(&a, 120, 36);
    assert!(s.contains("The one server reported in the last 15 minutes.") && !s.contains("none reporting"), "{s}");
    assert!(s.contains("1 server is paused: backup02 "), "{s}");
    // A check that failed is said first.
    checked(&mut a, &sample_all_paused());
    a.error = Some("could not check".into());
    let s = screen(&a, 120, 36);
    assert!(s.contains("The last check that worked") && s.contains("No server is reporting; 2 are paused"), "{s}");
    // The other page open: the top line goes on saying it.
    let mut a = sample_with_desktops();
    checked(&mut a, &sample_all_paused());
    assert!(screen(&a, 150, 42).contains("Servers — none reporting "), "{}", screen(&a, 150, 42));
}

/// After this computer slept, a pause hides no more than it did before: the silence since is this computer's own.
#[test]
fn a_sleep_switches_no_server_off() {
    let mut a = sample_app();
    checked(&mut a, &sample_paused(true));
    a.asleep_since = Some(a.now);
    a.set_now(a.now + 8 * 3600);
    let s = screen(&a, 120, 36);
    assert_eq!(a.all_paused(), ["backup02", "web03"], "gw02 reported until then");
    assert!(s.contains("No problems on servers that were reporting ") && s.contains("was fresh"), "{s}");
    assert!(s.contains("2 servers are paused: backup02, web03 ") && s.contains("Nothing newer is known yet."), "{s}");
    assert!(s.contains("Servers ○ 1 paused with a problem ") && !s.contains("in the last 15 minutes"), "{s}");
    assert!(screen(&a, 160, 36).contains("pause set 17:05"), "{}", screen(&a, 160, 36));
    // The hub still doesn't answer: now the silence counts.
    a.sleep_is_over();
    a.set_now(a.now);
    assert_eq!(a.all_paused(), ["backup02", "gw02", "web03"]);

    let mut a = sample_app();
    checked(&mut a, &sample_paused_well());
    a.asleep_since = Some(a.now);
    let s = screen(&a, 120, 36);
    assert!(s.contains("There were no problems before this computer slept") && s.contains("had no problems"), "{s}");
    assert!(s.contains("2 servers are paused: backup02, web03 "), "{s}");

    let mut a = sample_app();
    checked(&mut a, &sample_all_paused());
    a.asleep_since = Some(a.now);
    let s = screen(&a, 120, 36);
    assert!(s.contains("No server was reporting; 2 are paused: backup02, gw02 "), "{s}");
    assert!(s.contains("Servers — none reporting ") && !s.contains("that were reporting"), "{s}");
}

/// What is said about how many reported leaves the paused servers out.
#[test]
fn paused_servers_are_counted_apart() {
    let mut a = sample_app();
    let mut c = sample_paused_well();
    c.fetched.servers.retain(|s| !["nas01", "pve02"].contains(&s.name.as_str()));
    checked(&mut a, &c);
    let on = c.fetched.servers.len() - 1;
    assert!(screen(&a, 120, 36).contains(&format!("All {on} servers reported in the last 15 minutes.")));
}

#[test]
fn a_pause_in_the_log_is_no_problem() {
    let mut a = sample_app();
    let at = Since::parse("2026-12-17T10:00:00Z").unwrap();
    let (server, subject, detail) = ("web03".to_string(), String::new(), "switched off on purpose".to_string());
    let (event, side, kind) = (Event::Appeared, Side::Servers, ProblemKind::Paused);
    a.log = vec![Entry { at, event, side, kind, server, subject, detail }];
    a.screen = Screen::Log;
    let s = screen(&a, 120, 36);
    assert!(s.contains("PAUSED  web03   ○ APPEARED"), "{s}");
}

/// The smallest window has room for the logo; a smaller one shows no page at all.
#[test]
fn the_logo_of_about_has_the_accent_colour() {
    let mut a = sample_app();
    a.open(Screen::About);
    let accent = look::accent().fg.unwrap();
    let strokes = drawn(&a, 120, 36).content.iter().filter(|cell| cell.symbol() == "\\" && cell.fg == accent).count();
    assert_eq!(strokes, crate::about::LOGO.concat().matches('\\').count());
    assert!(!screen(&a, 80, 24).contains(r"\__/"));
}
