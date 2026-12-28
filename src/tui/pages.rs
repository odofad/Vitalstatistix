//! The full-screen pages (Detail, Log, Help, About) and the overlays (ping, the
//! clear question). Pure: they read the [`App`] only.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use super::app::{state_word, App, Screen};
use super::widgets::{bad, centered, dim, fit, good, pane, warn};
use crate::about;
use crate::clock;
use crate::problemlog::{Entry, Event};
use crate::status::{Problem, State};
use crate::vitals::{key, value, AppHealth, AppState, Vitals};

/// How wide the labels on the Detail page are.
const LABEL_W: usize = 15;
/// The help text (`share/help.txt`): `## ` starts a heading.
const HELP: &str = include_str!("../../share/help.txt");

/// The lines of the open page in a frame with this much room inside, and the hint under it.
fn page(app: &App, inner: Rect) -> (String, Vec<Line<'static>>, &'static str) {
    match app.screen {
        Screen::Detail => {
            let name = app.detail.clone().unwrap_or_default();
            (
                format!("Detail · {name}"),
                detail_lines(app, &name, usize::from(inner.width.saturating_sub(2))),
                " Esc back · ↑↓ scroll · p ping · r refresh · F1 help",
            )
        }
        Screen::Log => (
            "Log · history".into(),
            log_lines(app, Some(app.now)),
            " ↑↓ scroll · PgUp/PgDn page · c clear · e export · Esc back · F1 help",
        ),
        Screen::Help => ("Help · stix".into(), help_lines(), " ↑↓ PgUp/PgDn scroll · a About stix · Esc back"),
        Screen::About => ("About stix".into(), about_lines(inner), " ↑↓ scroll · Esc back to help"),
        Screen::Dashboard => (String::new(), Vec::new(), ""),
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
    pane("", true).inner(body)
}

/// Draws the open page over the whole screen.
pub fn draw_page(f: &mut Frame, app: &App, area: Rect) {
    let [body, hint] = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(area);
    let inner = page_inner(area);
    let (title, lines, keys) = page(app, inner);
    let block = pane(&title, true);
    f.render_widget(block, body);
    let rows = usize::from(inner.height);
    let top = app.scroll.min(lines.len().saturating_sub(rows));
    let shown: Vec<Line> = lines.into_iter().skip(top).take(rows).collect();
    f.render_widget(Paragraph::new(shown), inner);
    let msg = app.message.clone().unwrap_or_default();
    f.render_widget(Paragraph::new(Line::from(vec![Span::raw(keys), Span::styled(format!("   {msg}"), warn())])), hint);
}

/// The ping overlay and the clear question, over whatever screen is open.
pub fn draw_overlays(f: &mut Frame, app: &App, area: Rect) {
    if let Some(p) = &app.ping {
        let mut lines: Vec<Line> = vec![Line::raw("")];
        if p.done {
            lines.extend(p.lines.iter().map(|l| Line::raw(format!("  {l}"))));
        } else {
            lines.push(Line::styled("  pinging (4 packets) …", dim()));
        }
        lines.push(Line::raw(""));
        lines.push(Line::styled("  any key closes", dim()));
        // On the dashboard it covers the Servers pane exactly, so no cut-off pieces of the
        // pane show beside it (testbed PPA run, 19 Dec 2026); on a page it sits in the middle.
        let r = if app.screen == Screen::Dashboard {
            super::view::servers_area(area)
        } else {
            centered(area, 90, u16::try_from(lines.len() + 2).unwrap_or(u16::MAX))
        };
        f.render_widget(Clear, r);
        f.render_widget(Paragraph::new(lines).block(pane(&format!("Ping · {}", p.target), true)), r);
    }
    if app.confirm_clear {
        let lines = vec![
            Line::raw(""),
            Line::raw("  Clear the problem log?"),
            Line::raw("  Lines for problems that are still open are kept, so they are not logged as new."),
            Line::raw(""),
            Line::styled("  y  clear       any other key  keep it", dim()),
        ];
        let r = centered(area, 90, 7);
        f.render_widget(Clear, r);
        f.render_widget(Paragraph::new(lines).block(pane("Clear log", true)), r);
    }
}

fn heading(s: &str) -> Line<'static> {
    Line::styled(format!("  {s}"), Style::default().add_modifier(Modifier::BOLD))
}

fn row(label: &str, value: String) -> Line<'static> {
    Line::raw(format!("  {}{value}", fit(label, LABEL_W)))
}

/// A collector value for people: `not_present` → `not present`.
fn shown(v: Option<&str>) -> String {
    v.unwrap_or(value::UNKNOWN).replace('_', " ")
}

/// SMART's `not_present` in words: unlike a missing GPU, it means nobody watches the drives.
fn smart(v: Option<&str>) -> String {
    match v {
        Some(value::NOT_PRESENT) => "not checked (no smartctl or SMART disk)".into(),
        other => shown(other),
    }
}

fn cores(v: Option<&str>) -> String {
    match v {
        Some("1") => "1 core".into(),
        other => format!("{} cores", shown(other)),
    }
}

fn pct(v: Option<&str>) -> String {
    match v {
        Some(x) if x.parse::<f64>().is_ok() => format!("{x} %"),
        other => shown(other),
    }
}

/// How full the root disk is and, when it is one of its own, the home disk.
fn disks(v: &Vitals) -> String {
    let root = pct(v.get(key::ROOT_PCT));
    v.get(key::HOME_PCT).map_or(root.clone(), |home| format!("{root}  ·  home disk {}", pct(Some(home))))
}

fn detail_lines(app: &App, name: &str, width: usize) -> Vec<Line<'static>> {
    let Some(row_) = app.servers.iter().find(|s| s.name == name) else {
        return vec![Line::raw(""), Line::styled("  The hub has no file for this server.", dim())];
    };
    let st = app.state(row_);
    let st_style = match st {
        State::Fresh => good(),
        State::Stale => warn(),
        State::Offline => bad(),
    };
    let mut left = vec![Line::raw(""), heading("State")];
    left.push(Line::from(vec![
        Span::raw(format!("  {}", fit("state", LABEL_W))),
        Span::styled(state_word(st), st_style),
    ]));
    left.push(row(
        "last report",
        format!("{} · {} ago", app.local.date_time(row_.seen), clock::ago(app.now - row_.seen)),
    ));
    if let Some(why) = &row_.unreadable {
        left.push(Line::styled(format!("  {}{why}", fit("unreadable", LABEL_W)), bad()));
    }
    let Some(v) = app.vitals.get(name) else {
        left.push(Line::raw(""));
        left.push(Line::styled("  No readable file from this server yet.", dim()));
        return left;
    };
    left.extend(state_rows(v));
    left.extend(resource_rows(v));
    left.extend(health_rows(app, v));
    let right = activity_rows(app, name, v);
    merge(left, right, width)
}

fn state_rows(v: &Vitals) -> Vec<Line<'static>> {
    vec![
        row("hostname", shown(v.get(key::HOSTNAME))),
        row("uptime", format!("up {}", shown(v.get(key::UPTIME)))),
        row("IPs", shown(v.get(key::IPS)).split_whitespace().collect::<Vec<_>>().join("  ")),
        Line::raw(""),
    ]
}

fn resource_rows(v: &Vitals) -> Vec<Line<'static>> {
    vec![
        heading("Resources"),
        row("load", format!("{}  ({})", shown(v.get(key::LOAD)), cores(v.get(key::NPROC)))),
        row("load %", pct(v.get(key::LOAD_PCT))),
        row("memory used", pct(v.get(key::MEM_USED_PCT))),
        row("root disk", disks(v)),
        row("GPU", pct(v.get(key::GPU_UTIL))),
        Line::raw(""),
    ]
}

fn health_rows(app: &App, v: &Vitals) -> Vec<Line<'static>> {
    let upgraded = v.get(key::LAST_UPGRADE).and_then(clock::parse_utc_iso).map(|t| app.local.date(t));
    let updates = match v.get(key::UPDATES_AVAILABLE) {
        Some("yes") => "available",
        Some("no") => "none available",
        _ => "unknown",
    };
    let mut l = vec![
        heading("Health"),
        row("ZFS", shown(v.get(key::ZFS))),
        row("failed units", shown(v.get(key::FAILED_UNITS))),
        row("SMART (daily)", smart(v.get(key::SMART))),
        row("updates", format!("last {} · {updates}", upgraded.unwrap_or_else(|| "unknown".into()))),
    ];
    if v.get(key::APPS_DIR) == Some(value::UNSAFE) {
        l.push(Line::styled("  apps           /etc/stix/apps.d is unsafe; no app health read", bad()));
    }
    let apps: Vec<(String, AppHealth)> = v.apps().into_iter().map(|a| (format!("{} health", a.name), a)).collect();
    // One column for all states, two spaces past the longest name.
    let w = apps.iter().map(|(label, _)| label.chars().count() + 2).max().unwrap_or(0).max(LABEL_W);
    for (label, a) in apps {
        let (word, style) = match a.state {
            AppState::Ok => ("ok", good()),
            AppState::Problem => ("problem", bad()),
            AppState::Unknown => ("unknown", warn()),
        };
        let mut spans = vec![Span::raw(format!("  {}", fit(&label, w))), Span::styled(word, style)];
        if !a.records.is_empty() {
            spans.push(Span::raw(format!(" — {}", a.records.join("; "))));
        }
        l.push(Line::from(spans));
    }
    l
}

fn activity_rows(app: &App, name: &str, v: &Vitals) -> Vec<Line<'static>> {
    let login = match v.get(key::LAST_LOGIN) {
        Some(value::NONE) => "none".to_string(),
        Some(s) => match s.split_once(' ') {
            Some((u, t)) => {
                clock::parse_utc_iso(t).map_or_else(|| s.to_string(), |t| format!("{u}  {}", app.local.date_time(t)))
            }
            None => s.to_string(),
        },
        None => "unknown".into(),
    };
    let mut r = vec![Line::raw(""), heading("Logins and activity")];
    r.push(row("last login", login));
    r.push(row("failed logins", format!("{} in the last hour", shown(v.get(key::FAILED_LOGINS)))));
    r.push(row("fail2ban", shown(v.get(key::FAIL2BAN))));
    r.push(Line::raw(""));
    r.push(heading("Recent sudo (who and when)"));
    match v.get(key::SUDO_RECENT) {
        Some(value::NONE) | None => r.push(Line::styled("  none", dim())),
        Some(value::UNKNOWN) => r.push(Line::styled("  unknown", dim())),
        Some(list) => {
            for rec in list.split('|') {
                let text = match rec.split_once(' ') {
                    Some((u, t)) => clock::parse_utc_iso(t)
                        .map_or_else(|| rec.to_string(), |t| format!("{}  {u}", app.local.date_time(t))),
                    None => rec.to_string(),
                };
                r.push(Line::raw(format!("  {text}")));
            }
        }
    }
    let mine: Vec<&Problem> = app.problems.iter().map(|p| &p.problem).filter(|p| p.server == name).collect();
    r.push(Line::raw(""));
    r.push(heading(&format!("Current problems ({})", mine.len())));
    if mine.is_empty() {
        r.push(Line::styled("  none", good()));
    }
    let w = mine.iter().map(|p| p.label().chars().count()).max().unwrap_or(0).clamp(8, 12);
    for p in mine {
        r.push(Line::from(vec![
            Span::styled(format!("  {}  ", fit(&p.label(), w)), warn()),
            Span::raw(p.detail.clone()),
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

/// The log, newest first. `today` is the time to call today; an export is read on other days.
fn log_lines(app: &App, today: Option<i64>) -> Vec<Line<'static>> {
    let when = |e: &Entry| e.at.full(app.local, today);
    let w = app.log.iter().map(|e| when(e).len()).max().unwrap_or(0).max("YYYY-MM-DD HH:MM".len());
    let head = format!("  {}  event     kind       server          detail", fit("date and time", w));
    let mut l = vec![Line::styled(head, dim())];
    if app.log.is_empty() {
        l.push(Line::styled("  The log is empty.", dim()));
    }
    for e in app.log.iter().rev() {
        let p = Problem::new(e.kind, &e.server, e.subject.clone(), e.detail.clone());
        let (ev, style) = match e.event {
            Event::Appeared => ("APPEARED", bad()),
            Event::Resolved => ("RESOLVED", good()),
        };
        l.push(Line::from(vec![
            Span::raw(format!("  {}  ", fit(&when(e), w))),
            Span::styled(fit(ev, 10), style),
            Span::raw(format!("{} {} {}", fit(&p.label(), 10), fit(&e.server, 15), e.detail)),
        ]));
    }
    l
}

/// The log as text for Export: the same lines as the screen, newest first, all with their date.
pub fn log_text(app: &App) -> String {
    let mut out = String::from("stix problem log, exported (local time, newest first)\n\n");
    for line in log_lines(app, None) {
        out.push_str(line.to_string().trim_end());
        out.push('\n');
    }
    out
}

fn help_lines() -> Vec<Line<'static>> {
    let mut l = vec![Line::raw("")];
    for line in HELP.lines() {
        match line.strip_prefix("## ") {
            Some(h) => {
                l.push(Line::styled(
                    format!("  {h}"),
                    Style::default().add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                ));
            }
            None => l.push(Line::raw(format!("  {line}"))),
        }
    }
    l
}

fn about_lines(inner: Rect) -> Vec<Line<'static>> {
    let logo = about::LOGO.len();
    let block = about::short().into_iter().enumerate();
    let block = block.map(|(i, s)| if i < logo { Line::styled(s, dim()) } else { Line::raw(s) }).collect();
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
