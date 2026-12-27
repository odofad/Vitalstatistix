//! Drawing the dashboard (docs/mockups/stix.md). Pure: it reads the [`App`] only.

use std::sync::atomic::Ordering;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::app::{App, Login, Pane, Screen, ServerRow};
use super::look;
use super::marks::{self, selected, Mark};
use super::widgets::{cut, cut_line, cut_lines, fit, keys_line, pane, top_for, width, Keys};
use super::{pages, words};
use super::{MIN_H, MIN_W, REFRESH};
use crate::clock;
use crate::fetch::HubError;
use crate::status::ProblemKind;
use crate::vitals::key;

/// Rows one server takes in the Servers pane: a separator and four lines.
const SERVER_ROWS: usize = 5;
/// The Problems pane shows "since" from this inner width (the 150×42 layout).
const SINCE_FROM: usize = 70;
/// `before 15:46`, or `since 15:46`.
const SINCE_W: usize = 12;
/// A name in the Servers pane, and the word for its state.
const NAME_W: usize = 15;
const STATE_W: usize = 8;
const KEYS: Keys = &[
    ("←→ / Tab", "pane"),
    ("↑↓", "move"),
    ("Enter/d", "detail"),
    ("p", "ping"),
    ("l", "log"),
    ("r", "refresh"),
    ("F1", "help"),
    ("q", "quit"),
];

pub fn draw(f: &mut Frame, app: &App) {
    draw_screen(f, app);
    look::suit(f.buffer_mut(), app.depth);
}

fn draw_screen(f: &mut Frame, app: &App) {
    let area = f.area();
    if area.width < MIN_W || area.height < MIN_H {
        let msg = format!(
            "The terminal is {}×{}; stix needs at least {MIN_W}×{MIN_H}. Make the window larger, or press q to quit.",
            area.width, area.height
        );
        f.render_widget(Paragraph::new(msg).wrap(ratatui::widgets::Wrap { trim: true }), area);
        return;
    }
    if app.screen == Screen::Dashboard {
        draw_dashboard(f, app, area);
    } else {
        pages::draw_page(f, app, area);
    }
    pages::draw_overlays(f, app, area);
}

/// The dashboard's two columns (and the hint line under them).
fn columns(area: Rect) -> (Rect, Rect, Rect) {
    let [body, hint] = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(area);
    let [left, right] = Layout::horizontal([Constraint::Ratio(8, 15), Constraint::Ratio(7, 15)]).areas(body);
    (left, right, hint)
}

/// Where the Servers pane is: the ping window covers exactly it.
pub fn servers_area(area: Rect) -> Rect {
    columns(area).1
}

fn draw_dashboard(f: &mut Frame, app: &App, area: Rect) {
    let (left, right, hint) = columns(area);
    let [top, hub, problems] =
        Layout::vertical([Constraint::Length(3), Constraint::Length(5), Constraint::Min(0)]).areas(left);
    let [time, name] = Layout::horizontal([Constraint::Length(24), Constraint::Min(0)]).areas(top);

    let now = format!(" {}  {}", app.local.day(app.now), app.local.time(app.now));
    f.render_widget(Paragraph::new(now).block(pane("Time", false, app.depth)), time);
    let title = Line::from(vec![
        Span::styled("Vitalstatistix", look::accent()),
        Span::styled(format!("  ·  stix {}", env!("CARGO_PKG_VERSION")), look::quiet()),
    ]);
    f.render_widget(Paragraph::new(title).centered().block(pane("Vitalstatistix", false, app.depth)), name);
    draw_hub(f, app, hub);
    draw_problems(f, app, problems);
    draw_servers(f, app, right);
    draw_hint(f, app, hint);
}

/// A pane's text before the first answer; not "checking" once a check was lost.
fn no_answer_yet(running: bool) -> Line<'static> {
    let says = if running { Mark::Now.with("checking …") } else { Mark::NotYet.with("not checked yet") };
    Line::from(vec![Span::raw("  "), says])
}

/// These in one line of `w` characters, and "+2 more" for those that don't fit: nothing goes
/// missing without a sign. The first is always there, cut if it has to be.
fn as_many_as_fit(items: &[String], w: usize) -> String {
    let mut n = items.len();
    loop {
        let more = items.len() - n;
        let tail = if more > 0 { format!(" +{more} more") } else { String::new() };
        let text = items[..n].join("; ");
        if n <= 1 || width(&text) + tail.len() <= w {
            return cut(&text, w.saturating_sub(tail.len())) + &tail;
        }
        n -= 1;
    }
}

/// The worst of these kinds of problem, for a line that names several.
fn worst(kinds: impl IntoIterator<Item = ProblemKind>) -> Mark {
    if kinds.into_iter().any(|k| words::kind(k) == Mark::Stop) {
        Mark::Stop
    } else {
        Mark::Look
    }
}

fn draw_hub(f: &mut Frame, app: &App, area: Rect) {
    let w = usize::from(area.width.saturating_sub(4));
    let mut lines = Vec::new();
    if let Some(running) = app.waiting() {
        lines.push(Line::from(if running {
            vec![Span::raw(" "), Mark::Now.with(&format!("checking {} …", app.hub))]
        } else {
            vec![Span::raw(" "), Mark::NotYet.with("not checked yet"), Span::raw(format!("   {}", app.hub))]
        }));
    } else if let Some(err) = &app.hub_error {
        let what = match err {
            HubError::Unreachable(_) => "unreachable",
            HubError::FolderUnreadable(_) => "folder can't be read",
        };
        lines.push(Line::from(vec![Span::raw(" "), Mark::Stop.with(what), Span::raw(format!("   {}", app.hub))]));
        lines.push(Line::raw(format!(" {}", cut(err.reason(), w))));
    } else {
        let mut line = vec![Span::raw(" "), Mark::Good.with("reachable")];
        match app.hub_server() {
            Some(s) => {
                let (mark, word) = words::state(app.state(s));
                line.push(Span::raw(format!("   {} ", s.name)));
                line.push(Span::styled("file: ", look::quiet()));
                line.push(mark.with(word));
                line.push(Span::styled(format!(" {} ago", clock::ago(app.now - s.seen)), look::quiet()));
            }
            None => {
                line.push(Span::raw("   "));
                line.push(Mark::Look.with("the hub's own file is not there"));
            }
        }
        lines.push(Line::from(line));
    }
    let rows = usize::from(area.height.saturating_sub(2));
    let room = rows.saturating_sub(lines.len() + usize::from(app.error.is_some()));
    let (hub, machine): (Vec<_>, Vec<_>) = app.hub_problems().into_iter().partition(|p| p.kind == ProblemKind::Hub);
    let mut groups: Vec<Vec<_>> = vec![
        machine.iter().map(|p| (p.kind, format!("{} {}", p.label(), p.detail))).collect(),
        hub.iter().map(|p| (p.kind, p.detail.clone())).collect(),
    ];
    if room < 2 {
        groups = vec![groups.concat()];
    }
    let mut unshown = 0;
    let mut title = " Hub problems: ";
    for group in groups.iter().filter(|g| !g.is_empty()) {
        if room == 0 {
            unshown = group.len();
            continue;
        }
        let texts: Vec<String> = group.iter().map(|(_, text)| text.clone()).collect();
        let text = as_many_as_fit(&texts, (w + 1).saturating_sub(title.len() + marks::WIDTH));
        lines.push(Line::from(vec![
            Span::styled(title, look::quiet()),
            worst(group.iter().map(|(kind, _)| *kind)).with(&text),
        ]));
        title = " ";
    }
    if groups.iter().all(Vec::is_empty) && app.hub_error.is_none() && app.waiting().is_none() {
        lines.push(Line::from(vec![Span::styled(title, look::quiet()), Mark::Good.with("none")]));
    }
    if let Some(e) = &app.error {
        let tail = if unshown > 0 { format!(" +{unshown} hub problems") } else { String::new() };
        let text = cut(e, w.saturating_sub(tail.len() + marks::WIDTH));
        lines.push(Line::from(vec![Span::raw(" "), Mark::Stop.with(&format!("{text}{tail}"))]));
    }
    f.render_widget(Paragraph::new(cut_lines(lines, w + 2)).block(pane("Hub", false, app.depth)), area);
}

fn draw_problems(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Pane::Problems;
    let block = pane(&format!("Problems ({})", app.problems.len()), focused, app.depth);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let w = usize::from(inner.width);
    let rows = usize::from(inner.height).saturating_sub(1);
    let mut lines = Vec::new();
    if let Some(running) = app.waiting() {
        lines.push(no_answer_yet(running));
    } else if app.problems.is_empty() {
        lines.push(Line::from(vec![Span::raw("  "), Mark::Good.with("No problems.")]));
    }
    let lw = app.problems.iter().map(|r| width(&r.problem.label())).max().unwrap_or(0).clamp(8, 12);
    let sw = app.problems.iter().map(|r| width(&r.problem.server)).max().unwrap_or(0).clamp(6, 14);
    // The narrow layout drops "since" so the detail keeps its room (as in the 120×36 mockup).
    let wide = w >= SINCE_FROM;
    // The selection, the mark, label + 2 + server + 2 + detail + (2 + since + one space before the
    // border). Without "since" a detail may reach the border.
    let room = w.saturating_sub(2 * marks::WIDTH + lw + 2 + sw + 2 + if wide { 2 + SINCE_W + 1 } else { 0 });
    let top = top_for(app.prob_sel, rows);
    for (i, r) in app.problems.iter().enumerate().skip(top).take(rows) {
        let on = i == app.prob_sel && focused;
        let mut spans = vec![
            selected(on),
            words::kind(r.problem.kind).with(&fit(&r.problem.label(), lw)),
            Span::raw(format!("  {}  {}", fit(&r.problem.server, sw), fit(&r.problem.detail, room))),
        ];
        if wide {
            let since = r.since.map(|s| s.narrow(app.local, app.now)).unwrap_or_default();
            spans.push(Span::styled(format!("  {since:>SINCE_W$}"), look::quiet()));
        }
        let line = Line::from(spans);
        lines.push(if on { look::bar(line, w) } else { line });
    }
    let more = app.problems.len().saturating_sub(top + rows);
    while lines.len() < rows {
        lines.push(Line::raw(""));
    }
    let foot = if more > 0 {
        format!(" ↓ {more} more · current problems only; resolved ones are logged")
    } else {
        " Current problems only. Resolved ones are logged.".to_string()
    };
    lines.push(Line::styled(foot, look::quiet()));
    f.render_widget(Paragraph::new(cut_lines(lines, w)), inner);
}

fn quiet(s: &str) -> Span<'static> {
    Span::styled(s.to_string(), look::quiet())
}

fn server_lines(app: &App, s: &ServerRow, on: bool, w: usize) -> Vec<Line<'static>> {
    let (mark, word) = words::state(app.state(s));
    let mut first = vec![
        selected(on),
        Span::raw(fit(&s.name, NAME_W)),
        mark.with(&fit(word, STATE_W)),
        quiet(&format!("{} · {} ago", app.local.time(s.seen), clock::ago(app.now - s.seen))),
    ];
    if s.unreadable.is_some() {
        first.push(Span::raw("  "));
        first.push(words::kind(ProblemKind::Unreadable).with("unreadable"));
        if first.iter().map(Span::width).sum::<usize>() > w {
            first[3] = quiet(&format!("{} ago", clock::ago(app.now - s.seen)));
        }
    }
    if s.no_vitals {
        let nothing = Line::from(vec![Span::raw("  "), Mark::NotYet.with("no readable file yet")]);
        return vec![Line::from(first), nothing, Line::raw(""), Line::raw("")];
    }
    let ips = if s.ips.is_empty() { Mark::NoValue.with("no IPs reported") } else { Span::raw(s.ips.join("  ")) };
    let login = match &s.last_login {
        Login::At(user, t) => vec![Span::raw(user.clone()), quiet(&format!("  {}", app.local.day_time(*t)))],
        Login::None => vec![Span::raw("none")],
        Login::Unknown => vec![Mark::NoValue.with("unknown")],
    };
    // Two facts, kept apart so an unknown date never reads as "unknown (updates available)".
    let mut upgraded = vec![quiet("  last upgrade: ")];
    upgraded.push(s.last_upgrade.map_or_else(|| Mark::NoValue.with("unknown"), |t| Span::raw(app.local.day(t))));
    if s.updates_available {
        upgraded.push(quiet("  ·  "));
        upgraded.push(Mark::Look.with(words::UPDATES_WAITING));
    }
    let mut up = vec![quiet("  up "), words::says(key::UPTIME, Some(&s.uptime)), quiet("   last login: ")];
    up.extend(login);
    vec![Line::from(first), Line::from(vec![Span::raw("  "), ips]), Line::from(up), Line::from(upgraded)]
}

/// The row of a name without a file: as high as the others, with a dash for what isn't known.
fn no_file_lines(name: &str, on: bool) -> Vec<Line<'static>> {
    let mark = words::kind(ProblemKind::Missing);
    let dash = || Mark::NoValue.alone();
    vec![
        Line::from(vec![selected(on), Span::raw(fit(name, NAME_W)), mark.with("no file on the hub")]),
        Line::from(vec![Span::raw("  "), dash()]),
        Line::from(vec![quiet("  up "), dash(), quiet("   last login: "), dash()]),
        Line::from(vec![quiet("  last upgrade: "), dash()]),
    ]
}

fn draw_servers(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Pane::Servers;
    let block = pane(&format!("Servers ({})", app.servers.len()), focused, app.depth);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let w = usize::from(inner.width);
    let sep = Line::styled(format!(" {} ", "=".repeat(w.saturating_sub(2))), look::line());
    // A separator above each server, one below the last, and the footer line.
    let fits = usize::from(inner.height).saturating_sub(2) / SERVER_ROWS;
    let top = top_for(app.srv_sel, fits);
    let mut lines = Vec::new();
    if app.row_count() == 0 {
        let empty = || Line::styled("  No server files on the hub yet.", look::quiet());
        lines.push(app.waiting().map_or_else(empty, no_answer_yet));
    }
    for i in (top..app.row_count()).take(fits) {
        lines.push(sep.clone());
        let on = i == app.srv_sel;
        let row = match app.servers.get(i) {
            Some(s) => server_lines(app, s, on, w),
            None => no_file_lines(app.row_name(i).unwrap_or_default(), on),
        };
        lines.extend(row.into_iter().map(|l| if on && focused { look::bar(l, w) } else { l }));
    }
    if app.row_count() > 0 {
        lines.push(sep);
    }
    let rows = usize::from(inner.height).saturating_sub(1);
    lines.truncate(rows);
    while lines.len() < rows {
        lines.push(Line::raw(""));
    }
    let more = app.row_count().saturating_sub(top + fits);
    let foot = if more > 0 {
        format!(" ↓ {more} more · fresh → stale → offline")
    } else {
        " fresh → stale → offline".to_string()
    };
    lines.push(Line::styled(foot, look::quiet()));
    f.render_widget(Paragraph::new(cut_lines(lines, w)), inner);
}

fn draw_hint(f: &mut Frame, app: &App, area: Rect) {
    let status = if let Some((mark, m)) = &app.message {
        mark.with(m)
    } else if app.refreshing {
        let waits = app.waits_for_other.load(Ordering::Relaxed);
        Mark::Now.with(if waits { "waiting for another stix …" } else { "refreshing …" })
    } else if let Some(t) = app.checked {
        let next = t + i64::try_from(REFRESH.as_secs()).unwrap_or(600);
        quiet(&format!("checked {} · next {}", app.local.time(t), app.local.time(next)))
    } else {
        Span::raw("")
    };
    let w = usize::from(area.width);
    let mut line = cut_line(keys_line(KEYS), w.saturating_sub(status.width() + 2));
    line.spans.push(Span::raw(" ".repeat(w.saturating_sub(line.width() + status.width() + 1))));
    line.spans.push(status);
    f.render_widget(Paragraph::new(line), area);
}
