//! Drawing the dashboard (docs/mockups/stix.md). Pure: it reads the [`App`] only.

use std::sync::atomic::Ordering;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use super::app::{state_word, App, Login, Pane, Screen, ServerRow};
use super::pages;
use super::widgets::{bad, cut, dim, fit, good, pane, sel, top_for, warn};
use super::{MIN_H, MIN_W, REFRESH};
use crate::clock;
use crate::fetch::HubError;
use crate::status::{ProblemKind, State};

/// Rows one server takes in the Servers pane: a separator and four lines.
const SERVER_ROWS: usize = 5;
/// The Problems pane shows "since" from this inner width (the 150×42 layout).
const SINCE_FROM: usize = 70;
/// `before 15:46`, or `since 15:46`.
const SINCE_W: usize = 12;
const HINT: &str = " ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · l log · r refresh · F1 help · q quit";

pub fn draw(f: &mut Frame, app: &App) {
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

    let now = app.local.date_time(app.now).replacen(' ', "  ", 1);
    f.render_widget(Paragraph::new(format!(" {now}")).block(pane("Time", false)), time);
    let title = format!("Vitalstatistix  ·  stix {}", env!("CARGO_PKG_VERSION"));
    f.render_widget(Paragraph::new(title).centered().block(pane("Vitalstatistix", false)), name);
    draw_hub(f, app, hub);
    draw_problems(f, app, problems);
    draw_servers(f, app, right);
    draw_hint(f, app, hint);
}

/// A pane's text before the first answer; not "checking" once a check was lost.
fn no_answer_yet(running: bool) -> &'static str {
    if running {
        "  checking …"
    } else {
        "  not checked yet"
    }
}

/// These in one line of `w` characters, and "+2 more" for those that don't fit: nothing goes
/// missing without a sign. The first is always there, cut if it has to be.
fn as_many_as_fit(items: &[String], w: usize) -> String {
    let mut n = items.len();
    loop {
        let more = items.len() - n;
        let tail = if more > 0 { format!(" +{more} more") } else { String::new() };
        let text = items[..n].join("; ");
        if n <= 1 || text.chars().count() + tail.len() <= w {
            return cut(&text, w.saturating_sub(tail.len())) + &tail;
        }
        n -= 1;
    }
}

fn draw_hub(f: &mut Frame, app: &App, area: Rect) {
    let w = usize::from(area.width.saturating_sub(4));
    let mut lines = Vec::new();
    if let Some(running) = app.waiting() {
        let text = if running {
            format!(" ○ checking {} …", app.hub)
        } else {
            format!(" ○ not checked yet   {}", app.hub)
        };
        lines.push(Line::styled(text, dim()));
    } else if let Some(err) = &app.hub_error {
        let head = match err {
            HubError::Unreachable(_) => " ● unreachable",
            HubError::FolderUnreadable(_) => " ● folder can't be read",
        };
        lines.push(Line::from(vec![Span::styled(head, bad()), Span::raw(format!("   {}", app.hub))]));
        lines.push(Line::styled(format!(" {}", cut(err.reason(), w)), bad()));
    } else {
        let own = match app.hub_server() {
            Some(s) => {
                let st = app.state(s);
                format!("{} file: {} {} ago", s.name, state_word(st), clock::ago(app.now - s.seen))
            }
            None => "the hub's own file is not there".to_string(),
        };
        lines.push(Line::from(vec![Span::styled(" ● reachable", good()), Span::raw(format!("   {own}"))]));
    }
    let rows = usize::from(area.height.saturating_sub(2));
    let room = rows.saturating_sub(lines.len() + usize::from(app.error.is_some()));
    let (hub, machine): (Vec<_>, Vec<_>) = app.hub_problems().into_iter().partition(|p| p.kind == ProblemKind::Hub);
    let mut groups = [
        machine.iter().map(|p| format!("{} {}", p.label(), p.detail)).collect(),
        hub.iter().map(|p| p.detail.clone()).collect(),
    ];
    if room < 2 {
        groups = [groups.concat(), Vec::new()];
    }
    let mut unshown = 0;
    let mut title = " Hub problems: ";
    for group in groups.iter().filter(|g| !g.is_empty()) {
        if room == 0 {
            unshown = group.len();
            continue;
        }
        lines.push(Line::styled(
            format!("{title}{}", as_many_as_fit(group, (w + 1).saturating_sub(title.len()))),
            warn(),
        ));
        title = " ";
    }
    if groups.iter().all(Vec::is_empty) && app.hub_error.is_none() {
        lines.push(Line::raw(" Hub problems: none"));
    }
    if let Some(e) = &app.error {
        let tail = if unshown > 0 { format!(" +{unshown} hub problems") } else { String::new() };
        lines.push(Line::styled(format!(" {}{tail}", cut(e, w.saturating_sub(tail.len()))), bad()));
    }
    f.render_widget(Paragraph::new(lines).block(pane("Hub", false)), area);
}

fn kind_style(k: ProblemKind) -> Style {
    match k {
        ProblemKind::Hub
        | ProblemKind::Offline
        | ProblemKind::Unreadable
        | ProblemKind::Duplicate
        | ProblemKind::Zfs
        | ProblemKind::Smart
        | ProblemKind::Disk => bad(),
        _ => warn(),
    }
}

fn draw_problems(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Pane::Problems;
    let block = pane(&format!("Problems ({})", app.problems.len()), focused);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let w = usize::from(inner.width);
    let rows = usize::from(inner.height).saturating_sub(1);
    let mut lines = Vec::new();
    if let Some(running) = app.waiting() {
        lines.push(Line::styled(no_answer_yet(running), dim()));
    } else if app.problems.is_empty() {
        lines.push(Line::styled("  No problems.", good()));
    }
    let lw = app.problems.iter().map(|r| r.problem.label().chars().count()).max().unwrap_or(0).clamp(8, 12);
    let sw = app.problems.iter().map(|r| r.problem.server.chars().count()).max().unwrap_or(0).clamp(6, 14);
    // The narrow layout drops "since" so the detail keeps its room (as in the 120×36 mockup).
    let wide = w >= SINCE_FROM;
    // " ▶ " + label + 2 + server + 2 + detail + (2 + since) + one space before the border.
    let room = w.saturating_sub(3 + lw + 2 + sw + 2 + 1);
    let top = top_for(app.prob_sel, rows);
    for (i, r) in app.problems.iter().enumerate().skip(top).take(rows) {
        let on = i == app.prob_sel;
        let since = r.since.map(|s| s.narrow(app.local, app.now)).unwrap_or_default();
        let dw = room.saturating_sub(if wide { 2 + SINCE_W } else { 0 });
        let mut row_style = Style::default();
        if on && focused {
            row_style = row_style.add_modifier(Modifier::BOLD);
        }
        let mut spans = vec![
            Span::raw(format!(" {}", sel(on && focused))),
            Span::styled(fit(&r.problem.label(), lw), kind_style(r.problem.kind)),
            Span::styled(format!("  {}  {}", fit(&r.problem.server, sw), fit(&r.problem.detail, dw)), row_style),
        ];
        if wide {
            spans.push(Span::styled(format!("  {since:>SINCE_W$}"), dim()));
        }
        lines.push(Line::from(spans));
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
    lines.push(Line::styled(foot, dim()));
    f.render_widget(Paragraph::new(lines), inner);
}

fn state_style(s: State) -> Style {
    match s {
        State::Fresh => good(),
        State::Stale => warn(),
        State::Offline => bad(),
    }
}

fn server_lines(app: &App, s: &ServerRow, on: bool, focused: bool) -> Vec<Line<'static>> {
    let st = app.state(s);
    let name_style = if on && focused { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() };
    let mut first = vec![
        Span::raw(format!(" {}", sel(on))),
        Span::styled(fit(&s.name, 14), name_style),
        Span::styled(fit(state_word(st), 9), state_style(st)),
        Span::raw(format!("{} · {} ago", app.local.time(s.seen), clock::ago(app.now - s.seen))),
    ];
    if s.unreadable.is_some() {
        first.push(Span::styled("  unreadable", bad()));
    }
    let ips = if s.ips.is_empty() { "no IPs reported".to_string() } else { s.ips.join("  ") };
    let login = match &s.last_login {
        Login::At(user, t) => format!("{user}  {}", app.local.date_time(*t)),
        Login::None => "none".to_string(),
        Login::Unknown => "unknown".to_string(),
    };
    let upgraded = s.last_upgrade.map_or_else(|| "unknown".to_string(), |t| app.local.date(t));
    // Two facts, kept apart so an unknown date never reads as "unknown (updates available)".
    let updates = if s.updates_available {
        Line::from(vec![Span::raw(format!("   last upgrade: {upgraded}  ·  ")), Span::styled("updates waiting", bad())])
    } else {
        Line::raw(format!("   last upgrade: {upgraded}"))
    };
    if s.no_vitals {
        return vec![Line::from(first), Line::styled("   no readable file yet", dim()), Line::raw(""), Line::raw("")];
    }
    vec![
        Line::from(first),
        Line::raw(format!("   {ips}")),
        Line::raw(format!("   up {}   last login: {login}", s.uptime)),
        updates,
    ]
}

/// The row of a name without a file: as high as the others, with a dash for what isn't known.
fn no_file_lines(name: &str, on: bool) -> Vec<Line<'static>> {
    vec![
        Line::from(vec![
            Span::raw(format!(" {}", sel(on))),
            Span::styled(fit(name, 14), warn()),
            Span::styled("no file on the hub", warn()),
        ]),
        Line::styled("   –", dim()),
        Line::styled("   up –   last login: –", dim()),
        Line::styled("   last upgrade: –", dim()),
    ]
}

fn draw_servers(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Pane::Servers;
    let block = pane(&format!("Servers ({})", app.servers.len()), focused);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let w = usize::from(inner.width);
    let sep = Line::styled(format!(" {} ", "=".repeat(w.saturating_sub(2))), dim());
    // A separator above each server, one below the last, and the footer line.
    let fits = usize::from(inner.height).saturating_sub(2) / SERVER_ROWS;
    let top = top_for(app.srv_sel, fits);
    let mut lines = Vec::new();
    if app.row_count() == 0 {
        let msg = app.waiting().map_or("  No server files on the hub yet.", no_answer_yet);
        lines.push(Line::styled(msg, dim()));
    }
    for i in (top..app.row_count()).take(fits) {
        lines.push(sep.clone());
        let on = i == app.srv_sel;
        lines.extend(match app.servers.get(i) {
            Some(s) => server_lines(app, s, on, focused),
            None => no_file_lines(app.row_name(i).unwrap_or_default(), on),
        });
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
    lines.push(Line::styled(foot, dim()));
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_hint(f: &mut Frame, app: &App, area: Rect) {
    let status = if let Some(m) = &app.message {
        format!("{m} ")
    } else if app.refreshing {
        let waits = app.waits_for_other.load(Ordering::Relaxed);
        if waits { "waiting for another stix … " } else { "refreshing … " }.to_string()
    } else if let Some(t) = app.checked {
        let next = t + i64::try_from(REFRESH.as_secs()).unwrap_or(600);
        format!("checked {} · next {} ", app.local.time(t), app.local.time(next))
    } else {
        String::new()
    };
    let w = usize::from(area.width);
    let left = cut(HINT, w.saturating_sub(status.chars().count() + 1));
    let pad = w.saturating_sub(left.chars().count() + status.chars().count());
    let line = Line::from(vec![Span::raw(left), Span::raw(" ".repeat(pad)), Span::styled(status, dim())]);
    f.render_widget(Paragraph::new(line).block(Block::default().borders(Borders::NONE)), area);
}
