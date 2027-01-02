//! The desktops' page: its keys, its list and what it says about desktops that are off or away.

use std::collections::BTreeMap;
use std::time::Duration;

use ratatui::crossterm::event::KeyCode;
use ratatui::style::{Modifier, Style};

use super::app::{App, Pane, Screen};
use super::desktops::DesktopsPage;
use super::look;
use super::mockups::{sample_app, sample_desktops, sample_with_desktops};
use super::tests::{drawn, key, screen};
use crate::desktops::{Desktop, Desktops, Seen};
use crate::fetch::HubError;
use crate::status::{Problem, ProblemKind};

const SIZES: [(u16, u16); 2] = [(120, 36), (150, 42)];

fn press(a: &mut App, keys: &[KeyCode]) {
    for k in keys {
        a.on_key(key(*k));
    }
}

fn line(a: &App, w: u16, h: u16, with: &str) -> String {
    let s = screen(a, w, h);
    s.lines().find(|l| l.contains(with)).unwrap_or_else(|| panic!("no {with:?} in\n{s}")).to_string()
}

/// How `text` looks where it first stands.
fn style(a: &App, text: &str) -> Style {
    let buf = drawn(a, 120, 36);
    let rows = (0..36).map(|y| (0..120).map(|x| buf[(x, y)].symbol()).collect::<Vec<_>>());
    let found = rows.enumerate().find_map(|(y, row)| {
        (0..row.len()).find(|x| row[*x..].concat().starts_with(text)).map(|x| (u16::try_from(x).unwrap(), y))
    });
    let (x, y) = found.unwrap_or_else(|| panic!("no {text:?}"));
    buf[(x, u16::try_from(y).unwrap())].style()
}

/// Without the desktops nothing of their page is there, and its keys do nothing.
#[test]
fn a_client_that_reads_no_desktops_has_no_page_for_them() {
    let mut a = sample_app();
    let before = screen(&a, 120, 36);
    assert!(!before.contains("esktops"), "{before}");
    press(&mut a, &[KeyCode::Char('2')]);
    assert_eq!(screen(&a, 120, 36), before);
    press(&mut a, &[KeyCode::Char('l'), KeyCode::Char('1')]);
    assert_eq!(a.screen, Screen::Log);
    assert!(!screen(&a, 120, 36).contains("esktops"));
}

#[test]
fn one_and_two_switch_and_each_page_keeps_its_place() {
    let mut a = sample_with_desktops();
    press(&mut a, &[KeyCode::Tab, KeyCode::Down, KeyCode::Down]);
    assert_eq!((a.pane(), a.selected()), (Pane::Servers, Some("sound01")));
    press(&mut a, &[KeyCode::Char('1')]);
    assert_eq!((a.pane(), a.selection(Pane::Problems)), (Pane::Problems, 0), "the servers' own");
    press(&mut a, &[KeyCode::Down, KeyCode::Char('2')]);
    assert_eq!(a.selected(), Some("sound01"));
    a.set_desktops(&sample_desktops());
    assert_eq!(a.selected(), Some("sound01"), "also after a check");
    // From the log, but not from a page about one desktop.
    press(&mut a, &[KeyCode::Char('l'), KeyCode::Char('1')]);
    assert_eq!((a.screen, a.selection(Pane::Problems)), (Screen::Dashboard, 1));
    press(&mut a, &[KeyCode::Char('2'), KeyCode::Enter, KeyCode::Char('1')]);
    assert_eq!((a.screen, a.detail.as_deref()), (Screen::Detail, Some("sound01")));
    press(&mut a, &[KeyCode::Esc]);
    assert!(screen(&a, 120, 36).contains("─ Desktops 6 ─"), "Esc goes back to the page it came from");
}

#[test]
fn the_open_page_stands_out_in_the_header() {
    let mut a = sample_with_desktops();
    let bold = |a: &App, name: &str| style(a, name).add_modifier.contains(Modifier::BOLD);
    assert!(bold(&a, "Desktops") && !bold(&a, "Servers"));
    press(&mut a, &[KeyCode::Char('1')]);
    assert!(bold(&a, "Servers") && !bold(&a, "Desktops"));
}

#[test]
fn silence_is_quiet_and_what_to_look_at_is_not() {
    let a = sample_with_desktops();
    for (text, want) in [
        ("● reporting", look::accent()),
        ("○ last seen", look::quiet()),
        ("○ never", look::quiet()),
        ("! 1 problem", look::look()),
        ("! 36 days", look::look()),
        ("Only desktops", look::quiet()),
        ("1 other had", look::quiet()),
    ] {
        assert_eq!(style(&a, text).fg, want.fg, "{text}");
    }
}

/// The mark is never cut away: the time gets shorter first, and the days go when both don't fit.
#[test]
fn a_long_name_leaves_room_for_the_mark() {
    let away = |name: &str| {
        let mut found = sample_desktops();
        let i = found.rows.iter().position(|r| r.name == "render03").unwrap();
        found.rows[i].name = name.into();
        found.fetched.servers.iter_mut().filter(|c| c.name == "render03").for_each(|c| c.name = name.into());
        found.silent =
            vec![Problem::new(ProblemKind::Zfs, name, "", "x"), Problem::new(ProblemKind::Disk, name, "", "y")];
        let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
        a.set_desktops(&found);
        press(&mut a, &[KeyCode::Char('2')]);
        a
    };
    let row = |name: &str, w, h| line(&away(name), w, h, " ○ last seen 11 Nov");
    assert!(row("render03", 120, 36).contains("○ last seen 11 Nov  "), "{}", row("render03", 120, 36));
    assert!(row("render03", 120, 36).ends_with("  ! 2 problems │"), "{}", row("render03", 120, 36));
    assert!(row("render03", 150, 42).ends_with("○ last seen 11 Nov 09:12    ! 2 problems  ! 36 days │"));
    let long = line(&away("render-station-number-3"), 120, 36, "! 2 problems");
    assert!(long.contains("○ last seen  "), "{long}");
}

/// Between two checks, or when they fail: one that is no longer heard from is not "reporting", and its
/// problems go where those of silent ones are.
#[test]
fn a_desktop_goes_silent_between_checks() {
    let mut a = sample_with_desktops();
    a.set_now(a.now + 8 * 60);
    assert!(line(&a, 120, 36, "Problems 4").contains("Desktops 6"));
    a.set_now(a.now + 60);
    let s = screen(&a, 120, 36);
    assert!(s.contains("Problems 3") && s.contains("sound01      ○ last seen 17 Dec 17:26  ! 1 problem"), "{s}");
    assert!(s.contains("2 others had a problem when last seen: grade01, sound01 "), "{s}");
    assert!(s.lines().next().unwrap().contains("Desktops ✖ 2 ! 1 "), "{s}");
    a.set_now(a.now + 3600);
    let s = screen(&a, 120, 36);
    assert!(s.contains("Problems 0") && s.contains("│ No desktop is reporting now. "), "{s}");
    assert!(s.contains("4 others had a problem when last seen: ") && !s.contains("Nothing needs"), "{s}");
    assert!(s.lines().next().unwrap().contains("Desktops — none reporting "), "{s}");
    assert_eq!(style(&a, "— none reporting").fg, look::quiet().fg);
    assert_eq!(style(&a, "No desktop is reporting now.").fg, look::quiet().fg);
}

#[test]
fn a_folder_that_cannot_be_read_leaves_the_last_known_list() {
    let mut found = sample_desktops();
    let why = "remote readdir(\"/files\"): Permission denied";
    found.fetched.hub_error = Some(HubError::FolderUnreadable(why.into()));
    found
        .problems
        .insert(0, Problem::new(ProblemKind::Hub, "10.8.0.1", "", format!("desktops could not be read: {why}")));
    let mut a = sample_with_desktops();
    a.set_desktops(&found);
    for (w, h) in SIZES {
        let s = screen(&a, w, h);
        for want in [
            "│ ✖ The desktops' folder on the hub can't be read. ",
            "│   remote readdir(\"/files\"): Permission denied ",
            "│   The last reports are still shown. F1 says under ",
            "● hub reachable",
            "▶ edit01       ● reporting ",
            "✖ HUB ",
        ] {
            assert!(s.contains(want), "{w}x{h} lacks {want:?}:\n{s}");
        }
    }
    // The last block is whole, or not there.
    press(&mut a, &[KeyCode::Tab, KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Down]);
    assert!(screen(&a, 120, 36).contains("▶ cut04 "));
    a.set_desktops(&sample_desktops());
    assert!(!screen(&a, 120, 36).contains("can't be read"), "it is over");
}

#[test]
fn before_and_without_an_answer() {
    let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
    press(&mut a, &[KeyCode::Char('2')]);
    let s = screen(&a, 120, 36);
    assert_eq!(s.matches("● checking …").count(), 2, "{s}");
    assert!(s.lines().next().unwrap().contains("Desktops      "), "no count yet: {s}");
    a.desktops.as_mut().unwrap().error = Some("desktops could not be read: disk full".into());
    let s = screen(&a, 120, 36);
    assert!(s.contains("○ not checked yet") && s.contains("✖ Desktops could not be read: disk full "), "{s}");
    // A check that failed as a whole says so here too.
    let mut a = sample_with_desktops();
    a.error = Some("could not check: disk full".into());
    let s = screen(&a, 120, 36);
    assert!(s.contains("✖ Could not check: disk full ") && s.contains("● reporting"), "{s}");
}

/// The expected desktop that never came has nothing to open or to ping.
#[test]
fn one_that_never_reported() {
    let mut a = sample_with_desktops();
    press(&mut a, &[KeyCode::Tab]);
    a.select(99);
    assert_eq!(a.selected(), Some("cut04"));
    let foot = screen(&a, 120, 36).lines().last().unwrap().to_string();
    assert!(!foot.contains("details") && !foot.contains("ping"), "{foot}");
    for k in [KeyCode::Enter, KeyCode::Char('p')] {
        press(&mut a, &[k]);
        assert_eq!((a.screen, a.ping.is_none()), (Screen::Dashboard, true));
        assert_eq!(a.message.as_ref().unwrap().text, "cut04 never reported");
    }
}

/// How many rows don't show stands over the lines that are always there.
#[test]
fn more_problems_than_there_is_room_for() {
    let mut found = sample_desktops();
    let many = (0..40)
        .map(|i| Problem::new(ProblemKind::Unit, "edit01", format!("{i}.service"), format!("{i}.service failed")));
    found.problems = many.collect();
    let mut a = sample_with_desktops();
    a.set_desktops(&found);
    let shown = |a: &App| {
        let s = screen(a, 120, 36);
        let left: Vec<String> = s.lines().map(|l| l.chars().take(64).collect()).collect();
        left[left.len() - 5..].to_vec()
    };
    let end = shown(&a);
    assert!(
        end[0].contains("13 more below") && end[1].contains("Only desktops") && end[2].contains("1 other"),
        "{end:?}"
    );
    a.select(39);
    let s = screen(&a, 120, 36);
    assert!(s.contains("▶ ! UNIT  edit01   39.service failed") && s.contains("13 more above"), "{s}");
}

#[test]
fn nothing_wrong_on_any_desktop() {
    let mut found = sample_desktops();
    found.problems.clear();
    found.silent.clear();
    let mut a = sample_with_desktops();
    a.set_desktops(&found);
    let s = screen(&a, 120, 36);
    for want in
        ["✓ Nothing needs attention", "3 of 6 desktops reported in the last 15 minutes.", "Only desktops that are"]
    {
        assert!(s.contains(want), "{s}");
    }
    assert!(!s.contains("when last seen") && s.contains("Desktops ✓ no problems"), "{s}");
}

/// What a silent one had may not be solved: no tick, neither on the page nor over the servers'.
#[test]
fn nothing_wrong_but_for_silent_ones() {
    let mut found = sample_desktops();
    found.problems.clear();
    let mut a = sample_with_desktops();
    a.set_desktops(&found);
    for (w, h) in SIZES {
        let s = screen(&a, w, h);
        for want in [
            "Desktops ○ 1 silent with a problem ",
            "│ No problems on desktops that are reporting. ",
            "│ 1 other had a problem when last seen: grade01 ",
        ] {
            assert!(s.contains(want), "{want}: {s}");
        }
        assert!(!s.contains("Nothing needs") && !s.contains("✓ no problems"), "{s}");
    }
    for text in ["○ 1 silent with a problem", "No problems on desktops that are"] {
        assert_eq!(style(&a, text).fg, look::quiet().fg, "{text}");
    }
    found.silent.push(Problem::new(ProblemKind::Zfs, "render03", "", "x"));
    a.set_desktops(&found);
    press(&mut a, &[KeyCode::Char('1')]);
    assert!(screen(&a, 120, 36).contains("Desktops ○ 2 silent with a problem "));
    // A problem of one that reports counts as ever.
    a.set_desktops(&sample_desktops());
    assert!(screen(&a, 120, 36).contains("Desktops ✖ 2 ! 2 "));
}

/// A client with an empty log, and a desktop that was silent before it came: its last report had a full
/// disk. No tick anywhere.
#[test]
fn a_new_client_and_a_silent_desktop_with_a_full_disk() {
    let found = crate::desktops::tests::seen_by_a_new_client("render03", &[("root_pct", "95")]);
    assert_eq!(found.problems, [], "not listed");
    let says = found.report(crate::clock::Local { offset: 0 });
    assert_eq!(says, "No desktop is reporting now; 1 silent with an open problem: render03 (1 desktop, 0 reporting)\n");
    let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
    a.now = crate::clock::epoch(found.at);
    a.set_desktops(&found);
    press(&mut a, &[KeyCode::Char('2')]);
    for (w, h) in SIZES {
        let s = screen(&a, w, h);
        assert!(s.contains("Desktops — none reporting") && s.contains("! 1 problem"), "{s}");
        assert!(s.contains("│ 1 other had a problem when last seen: render03 "), "{s}");
        // The header's own "checked" is about the hub.
        assert_eq!(s.matches('✓').count(), s.matches("✓ checked").count(), "{s}");
    }
    press(&mut a, &[KeyCode::Tab, KeyCode::Enter]);
    let s = screen(&a, 120, 36);
    assert!(s.contains("Problems when last seen") && s.contains("root disk 95% full"), "{s}");
    assert!(s.contains("Root disk       ✖ 95 %") && !s.contains("no problems"), "{s}");
}

/// The check worked, and says so; only the problem log didn't.
#[test]
fn a_bad_problem_log_is_no_failed_check() {
    let mut a = sample_with_desktops();
    let why = "could not read the problem log: /home/x/.local/state/stix/problems.log is a folder; move it away";
    a.log_error = Some(why.into());
    for page in ['1', '2'] {
        press(&mut a, &[KeyCode::Char(page)]);
        for (w, h) in SIZES {
            let s = screen(&a, w, h);
            assert!(s.contains("! The check is done, but stix could not read the "), "{s}");
            assert!(s.contains("✓ checked ") && s.contains("● hub reachable"), "{s}");
            assert!(!s.contains("check failed") && !s.contains("still shown"), "{s}");
        }
    }
    let found =
        Desktops { log_error: Some(crate::error::Error::new(crate::error::ErrorKind::Io, why)), ..sample_desktops() };
    a.log_error = None;
    a.set_desktops(&found);
    assert!(screen(&a, 120, 36).contains("! The check is done, but stix could not read"));
    a.set_desktops(&sample_desktops());
    assert!(!screen(&a, 120, 36).contains("The check is done"), "it is over");
}

/// Nobody has said that all is well: no tick, and no "nothing needs attention".
#[test]
fn before_any_desktop_has_reported() {
    let mut nobody = only(&sample_desktops(), "nobody");
    for expected in [false, true] {
        if expected {
            nobody.rows = vec![Desktop { name: "cut04".into(), seen: Seen::Never, open: 0, long_ago: false }];
        }
        let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
        a.set_desktops(&nobody);
        press(&mut a, &[KeyCode::Char('2')]);
        let s = screen(&a, 120, 36);
        assert!(s.lines().next().unwrap().contains("Desktops — none yet "), "{s}");
        assert_eq!(style(&a, "— none yet").fg, look::quiet().fg);
        let left: String = s.lines().map(|l| l.chars().take(64).collect::<String>() + "\n").collect();
        assert!(left.contains("│ No desktop has reported yet. "), "{s}");
        for not in ["✓ N", "Resolved", "Only desktops"] {
            assert!(!left.contains(not), "{not}: {s}");
        }
    }
}

fn only(found: &Desktops, name: &str) -> Desktops {
    let mut one = found.clone();
    one.rows.retain(|r| r.name == name);
    one.fetched.servers.retain(|c| c.name == name);
    one.problems.clear();
    one.silent.clear();
    one.since = BTreeMap::new();
    one
}

/// How busy it is and who gets in is its user's own affair: no mark on its page either.
#[test]
fn what_is_no_problem_on_a_desktop_has_no_mark() {
    let mut one = only(&sample_desktops(), "sound01");
    let busy = [("mem_used_pct", "99"), ("history_1_mem_used_pct", "99"), ("history_2_mem_used_pct", "99")];
    let logins = [("failed_logins", "99"), ("fail2ban", "banned 3"), ("root_pct", "95")];
    let v = super::tests::vitals("healthy-resolute.vitals", &[&busy[..], &logins].concat());
    one.fetched.servers[0].vitals = Some(v);
    let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
    a.set_desktops(&one);
    press(&mut a, &[KeyCode::Char('2'), KeyCode::Tab, KeyCode::Enter]);
    let s = screen(&a, 120, 36);
    for want in
        ["Memory used     99 % ", "Failed logins   99 in", "fail2ban        3 addresses", "Root disk       ✖ 95 %"]
    {
        assert!(s.contains(want), "{want}: {s}");
    }
}

/// "Last report" says how old it all is, and nothing in it stands out.
#[test]
fn the_readings_of_a_silent_desktop() {
    let mut a = sample_with_desktops();
    press(&mut a, &[KeyCode::Tab]);
    a.select(3);
    press(&mut a, &[KeyCode::Enter]);
    let s = screen(&a, 120, 36);
    assert!(s.contains("Last report     14 Dec 2026 18:05") && !s.contains("as of its last"), "{s}");
    for reading in ["✖ not healthy", "0d 8h", "26 %"] {
        assert_eq!(style(&a, reading).fg, look::quiet().fg, "{reading}");
    }
}

/// Its new files can't be read, so it is on; what the page has is from before.
#[test]
fn a_desktop_whose_files_cannot_be_read() {
    let mut one = only(&sample_desktops(), "sound01");
    let c = &mut one.fetched.servers[0];
    (c.age, c.broken_ago, c.unreadable) = (Duration::from_secs(3600), Some(120), Some("line 3 has no `=`".into()));
    one.rows[0].seen = Seen::Reporting(crate::clock::epoch(one.at) - 120);
    let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
    a.set_desktops(&one);
    press(&mut a, &[KeyCode::Char('2'), KeyCode::Tab]);
    assert!(line(&a, 120, 36, "sound01").contains("✖ unreadable 17:30   2 min ago"), "{}", screen(&a, 120, 36));
    press(&mut a, &[KeyCode::Enter]);
    let s = screen(&a, 120, 36);
    assert!(
        s.contains("State           ✖ unreadable") && s.contains("as of its last readable report, 17 Dec 2026 16:32"),
        "{s}"
    );
}

/// A folder on the hub in the place of its report: once it counts as silent, only its own page says so.
#[test]
fn a_silent_desktop_whose_name_is_a_folder_on_the_hub() {
    let why = crate::listing::A_FOLDER;
    let mut found = sample_desktops();
    let c = found.fetched.servers.iter_mut().find(|c| c.name == "render03").unwrap();
    c.unreadable = Some(why.into());
    let mut a = App { desktops: Some(DesktopsPage::default()), ..sample_app() };
    a.set_desktops(&found);
    let says = |s: &str| s.contains("on the hub this is a folder");
    press(&mut a, &[KeyCode::Char('2'), KeyCode::Tab]);
    assert!(!says(&screen(&a, 120, 36)), "{}", screen(&a, 120, 36));
    let at = a.desktops.as_ref().unwrap().rows.iter().position(|d| d.report.name == "render03").unwrap();
    a.select(at);
    press(&mut a, &[KeyCode::Enter]);
    assert!(says(&screen(&a, 120, 36)), "{}", screen(&a, 120, 36));
}
