//! The look of every screen in the mockups: only the known colours, marks and words, every box
//! closed, and nothing that only a colour says.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Color;

use super::app::{App, Pane};
use super::look::tests::{allowed, DEPTHS};
use super::look::Depth;
use super::marks::tests::ALL as MARKS;
use super::marks::Mark;
use super::mockups::{sample_app, screens};
use super::tests::{cached, drawn, key, screen, vitals};
use super::words;
use crate::check::Check;
use crate::fetch::HubError;

/// Every mockup, in both sizes and in all depths of colour.
fn every_drawing() -> impl Iterator<Item = (String, Depth, Buffer)> {
    screens().into_iter().flat_map(|(title, app, ..)| {
        let sizes = [(120, 36), (150, 42)].into_iter().flat_map(|size| DEPTHS.map(|depth| (size, depth)));
        sizes.map(move |((w, h), depth)| {
            let app = App { depth, ..app.clone() };
            (format!("{title}, drawn in {w}x{h} with {depth:?}"), depth, drawn(&app, w, h))
        })
    })
}

#[test]
fn every_cell_has_a_colour_of_ours() {
    for (title, depth, buf) in every_drawing() {
        let ours = allowed(depth);
        for cell in &buf.content {
            assert!(ours.contains(&cell.fg) && ours.contains(&cell.bg), "{title}: {cell:?}");
        }
        assert_eq!(buf[(0, buf.area.height - 1)].bg, ours[0], "{title}: the ground under it all");
    }
}

/// The four corners of a box and its sides, thin or double.
const THIN: [&str; 6] = ["╭", "╮", "╰", "╯", "─", "│"];
const DOUBLE: [&str; 6] = ["╔", "╗", "╚", "╝", "═", "║"];

/// The names of all panes and windows; a number can follow, and in a ping window the server.
const TITLES: [&str; 16] = [
    "Hub",
    "Problems",
    "Servers",
    "State",
    "Resources",
    "Health",
    "Apps",
    "Logins",
    "Recent sudo",
    "Web pages",
    "Desktops",
    "Problems when last seen 14 Dec 2026 18:05",
    "Problem log",
    "Help",
    "About stix",
    "Clear log",
];

/// Whether the rest of an upper border, from the column after its corner, is one: closed all along,
/// or with a title that we know after its first column, and perhaps when that was reported before
/// its last.
fn is_top(cells: &[&str], flat: &str) -> bool {
    let closed = |cells: &[&str]| cells.iter().all(|c| *c == flat);
    let [first, " ", rest @ ..] = cells else { return closed(cells) };
    let (title, after) = rest.split_at(rest.iter().position(|c| *c == flat).unwrap_or(rest.len()));
    let title = title.concat();
    let number = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
    let known = |title: &str| {
        TITLES.contains(&title) || title.rsplit_once(' ').is_some_and(|(name, n)| TITLES.contains(&name) && number(n))
    };
    let named = |title: &str| title.starts_with("Ping ") || title.starts_with("Problems at its last report ");
    let after = match after.iter().position(|c| *c == " ") {
        Some(at) if after[at..].concat().starts_with(" reported ") => match after[at..].concat().strip_suffix(flat) {
            Some(text) if text.ends_with(' ') && !text.contains(flat) => &after[..at],
            _ => after,
        },
        _ => after,
    };
    *first == flat && closed(after) && title.strip_suffix(' ').is_some_and(|t| known(t) || named(t))
}

/// How many boxes are on the screen, thin and double. Every sign that belongs to the border of a
/// box has to be in a whole one: a corner that is gone leaves the others without their box, and
/// whatever covers a part of an edge leaves the rest of it.
fn boxes(buf: &Buffer) -> Result<[usize; 2], String> {
    let (w, h) = (buf.area.width, buf.area.height);
    let at = |x, y| buf.cell((x, y)).map_or("", |c| c.symbol());
    let mut of_a_box = BTreeSet::new();
    let mut count = [0; 2];
    let all = || (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
    for ([start, right, low, end, flat, upright], n) in [THIN, DOUBLE].into_iter().zip(&mut count) {
        for (x, y) in all().filter(|&(x, y)| at(x, y) == start) {
            let broken = |what: &str| format!("the box at {x}, {y}: {what}");
            let x2 = (x + 1..w).find(|&x| at(x, y) == right).ok_or_else(|| broken("no right corner"))?;
            let y2 = (y + 1..h).find(|&y| at(x, y) != upright).filter(|&y| at(x, y) == low);
            let y2 = y2.ok_or_else(|| broken("its left side"))?;
            if !is_top(&(x + 1..x2).map(|x| at(x, y)).collect::<Vec<_>>(), flat) {
                return Err(broken("its top"));
            }
            if at(x2, y2) != end || (x + 1..x2).any(|x| at(x, y2) != flat) {
                return Err(broken("its bottom"));
            }
            if (y + 1..y2).any(|y| at(x2, y) != upright) {
                return Err(broken("its right side"));
            }
            of_a_box.extend((x..=x2).flat_map(|x| [(x, y), (x, y2)]));
            of_a_box.extend((y..=y2).flat_map(|y| [(x, y), (x2, y)]));
            *n += 1;
        }
    }
    let signs = [THIN, DOUBLE].concat();
    match all().find(|&(x, y)| signs.contains(&at(x, y)) && !of_a_box.contains(&(x, y))) {
        Some((x, y)) => Err(format!("a border without a box at {x}, {y}")),
        None => Ok(count),
    }
}

#[test]
fn every_box_is_closed() {
    for (title, depth, buf) in every_drawing() {
        let [thin, double] = boxes(&buf).unwrap_or_else(|why| panic!("{title}: {why}"));
        assert!(thin + double > 0, "{title}");
        let in_use = !title.starts_with("Server detail") && !title.starts_with("Detail of a desktop");
        assert_eq!(double > 0, in_use && depth == Depth::NoColour, "{title}: double only without colours");
    }
}

/// The test above sees every fault: whatever else stands in any place of any border. In the upper
/// one a title may stand, and there only what is no title is a fault.
#[test]
fn a_fault_in_any_border_is_seen() {
    for depth in [Depth::Exact, Depth::NoColour] {
        let whole = drawn(&App { depth, ..sample_app() }, 120, 36);
        assert_eq!(boxes(&whole).unwrap().iter().sum::<usize>(), 3);
        let signs = [THIN, DOUBLE].concat();
        let places = (0..36).flat_map(|y| (0..120).map(move |x| (x, y)));
        for place in places.filter(|p| signs.contains(&whole[*p].symbol())) {
            for other in [" ", "x", "─", "│", "╭", "╯"].into_iter().filter(|o| *o != whole[place].symbol()) {
                let mut buf = whole.clone();
                buf[place].set_symbol(other);
                assert!(boxes(&buf).is_err(), "{other:?} at {place:?} with {depth:?}");
            }
        }
        // A text over the upper border of the Hub box: in it, after its title, over its corner.
        for (x, text) in [(30, "text"), (30, " text "), (7, "more "), (60, "text over it")] {
            let mut buf = whole.clone();
            buf.set_string(x, 2, text, ratatui::style::Style::new());
            assert!(boxes(&buf).is_err(), "{text:?} at {x}");
        }
    }
}

/// Without colours a screen has the same text, and the pane in use another border.
#[test]
fn colour_never_says_it_alone() {
    let thin = |text: &str| DOUBLE.iter().zip(THIN).fold(text.to_string(), |s, (from, to)| s.replace(from, to));
    for (title, app, ..) in screens() {
        for (w, h) in [(120, 36), (150, 42)] {
            let with = |depth| screen(&App { depth, ..app.clone() }, w, h);
            assert_eq!(thin(&with(Depth::NoColour)), thin(&with(Depth::Exact)), "{title}");
        }
    }
    // A cell in the colour of a state belongs to a text that starts with its mark.
    let marks = |colour: Color| -> Vec<&str> {
        let of_a_state = [Mark::Good, Mark::Look, Mark::Stop].map(|m| m.style().fg.unwrap()).contains(&colour);
        MARKS.iter().filter(|m| of_a_state && m.style().fg == Some(colour)).map(|m| m.symbol()).collect()
    };
    for (title, _, buf) in every_drawing().filter(|d| d.1 == Depth::Exact) {
        for y in 0..buf.area.height {
            let mut before = Color::Reset;
            for x in 0..buf.area.width {
                let cell = &buf[(x, y)];
                let marks = marks(cell.fg);
                if before != cell.fg && !marks.is_empty() {
                    assert!(marks.contains(&cell.symbol()), "{title}: a text at {x}, {y} without its mark");
                }
                before = cell.fg;
            }
        }
    }
}

/// Without colours, and with 16, every state on the dashboard has its mark and its word.
#[test]
fn every_state_reads_with_few_colours_or_none() {
    // Tall enough for every server's row.
    let (w, h) = (150, 70);
    for depth in [Depth::NoColour, Depth::Of16] {
        let mut app = App { depth, ..sample_app() };
        let s = screen(&app, w, h);
        for server in &app.servers {
            let (mark, word) = words::state(app.state(server));
            let row = format!("{:<13}{} {word}", server.name, mark.symbol());
            assert!(s.contains(&row), "{depth:?} lacks {row:?}: {s}");
        }
        for r in &app.problems {
            let row =
                format!("{} {:<8}  {}", words::kind(r.problem.kind).symbol(), r.problem.label(), r.problem.server);
            assert!(s.contains(&row), "{depth:?} lacks {row:?}: {s}");
        }
        let states = [
            "✓ fresh",
            "! stale",
            "✖ offline",
            "! no file on the hub",
            "! updates waiting",
            "hub01 file     ✓ fresh",
            "● hub reachable",
        ];
        assert!(states.iter().all(|t| s.contains(t)), "{depth:?}: {s}");
        app.check_started();
        assert!(screen(&app, w, h).contains("● checking"), "{depth:?}");
        app.hub_error = Some(HubError::Unreachable("No route to host".into()));
        let s = screen(&app, w, h);
        assert!(s.contains("✖ The hub 10.8.0.1 can't be reached.") && s.contains("✖ hub unreachable"), "{depth:?}");
        let mut app = App { depth, ..App::new("10.8.0.1", app.local, app.now) };
        assert!(screen(&app, w, h).contains("● checking"), "{depth:?}");
        app.error = Some("could not check: x".into());
        let s = screen(&app, w, h);
        assert!(s.contains("○ not checked yet") && s.contains("✖ Could not check: x"), "{depth:?}: {s}");
        app.set_check(&Check { problems: Vec::new(), ..super::mockups::sample() });
        assert!(screen(&app, w, h).contains("✓ Nothing needs attention"), "{depth:?}");
    }
}

#[test]
fn the_selected_row_is_a_bar_over_the_whole_pane() {
    let mut app = sample_app();
    for focus in [Pane::Problems, Pane::Servers] {
        app.focus = focus;
        for depth in [Depth::Exact, Depth::Of256] {
            app.depth = depth;
            let buf = drawn(&app, 150, 42);
            let bar = allowed(depth)[8];
            let row: Vec<u16> = (0..150).filter(|&x| (0..42).any(|y| buf[(x, y)].bg == bar)).collect();
            let y = (0..42).find(|&y| buf[(row[0], y)].bg == bar).unwrap();
            assert_eq!(buf[(row[1], y)].symbol(), "▶", "after one space");
            assert_eq!(row.len(), if focus == Pane::Problems { 78 } else { 68 }, "{focus:?}");
            assert!(row.iter().all(|&x| buf[(x, y)].modifier.contains(ratatui::style::Modifier::BOLD)));
        }
    }
}

/// Every stored value of the table on the page of a server that has it: the plain words, and
/// nowhere what is stored.
#[test]
fn no_stored_word_reaches_a_screen() {
    for (k, stored, says) in words::tests::table() {
        let mut check = Check { problems: Vec::new(), ..super::mockups::sample() };
        let app_key = [("app_demo", "ok"), ("app_demo_problems", "none")];
        let edits: Vec<(&str, &str)> = [(k, stored)].into_iter().chain(app_key).collect();
        check.fetched.servers = vec![cached("a", vitals("healthy-resolute.vitals", &edits), 1)];
        let mut app = App { focus: Pane::Servers, ..sample_app() };
        app.set_check(&check);
        app.on_key(key(KeyCode::Enter));
        for (w, h) in [(120, 36), (150, 42)] {
            let s = screen(&app, w, h);
            assert!(s.contains(&says), "{k}={stored} should say {says:?}: {s}");
            // "no" is a word of the plain text too.
            if says.split_once(' ').unwrap().1 != stored && stored != "no" {
                let whole = |l: &str| l.split_whitespace().any(|word| word == stored);
                assert!(!s.contains('_') && !s.lines().any(whole), "{k}={stored}: {s}");
            }
        }
    }
    for (title, _, buf) in every_drawing().filter(|d| !d.0.starts_with("Help")) {
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        for (_, stored, _) in words::tests::table().filter(|(_, stored, _)| stored.contains('_')) {
            assert!(!text.contains(stored), "{title}: {stored}");
        }
    }
}

/// The names that give a text a colour or a look by themselves, each also with `on_` or `not_`.
const SHORTHANDS: [&str; 18] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "gray",
    "white",
    "bold",
    "dim",
    "italic",
    "underlined",
    "slow_blink",
    "rapid_blink",
    "reversed",
    "hidden",
    "crossed_out",
];

/// `code` with the character for each `\u{2713}` in it.
fn unescaped(code: &str) -> String {
    let mut parts = code.split("\\u{");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (number, rest) = part.split_once('}').unwrap_or((part, ""));
        let c = u32::from_str_radix(&number.replace('_', ""), 16).ok().and_then(char::from_u32);
        out.extend(c);
        out += rest;
    }
    out
}

/// The colour that this line of code gives something, past `look`.
fn colour_in(line: &str) -> Option<&str> {
    let word = |c: char| !c.is_alphanumeric() && c != '_';
    // Also what brings them in under a name that doesn't show: `use ratatui::prelude::*`.
    let types = ["Color", "Modifier", "Stylize", "prelude", "palette", "anstyle"];
    if let Some(name) = line.split(word).find(|w| types.contains(w)) {
        return Some(name);
    }
    if let Some(way) =
        ["Style::", "Style { ", "style::*", "crossterm::style", ".fg(", ".bg("].into_iter().find(|w| line.contains(w))
    {
        return Some(way);
    }
    // `.red()`, `.on_light_red()`, `.not_bold()`.
    line.split('.').skip(1).filter_map(|s| Some(s.split_once("()")?.0)).find(|name| {
        let before = ["on_", "not_", "light_", "dark_"];
        let bare = before.iter().fold(*name, |name, before| name.strip_prefix(before).unwrap_or(name));
        SHORTHANDS.contains(&bare)
    })
}

/// The mark that this line of code writes, past `marks`.
fn mark_in(line: &str) -> Option<&'static str> {
    let line = unescaped(line);
    MARKS.iter().map(|m| m.symbol()).find(|&symbol| {
        // "!" is also a word of the language: as a mark it starts a text.
        if symbol == "!" {
            line.contains("\"! ") || line.contains(" ! ") || line.contains("\"!\"") || line.contains("'!'")
        } else {
            line.contains(symbol)
        }
    })
}

/// The program's code in a file: without its tests, which compare with what they expect to see,
/// and without comments.
fn code_of(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let tests = ["\n#[cfg(test)]\nmod tests {", "\n#[cfg(test)]\npub(super) mod tests {"];
    let end = tests.iter().filter_map(|t| text.find(t)).min().unwrap_or(text.len());
    text[..end].lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//"))
}

/// Colours are in `look`, marks in `marks`: a colour or a mark anywhere else would escape them.
#[test]
fn colours_and_marks_are_written_in_one_place() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut folders = vec![src.clone()];
    let mut seen = 0;
    while let Some(folder) = folders.pop() {
        for file in fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path()) {
            if file.is_dir() {
                folders.push(file);
                continue;
            }
            let name = file.strip_prefix(&src).unwrap().to_str().unwrap().to_string();
            if name.ends_with("tests.rs") || name == "tui/mockups.rs" {
                continue;
            }
            seen += 1;
            let text = fs::read_to_string(&file).unwrap();
            for (n, line) in code_of(&text) {
                let place = format!("{name}:{}: {line}", n + 1);
                let (colour, mark) = (colour_in(line), mark_in(line));
                assert!(colour.is_none() || name == "tui/look.rs", "the colour {colour:?} in {place}");
                assert!(mark.is_none() || name == "tui/marks.rs", "the mark {mark:?} in {place}");
            }
        }
    }
    assert!(seen >= 30, "{seen} files in {}", src.display());
}

/// The test above sees every way to write one, and nothing else.
#[test]
fn every_way_to_write_a_colour_or_a_mark_is_seen() {
    for line in [
        "use ratatui::prelude::*;",
        "    Line::from(text).red()",
        "    s.on_light_blue().not_bold();",
        "    look::text().dark_gray()",
        "    Stylize::red(s)",
        "    span.fg(shade)",
        "use ratatui::style::{Color as C, Style};",
        "use ratatui::style::*;",
        "    Style::default()",
        "use ratatui::crossterm::style::SetForegroundColor;",
    ] {
        assert!(colour_in(line).is_some(), "{line}");
    }
    for line in [r#""✓ ok""#, r#""\u{2713} ok""#, r"'\u{27_16}'", r#"format!("! {text}")"#, r#""\u{21} a""#, r"'!'"] {
        assert!(mark_in(line).is_some(), "{line}");
    }
    for line in ["    if !hidden(c) { vitals::hidden(c) }", "use ratatui::style::Style;", r#"println!("a!")"#, "a != b"]
    {
        assert_eq!((colour_in(line), mark_in(line)), (None, None), "{line}");
    }
    let text = "#[cfg(test)]\nmod x;\nlet a = 1;\n// b\n#[cfg(test)]\nmod tests {\nlet c = 1;";
    assert_eq!(code_of(text).map(|(n, _)| n).collect::<Vec<_>>(), [0, 1, 2], "up to its tests");
}
