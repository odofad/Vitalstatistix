//! The look of every screen in the mockups: only the known colours, marks and words, every box
//! closed, and nothing that only a colour says.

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

/// Walks around the box whose upper left corner is at `x`, `y`.
fn is_closed(buf: &Buffer, x: u16, y: u16, [_, right, low, end, flat, upright]: [&str; 6]) -> bool {
    let at = |x, y| buf.cell((x, y)).map_or("", |c| c.symbol());
    let Some(x2) = (x + 1..buf.area.width).find(|&x| at(x, y) == right) else { return false };
    let Some(y2) = (y + 1..buf.area.height).find(|&y| at(x, y) == low) else { return false };
    at(x2, y2) == end
        && (x + 1..x2).all(|x| at(x, y2) == flat)
        && (y + 1..y2).all(|y| at(x, y) == upright && at(x2, y) == upright)
}

#[test]
fn every_box_is_closed() {
    for (title, depth, buf) in every_drawing() {
        let (mut thin, mut double) = (0, 0);
        for (x, y) in (0..buf.area.height).flat_map(|y| (0..buf.area.width).map(move |x| (x, y))) {
            let symbol = buf[(x, y)].symbol();
            for (sides, n) in [(THIN, &mut thin), (DOUBLE, &mut double)] {
                if symbol == sides[0] {
                    assert!(is_closed(&buf, x, y, sides), "{title}: the box at {x}, {y}");
                    *n += 1;
                }
            }
        }
        assert!(thin + double > 0, "{title}");
        let in_use = !title.starts_with("Server detail");
        assert_eq!(double > 0, in_use && depth == Depth::NoColour, "{title}: double only without colours");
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

/// Colours are in `look`, marks in `marks`: a colour or a mark anywhere else would escape them.
#[test]
fn colours_and_marks_are_written_in_one_place() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tui");
    let mut seen = 0;
    for file in fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()) {
        let name = file.file_name().unwrap().to_str().unwrap().to_string();
        if name.ends_with("tests.rs") || name == "mockups.rs" {
            continue;
        }
        seen += 1;
        let text = fs::read_to_string(&file).unwrap();
        // The tests at the end of a file compare with what they expect to see.
        let code = text.split("#[cfg(test)]").next().unwrap();
        for (n, line) in code.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
            let place = format!("{name}:{}: {line}", n + 1);
            if name != "look.rs" {
                let colour = ["Color", "Style::", "Modifier", "Stylize", ".fg(", ".bg("];
                assert!(colour.iter().all(|c| !line.contains(c)) || name == "marks.rs", "a colour in {place}");
            }
            if name != "marks.rs" {
                let mark = MARKS.iter().any(|m| {
                    let symbol = m.symbol();
                    // "!" is also a word of the language: as a mark it starts a text.
                    if symbol == "!" {
                        line.contains("\"! ") || line.contains(" ! ")
                    } else {
                        line.contains(symbol)
                    }
                });
                assert!(!mark, "a mark in {place}");
            }
        }
    }
    assert!(seen >= 9, "{seen} files in {}", dir.display());
}
