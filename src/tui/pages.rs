//! The pages in one pane (Log, Help, About; `server_page` has the other) and the overlays (ping, the
//! clear question). Pure: they read the [`App`] only.

use std::sync::LazyLock;

use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use super::app::{App, Screen};
use super::frame;
use super::look::{self, Depth};
use super::marks::Mark;
use super::server_page;
use super::view::{plain, quiet};
use super::widgets::{centered, columns, cut, cut_lines, fit, heads, pane, right, width, wrap, InUse, GAP};
use super::words;
use crate::about;
use crate::problemlog::{Entry, Event};
use crate::status::Problem;

/// The widest KIND in the log, and the column of a line's event: `✖ APPEARED`.
const KIND_MAX: usize = 12;
const EVENT_W: usize = 10;
/// How wide the ping window is over a page.
const PING_W: u16 = 90;
/// `27 Dec 2026 17:22`.
const TIME_W: usize = 17;
/// The help text (`share/help.txt`): `## ` starts a heading.
const HELP: &str = include_str!("../../share/help.txt");

/// A page in one pane, as it shows now: its title, the heads that stay when it scrolls, the lines
/// that show, and how far it can scroll.
struct Page {
    title: &'static str,
    heads: Vec<Line<'static>>,
    shown: Vec<Line<'static>>,
    last: usize,
}

fn page(app: &App, inner: Rect) -> Page {
    let rows = usize::from(inner.height);
    let of = |title, lines: &[Line<'static>]| {
        let last = lines.len().saturating_sub(rows);
        let shown = lines.iter().skip(app.scroll.min(last)).take(rows).cloned().collect();
        Page { title, heads: Vec::new(), shown, last }
    };
    match app.screen {
        Screen::Log => log_page(app, usize::from(inner.width), rows),
        Screen::Help => of("Help", &HELP_LINES),
        Screen::About => of("About stix", &about_lines(inner)),
        Screen::Detail | Screen::Dashboard => of("", &[]),
    }
}

/// How far the open page can scroll in `area` (the run loop keeps `scroll` within it).
pub fn max_scroll(app: &App, area: Rect) -> usize {
    let [_, body, _] = frame::areas(area);
    if app.screen == Screen::Detail {
        return server_page::max_scroll(app, body);
    }
    page(app, page_inner(body)).last
}

/// Where a page's text goes in `body`: the same rectangle [`draw_page`] uses, so End
/// leaves no dead line.
fn page_inner(body: Rect) -> Rect {
    pane("", InUse::Yes, Depth::Exact).inner(body)
}

/// Draws the open page between the header and the foot line.
pub fn draw_page(f: &mut Frame, app: &App, area: Rect) {
    let [_, body, _] = frame::areas(area);
    if app.screen == Screen::Detail {
        return server_page::draw(f, app, body);
    }
    let inner = page_inner(body);
    let page = page(app, inner);
    f.render_widget(pane(page.title, InUse::when(!app.window_open()), app.depth), body);
    let shown = page.heads.into_iter().chain(page.shown);
    f.render_widget(Paragraph::new(cut_lines(shown, usize::from(inner.width))), inner);
}

/// The ping overlay and the clear question, over whatever screen is open.
pub fn draw_overlays(f: &mut Frame, app: &App, area: Rect) {
    if let Some(p) = &app.ping {
        let over = (app.screen == Screen::Dashboard).then(|| super::view::servers_area(area));
        let w = usize::from(over.map_or(PING_W, |r| r.width)).saturating_sub(4);
        let mut lines: Vec<Line> = vec![Line::raw("")];
        if p.done {
            lines.extend(
                p.lines.iter().flat_map(|l| wrap(l, w, usize::MAX)).map(|l| Line::from(plain(&format!("  {l}")))),
            );
        } else {
            lines.push(Line::from(vec![Span::raw("  "), Mark::Now.with("pinging (4 packets) …")]));
        }
        lines.push(Line::raw(""));
        lines.push(keys(&[("any key", "closes")]));
        // On the dashboard it covers the Servers pane exactly, so no cut-off pieces of the
        // pane show beside it; on a page it sits in the middle.
        let r = over.unwrap_or_else(|| centered(area, PING_W, u16::try_from(lines.len() + 2).unwrap_or(u16::MAX)));
        make_room(f, r);
        f.render_widget(
            Paragraph::new(lines).block(pane(
                &cut(&format!("Ping {}", p.target), w.saturating_sub(2)),
                InUse::Yes,
                app.depth,
            )),
            r,
        );
    }
    if app.confirm_clear {
        let lines = vec![
            Line::raw(""),
            Line::styled("  Clear the problem log?", look::strong()),
            Line::raw("  Lines for problems that are still open are kept, so they are not logged as new."),
            Line::raw(""),
            keys(&[("y", "clear"), ("any other key", "keep it")]),
        ];
        let r = centered(area, 90, 7);
        make_room(f, r);
        f.render_widget(Paragraph::new(lines).block(pane("Clear log", InUse::Yes, app.depth)), r);
    }
}

/// Empties `r` for a window. A character of several columns that `r` starts in the middle of goes
/// too: the terminal would draw it over the window's border. Most take two, but letters that are
/// written as one, as in Hindi, take any number.
fn make_room(f: &mut Frame, r: Rect) {
    f.render_widget(Clear, r);
    for x in 0..r.x {
        let reaches = usize::from(r.x - x);
        for y in r.top()..r.bottom() {
            if let Some(cell) = f.buffer_mut().cell_mut((x, y)).filter(|c| width(c.symbol()) > reaches) {
                cell.set_symbol(" ");
            }
        }
    }
}

/// Keys inside a window, as in the foot line.
fn keys(keys: &[(&'static str, &'static str)]) -> Line<'static> {
    let one = |(k, does): &(&'static str, &str)| {
        [Span::raw("  "), Span::styled(*k, look::strong()), quiet(&format!(" {does} "))]
    };
    Line::from(keys.iter().flat_map(one).collect::<Vec<_>>())
}

fn heading(s: &str) -> Line<'static> {
    Line::styled(format!("  {s}"), look::strong())
}

/// The log, newest first, in `rows` rows with the heads. A long text goes on in the next line, so
/// all of it is there. The log can have many thousands of entries: all are measured for every
/// frame, and only those that show are written.
fn log_page(app: &App, w: usize, rows: usize) -> Page {
    let when = |e: &Entry| e.at.full(app.local, app.now);
    let label = |e: &Entry| Problem::new(e.kind, &e.server, e.subject.clone(), "").label();
    // Only a "before" makes a time longer than usual.
    let when_w = app.log.iter().filter(|e| e.at.or_earlier).map(|e| width(&when(e))).max().unwrap_or(0).max(TIME_W);
    let kind_w = app.log.iter().map(|e| width(&label(e))).max().unwrap_or(0).clamp("KIND".len(), KIND_MAX);
    // A page is measured before anything looks at the size of the window, which can be of any size.
    let server_max = (w / 4).max("SERVER".len());
    let server_w = app.log.iter().map(|e| width(&e.machine())).max().unwrap_or(0).clamp("SERVER".len(), server_max);
    let what_w = w.saturating_sub(1 + when_w + kind_w + server_w + EVENT_W + 4 * GAP.len() + 1);
    let what = heads(&[("WHEN", when_w), ("KIND", kind_w), ("SERVER", server_w), ("WHAT", EVENT_W + what_w)]);
    let cell = |s: &str, w: usize| wrap(s, w, usize::MAX).iter().map(|s| plain(s)).collect::<Vec<_>>();
    let lines_of = |e: &Entry| {
        let mark = match e.event {
            Event::Appeared if e.kind.is_note() => Mark::NotYet,
            Event::Appeared => words::level(e.is_serious()),
            Event::Resolved => Mark::Good,
        };
        columns(vec![
            (vec![quiet(&right(&when(e), when_w))], when_w),
            (cell(&label(e), kind_w), kind_w),
            (cell(&e.machine(), server_w), server_w),
            (vec![mark.with(words::event(e.event))], EVENT_W),
            (cell(&e.detail, what_w), what_w),
        ])
    };
    let high = |s: &str, w: usize| if width(s) <= w { 1 } else { wrap(s, w, usize::MAX).len() };
    let height = |e: &Entry| high(&label(e), kind_w).max(high(&e.machine(), server_w)).max(high(&e.detail, what_w));
    let heights: Vec<usize> = app.log.iter().rev().map(height).collect();
    let rows = rows.saturating_sub(1);
    let last = heights.iter().sum::<usize>().saturating_sub(rows);
    // The first entry that shows, and how many of its lines are above the page.
    let (mut first, mut above) = (0, app.scroll.min(last));
    while heights.get(first).is_some_and(|&h| h <= above) {
        above -= heights[first];
        first += 1;
    }
    let shown = match app.log.is_empty() {
        true => vec![Line::from(quiet(" The log is empty."))],
        false => app.log.iter().rev().skip(first).flat_map(lines_of).skip(above).take(rows).collect(),
    };
    Page { title: "Problem log", heads: vec![what], shown, last }
}

/// What a log line says after its event.
fn entry_text(e: &Entry) -> String {
    let label = Problem::new(e.kind, &e.server, e.subject.clone(), e.detail.clone()).label();
    format!("{} {} {}", fit(&label, 10), fit(&e.machine(), 15), e.detail)
}

/// The log as text for Export, newest first: without marks, and all with their date, as in the
/// log file. An export is read on other days, and by other programs.
pub fn log_text(app: &App) -> String {
    let when = |e: &Entry| e.at.in_file(app.local);
    let w = app.log.iter().map(|e| when(e).len()).max().unwrap_or(0).max("YYYY-MM-DD HH:MM".len());
    let head = format!("  {}  event     kind       server          detail", fit("date and time", w));
    let mut lines = vec!["stix problem log, exported (local time, newest first)".to_string(), String::new(), head];
    if app.log.is_empty() {
        lines.push("  The log is empty.".into());
    }
    lines.extend(app.log.iter().rev().map(|e| {
        let line = format!("  {}  {}{}", fit(&when(e), w), fit(words::event(e.event), 10), entry_text(e));
        line.trim_end().to_string()
    }));
    lines.join("\n") + "\n"
}

/// The keys that the help's text names. A letter of these never stands there alone as a word.
const KEYS: [&str; 13] = ["F1", "Esc", "Enter", "PgUp", "PgDn", "r", "l", "p", "e", "c", "d", "q", "L"];
/// The section of the help that is a table of keys, and how far in its rows start.
const KEYS_SECTION: &str = "Keys";
const KEYS_INDENT: &str = "    ";

/// The help never changes, and it is long: its keys are looked for once, not for every frame.
static HELP_LINES: LazyLock<Vec<Line<'static>>> = LazyLock::new(help_lines);

fn help_lines() -> Vec<Line<'static>> {
    let mut l = vec![Line::raw("")];
    let mut section = "";
    for line in HELP.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            section = h;
            l.push(heading(h));
        } else if section == KEYS_SECTION && line.starts_with(KEYS_INDENT) {
            // The key, or several, up to the first wide gap.
            let end = line.trim_start().find("  ").map_or(line.len(), |at| at + KEYS_INDENT.len());
            l.push(Line::from(vec![Span::styled(format!("  {}", &line[..end]), look::strong()), plain(&line[end..])]));
        } else {
            l.push(with_keys(line));
        }
    }
    l
}

/// A line of the help in which every key looks like one.
fn with_keys(line: &str) -> Line<'static> {
    let mut spans = vec![Span::raw("  ")];
    for word in line.split_inclusive(' ') {
        let name = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        // `-h` or `/r` is part of a command.
        let (before, after) = word.split_once(name).unwrap_or(("", word));
        if KEYS.contains(&name) && matches!(before, "" | "(") {
            spans.extend([plain(before), Span::styled(name.to_string(), look::strong()), plain(after)]);
        } else {
            spans.push(plain(word));
        }
    }
    Line::from(spans)
}

fn about_lines(inner: Rect) -> Vec<Line<'static>> {
    let line = |s: String| match s.split_once("  ") {
        // The program's name, and what stands over a list.
        _ if s.starts_with(about::NAME) || s.ends_with(':') => Line::styled(s, look::strong()),
        Some((label, _)) if !label.is_empty() => {
            let (label, rest) = s.split_at(s.len() - s[label.len()..].trim_start().len());
            Line::from(vec![quiet(label), plain(rest)])
        }
        _ => Line::from(plain(&s)),
    };
    let logo = about::LOGO.map(|drawn| Line::styled(drawn, look::accent()));
    let block = logo.into_iter().chain([Line::raw("")]).chain(about::short().into_iter().map(line)).collect();
    centred_block(block, usize::from(inner.width), usize::from(inner.height))
}

/// `block` in the middle of `width` columns and `rows` rows, moved as one: its lines stay
/// aligned with each other, so a drawing keeps its shape. Too wide or too tall, it starts at
/// the edge.
pub fn centred_block(block: Vec<Line<'static>>, width: usize, rows: usize) -> Vec<Line<'static>> {
    let widest = block.iter().map(Line::width).max().unwrap_or(0);
    let left = " ".repeat(width.saturating_sub(widest) / 2);
    let top = rows.saturating_sub(block.len()) / 2;
    let mut l = vec![Line::raw(""); top];
    l.extend(block.into_iter().map(|mut line| {
        line.spans.insert(0, Span::raw(left.clone()));
        line
    }));
    l
}
