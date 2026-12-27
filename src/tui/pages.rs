//! The full-screen pages (Detail, Log, Help, About) and the overlays (ping, the
//! clear question). Pure: they read the [`App`] only.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use super::app::{App, Screen};
use super::look::{self, Depth};
use super::marks::Mark;
use super::widgets::{centered, cut_line, cut_lines, fit, keys_line, pane, width, Keys};
use super::words;
use crate::about;
use crate::clock;
use crate::problemlog::{Entry, Event};
use crate::status::{Problem, ProblemKind};
use crate::vitals::{key, value, AppHealth, Vitals};

/// How wide the labels on the Detail page are.
const LABEL_W: usize = 15;
/// `27 Dec 2026 17:22`.
const TIME_W: usize = 17;
/// The help text (`share/help.txt`): `## ` starts a heading.
const HELP: &str = include_str!("../../share/help.txt");

/// The lines of the open page in a frame with this much room inside, and the hint under it.
fn page(app: &App, inner: Rect) -> (String, Vec<Line<'static>>, Keys) {
    match app.screen {
        Screen::Detail => {
            let name = app.detail.clone().unwrap_or_default();
            (
                format!("Detail · {name}"),
                detail_lines(app, &name, usize::from(inner.width.saturating_sub(2))),
                &[("Esc", "back"), ("↑↓", "scroll"), ("p", "ping"), ("r", "refresh"), ("F1", "help")],
            )
        }
        Screen::Log => (
            "Log · history".into(),
            log_lines(app),
            &[
                ("↑↓", "scroll"),
                ("PgUp/PgDn", "page"),
                ("c", "clear"),
                ("e", "export"),
                ("Esc", "back"),
                ("F1", "help"),
            ],
        ),
        Screen::Help => {
            ("Help · stix".into(), help_lines(), &[("↑↓ PgUp/PgDn", "scroll"), ("a", "About stix"), ("Esc", "back")])
        }
        Screen::About => ("About stix".into(), about_lines(inner), &[("↑↓", "scroll"), ("Esc", "back to help")]),
        Screen::Dashboard => (String::new(), Vec::new(), &[]),
    }
}

/// How far the open page can scroll in `area` (the run loop keeps `scroll` within it).
pub fn max_scroll(app: &App, area: Rect) -> usize {
    let inner = page_inner(area);
    let (_, lines, _) = page(app, inner);
    lines.len().saturating_sub(usize::from(inner.height))
}

/// Where a page's text goes in `area`: the same rectangle [`draw_page`] uses, so End
/// leaves no dead line (audit A-M13).
fn page_inner(area: Rect) -> Rect {
    let [body, _] = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(area);
    pane("", true, Depth::Exact).inner(body)
}

/// Draws the open page over the whole screen.
pub fn draw_page(f: &mut Frame, app: &App, area: Rect) {
    let [body, hint] = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(area);
    let inner = page_inner(area);
    let (title, lines, keys) = page(app, inner);
    let block = pane(&title, true, app.depth);
    f.render_widget(block, body);
    let rows = usize::from(inner.height);
    let top = app.scroll.min(lines.len().saturating_sub(rows));
    let shown: Vec<Line> = cut_lines(lines.into_iter().skip(top).take(rows), usize::from(inner.width));
    f.render_widget(Paragraph::new(shown), inner);
    let mut line = keys_line(keys);
    if let Some((mark, text)) = &app.message {
        line.spans.push(Span::raw("   "));
        line.spans.push(mark.with(text));
    }
    f.render_widget(Paragraph::new(cut_line(line, usize::from(hint.width))), hint);
}

/// The ping overlay and the clear question, over whatever screen is open.
pub fn draw_overlays(f: &mut Frame, app: &App, area: Rect) {
    if let Some(p) = &app.ping {
        let mut lines: Vec<Line> = vec![Line::raw("")];
        if p.done {
            lines.extend(p.lines.iter().map(|l| Line::raw(format!("  {l}"))));
        } else {
            lines.push(Line::from(vec![Span::raw("  "), Mark::Now.with("pinging (4 packets) …")]));
        }
        lines.push(Line::raw(""));
        lines.push(keys(&[("  any key", " closes")]));
        // On the dashboard it covers the Servers pane exactly, so no cut-off pieces of the
        // pane show beside it (testbed PPA run, 19 Dec 2026); on a page it sits in the middle.
        let r = if app.screen == Screen::Dashboard {
            super::view::servers_area(area)
        } else {
            centered(area, 90, u16::try_from(lines.len() + 2).unwrap_or(u16::MAX))
        };
        f.render_widget(Clear, r);
        f.render_widget(Paragraph::new(lines).block(pane(&format!("Ping · {}", p.target), true, app.depth)), r);
    }
    if app.confirm_clear {
        let lines = vec![
            Line::raw(""),
            Line::raw("  Clear the problem log?"),
            Line::raw("  Lines for problems that are still open are kept, so they are not logged as new."),
            Line::raw(""),
            keys(&[("  y", "  clear"), ("       any other key", "  keep it")]),
        ];
        let r = centered(area, 90, 7);
        f.render_widget(Clear, r);
        f.render_widget(Paragraph::new(lines).block(pane("Clear log", true, app.depth)), r);
    }
}

/// Keys inside a window, with the spaces as given.
fn keys(keys: &[(&'static str, &'static str)]) -> Line<'static> {
    let parts = keys.iter().flat_map(|(k, does)| [Span::styled(*k, look::strong()), quiet(*does)]);
    Line::from(parts.collect::<Vec<_>>())
}

fn quiet(s: impl Into<String>) -> Span<'static> {
    Span::styled(s.into(), look::quiet())
}

fn plain(s: impl Into<String>) -> Span<'static> {
    Span::styled(s.into(), look::text())
}

fn heading(s: &str) -> Line<'static> {
    Line::styled(format!("  {s}"), look::strong())
}

fn row<const N: usize>(label: &str, value: [Span<'static>; N]) -> Line<'static> {
    let mut spans = vec![quiet(format!("  {}", fit(label, LABEL_W)))];
    spans.extend(value);
    Line::from(spans)
}

/// The row of one value of the file.
fn value_row(label: &str, v: &Vitals, key: &str) -> Line<'static> {
    row(label, [words::says(key, v.get(key))])
}

fn cores(v: Option<&str>) -> Span<'static> {
    match v {
        Some("1") => quiet("  (1 core)"),
        other => quiet(format!("  ({} cores)", other.unwrap_or(value::UNKNOWN))),
    }
}

/// A percentage: the figure and its unit.
fn pct(key: &str, v: Option<&str>) -> [Span<'static>; 2] {
    match v {
        Some(x) if x.parse::<f64>().is_ok() => [plain(x), quiet(" %")],
        other => [words::says(key, other), plain("")],
    }
}

/// How full the root disk is and, when it is one of its own, the home disk.
fn disks(v: &Vitals) -> Line<'static> {
    let mut line = row("root disk", pct(key::ROOT_PCT, v.get(key::ROOT_PCT)));
    if let Some(home) = v.get(key::HOME_PCT) {
        line.spans.push(quiet("  ·  home disk "));
        line.spans.extend(pct(key::HOME_PCT, Some(home)));
    }
    line
}

fn detail_lines(app: &App, name: &str, width: usize) -> Vec<Line<'static>> {
    let Some(row_) = app.servers.iter().find(|s| s.name == name) else {
        return vec![Line::raw(""), Line::from(quiet("  The hub has no file for this server."))];
    };
    let (mark, word) = words::state(app.state(row_));
    let mut left = vec![Line::raw(""), heading("State"), row("state", [mark.with(word)])];
    left.push(row(
        "last report",
        [quiet(format!("{} · {} ago", app.local.day_time(row_.seen), clock::ago(app.now - row_.seen)))],
    ));
    if let Some(why) = &row_.unreadable {
        left.push(row("unreadable", [words::kind(ProblemKind::Unreadable).with(why)]));
    }
    let Some(v) = app.vitals.get(name) else {
        left.push(Line::raw(""));
        left.push(Line::from(vec![Span::raw("  "), Mark::NotYet.with("no readable file from this server yet")]));
        return left;
    };
    left.extend(state_rows(v));
    left.extend(resource_rows(v));
    left.extend(health_rows(app, v));
    let right = activity_rows(app, name, v);
    merge(left, right, width)
}

fn state_rows(v: &Vitals) -> Vec<Line<'static>> {
    let ips = match v.get(key::IPS) {
        Some(list) if list != value::UNKNOWN => plain(list.split_whitespace().collect::<Vec<_>>().join("  ")),
        other => words::says(key::IPS, other),
    };
    vec![
        value_row("hostname", v, key::HOSTNAME),
        row("uptime", [quiet("up "), words::says(key::UPTIME, v.get(key::UPTIME))]),
        row("IPs", [ips]),
        Line::raw(""),
    ]
}

fn resource_rows(v: &Vitals) -> Vec<Line<'static>> {
    let share = |label, key| row(label, pct(key, v.get(key)));
    vec![
        heading("Resources"),
        row("load", [words::says(key::LOAD, v.get(key::LOAD)), cores(v.get(key::NPROC))]),
        share("load %", key::LOAD_PCT),
        share("memory used", key::MEM_USED_PCT),
        disks(v),
        share("GPU", key::GPU_UTIL),
        Line::raw(""),
    ]
}

fn health_rows(app: &App, v: &Vitals) -> Vec<Line<'static>> {
    let upgraded = v.get(key::LAST_UPGRADE).and_then(clock::parse_utc_iso).map(|t| app.local.day(t));
    let units = match v.get(key::FAILED_UNITS) {
        Some(value::NONE) => Mark::Good.with("none"),
        Some(list) if list != value::UNKNOWN => words::kind(ProblemKind::Unit).with(list),
        other => words::says(key::FAILED_UNITS, other),
    };
    let mut l = vec![
        heading("Health"),
        value_row("ZFS", v, key::ZFS),
        row("failed units", [units]),
        value_row("SMART (daily)", v, key::SMART),
        row(
            "updates",
            [
                quiet("last "),
                upgraded.map_or_else(|| Mark::NoValue.with("unknown"), plain),
                quiet(" · "),
                words::says(key::UPDATES_AVAILABLE, v.get(key::UPDATES_AVAILABLE)),
            ],
        ),
    ];
    if v.get(key::APPS_DIR) == Some(value::UNSAFE) {
        l.push(value_row("apps", v, key::APPS_DIR));
    }
    let apps: Vec<(String, AppHealth)> = v.apps().into_iter().map(|a| (format!("{} health", a.name), a)).collect();
    // One column for all states, two spaces past the longest name.
    let w = apps.iter().map(|(label, _)| width(label) + 2).max().unwrap_or(0).max(LABEL_W);
    for (label, a) in apps {
        let (mark, word) = words::app(a.state);
        let mut spans = vec![quiet(format!("  {}", fit(&label, w))), mark.with(word)];
        if !a.records.is_empty() {
            spans.push(plain(format!(": {}", a.records.join("; "))));
        }
        l.push(Line::from(spans));
    }
    l
}

fn activity_rows(app: &App, name: &str, v: &Vitals) -> Vec<Line<'static>> {
    let login = match v.get(key::LAST_LOGIN).map(|s| (s, s.split_once(' '))) {
        Some((s, Some((user, t)))) => match clock::parse_utc_iso(t) {
            Some(t) => [plain(user), quiet(format!("  {}", app.local.day_time(t)))],
            None => [plain(s), plain("")],
        },
        other => [words::says(key::LAST_LOGIN, other.map(|(s, _)| s)), plain("")],
    };
    let mut r = vec![Line::raw(""), heading("Logins and activity")];
    r.push(row("last login", login));
    let failed = words::says(key::FAILED_LOGINS, v.get(key::FAILED_LOGINS));
    r.push(row("failed logins", [failed, quiet(" in the last hour")]));
    r.push(value_row("fail2ban", v, key::FAIL2BAN));
    r.push(Line::raw(""));
    r.push(heading("Recent sudo (who and when)"));
    match v.get(key::SUDO_RECENT) {
        Some(value::NONE) | None => r.push(Line::from(quiet("  none"))),
        Some(value::UNKNOWN) => r.push(Line::from(vec![Span::raw("  "), Mark::NoValue.with("unknown")])),
        Some(list) => {
            for rec in list.split('|') {
                let time = rec.split_once(' ').and_then(|(u, t)| Some((u, clock::parse_utc_iso(t)?)));
                r.push(Line::from(match time {
                    Some((u, t)) => vec![quiet(format!("  {}  ", right(&app.local.day_time(t), TIME_W))), plain(u)],
                    None => vec![plain(format!("  {rec}"))],
                }));
            }
        }
    }
    let mine: Vec<&Problem> = app.problems.iter().map(|p| &p.problem).filter(|p| p.server == name).collect();
    r.push(Line::raw(""));
    r.push(heading(&format!("Current problems ({})", mine.len())));
    if mine.is_empty() {
        r.push(Line::from(vec![Span::raw("  "), Mark::Good.with("none")]));
    }
    let w = mine.iter().map(|p| width(&p.label())).max().unwrap_or(0).clamp(8, 12);
    for p in mine {
        r.push(Line::from(vec![
            Span::raw("  "),
            words::kind(p.kind).with(&fit(&p.label(), w)),
            plain(format!("  {}", p.detail)),
        ]));
    }
    r
}

/// Two columns side by side (the right one from the middle), or one under the other
/// when the page is narrow.
fn merge(left: Vec<Line<'static>>, right: Vec<Line<'static>>, width: usize) -> Vec<Line<'static>> {
    let half = width / 2;
    if half < 50 {
        let mut all = left;
        all.extend(right);
        return all;
    }
    let n = left.len().max(right.len());
    (0..n)
        .map(|i| {
            let l = left.get(i).cloned().unwrap_or_default();
            let pad = half.saturating_sub(l.width());
            let mut spans = l.spans;
            spans.push(Span::raw(" ".repeat(pad)));
            if let Some(r) = right.get(i) {
                spans.extend(r.spans.iter().cloned());
            }
            Line::from(spans)
        })
        .collect()
}

/// `s` at the right end of `w` columns: the times in a list stand under each other.
fn right(s: &str, w: usize) -> String {
    format!("{}{s}", " ".repeat(w.saturating_sub(width(s))))
}

/// The log, newest first.
fn log_lines(app: &App) -> Vec<Line<'static>> {
    let when = |e: &Entry| e.at.full(app.local, app.now);
    let w = app.log.iter().map(|e| width(&when(e))).max().unwrap_or(0).max(TIME_W);
    let head = format!("  {}  event       kind       server          detail", fit("date and time", w));
    let mut l = vec![Line::from(quiet(head))];
    if app.log.is_empty() {
        l.push(Line::from(quiet("  The log is empty.")));
    }
    for e in app.log.iter().rev() {
        let mark = match e.event {
            Event::Appeared => words::kind(e.kind),
            Event::Resolved => Mark::Good,
        };
        l.push(Line::from(vec![
            quiet(format!("  {}  ", right(&when(e), w))),
            mark.with(&fit(words::event(e.event), 10)),
            plain(entry_text(e)),
        ]));
    }
    l
}

/// What a log line says after its event.
fn entry_text(e: &Entry) -> String {
    let label = Problem::new(e.kind, &e.server, e.subject.clone(), e.detail.clone()).label();
    format!("{} {} {}", fit(&label, 10), fit(&e.server, 15), e.detail)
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

fn help_lines() -> Vec<Line<'static>> {
    let mut l = vec![Line::raw("")];
    for line in HELP.lines() {
        match line.strip_prefix("## ") {
            Some(h) => {
                l.push(heading(h));
            }
            None => l.push(Line::raw(format!("  {line}"))),
        }
    }
    l
}

fn about_lines(inner: Rect) -> Vec<Line<'static>> {
    let logo = about::LOGO.len();
    let block = about::short().into_iter().enumerate();
    let block = block.map(|(i, s)| if i < logo { Line::styled(s, look::accent()) } else { Line::raw(s) }).collect();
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
