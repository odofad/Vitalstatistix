//! The page of one server or desktop: its readings on the left, who was there and its problems on the
//! right, each in a pane of its own. Pure, like `view`.
//!
//! The panes are placed on a sheet as high as they need. What the screen can't hold of it is
//! reached by scrolling, and the last row then counts it. Anything that needs the full width has
//! its place under both columns.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use ratatui::Frame;

use super::app::{App, ProblemRow, ServerRow};
use super::desktops::DesktopRow;
use super::look;
use super::marks::{self, Mark};
use super::view::{plain, quiet};
use super::widgets::{columns, cut, cut_lines, fit, flow, heads, hidden, pane, right, width, wrap, InUse, Part, GAP};
use super::words;
use crate::clock;
use crate::desktops;
use crate::side::Side;
use crate::status::{self, Problem, ProblemKind, State};
use crate::vitals::{key, value, Vitals};
use crate::web::{self, WebPage};

/// How wide the labels are.
const LABEL_W: usize = 16;
/// The widest KIND, as on the dashboard; a longer name goes on in the next line.
const KIND_MAX: usize = 12;
/// As much of a graphics card's name as the collector writes; a report can hold more.
const CARD_MAX: usize = 80;
/// `27 Dec 2026 17:22`.
const TIME_W: usize = 17;

/// A pane on the sheet.
struct Placed {
    at: Rect,
    title: String,
    /// At the right end of the title's line.
    beside: Option<String>,
    lines: Vec<Line<'static>>,
}

/// The rows for the sheet in a body of `rows`: all of them, or one less when the last has to
/// count what isn't shown.
fn window(height: usize, rows: usize) -> usize {
    if height > rows {
        rows.saturating_sub(1)
    } else {
        rows
    }
}

/// How far the page can scroll in `body`.
pub fn max_scroll(app: &App, body: Rect) -> usize {
    let (_, height) = sheet(app, body.width);
    height.saturating_sub(window(height, usize::from(body.height)))
}

pub fn draw(f: &mut Frame, app: &App, body: Rect) {
    let (panes, height) = sheet(app, body.width);
    let rows = window(height, usize::from(body.height));
    let top = app.scroll.min(height.saturating_sub(rows));
    let mut all = Buffer::empty(Rect::new(0, 0, body.width, u16::try_from(height).unwrap_or(u16::MAX)));
    for p in panes {
        let inner = usize::from(p.at.width.saturating_sub(2));
        // Nothing can be selected here, so no pane is the one in use.
        let mut block = pane(&p.title, InUse::No, app.depth);
        if let Some(text) = p.beside {
            let end = Span::styled("─", look::line());
            block = block.title_top(Line::from(vec![quiet(&format!(" {text} ")), end]).right_aligned());
        }
        Paragraph::new(cut_lines(p.lines, inner)).block(block).render(p.at, &mut all);
    }
    let buf = f.buffer_mut();
    for (y, row) in (body.y..).zip(top..height.min(top + rows)) {
        for x in 0..body.width {
            let from = u16::try_from(row).ok().and_then(|row| all.cell((x, row)));
            if let (Some(from), Some(to)) = (from, buf.cell_mut((body.x + x, y))) {
                *to = from.clone();
            }
        }
    }
    if let Some(rest) = hidden(top, height.saturating_sub(top + rows), "lines ") {
        let last = Rect { y: body.bottom().saturating_sub(1), height: 1, ..body };
        f.render_widget(Paragraph::new(Line::from(quiet(&format!(" {rest}")))), last);
    }
}

/// The panes for a page `w` columns wide, and how high they are together.
fn sheet(app: &App, w: u16) -> (Vec<Placed>, usize) {
    let half = w / 2;
    let room = |w: u16| usize::from(w.saturating_sub(2));
    let name = app.detail.as_deref().unwrap_or_default();
    let vitals = app.vitals_of(name);
    let server = app.row(name);
    let desktop = app.desktops_open().and_then(|d| d.row(name));
    let silent = desktop.filter(|d| !d.is_reporting(app.judged_at()));
    let off = app.off_since(name);
    let old = server.and_then(|s| old(app, s, desktop));
    // Old readings are quiet, marks and all, so that none looks as if it were so now.
    let shown = |lines: Vec<Line<'static>>| if old.is_some() { quieted(lines) } else { lines };
    let mut left = vec![("State".to_string(), state(app, server, desktop, room(half)))];
    let mut right = Vec::new();
    if let Some(v) = vitals {
        // For a silent desktop or a paused server the row above it says the same.
        let gone = silent.map(|d| &d.report).or(server.filter(|_| off.is_some()));
        let said = gone.is_some_and(|s| s.unreadable.is_none());
        let as_of = old.as_ref().filter(|_| !said).map(|what| Line::from(quiet(&format!(" {what}"))));
        left[0].1.extend(as_of.into_iter().chain(shown(machine(v, room(half)))));
        // The rule that lists a problem also marks the reading that it is about.
        let mut raised = status::content_problems(name, v);
        raised.retain(|p| desktop.is_none() || desktops::counts(p.kind));
        left.push(("Resources".into(), shown(resources(v, &raised, room(half)))));
        left.push(("Health".into(), shown(health(app, v, &raised, room(half)))));
        let apps = v.apps().len();
        if apps > 0 {
            left.push((format!("Apps {apps}"), shown(apps_lines(v, room(half)))));
        }
        right.push(("Logins".into(), shown(logins(app, v, &raised, desktop.is_some(), room(w - half)))));
        right.push(("Recent sudo".into(), shown(sudo(app, v, room(w - half)))));
    }
    let when_off = off.map(|_| app.problems_when_off(name));
    let listed = match app.desktops_open().filter(|_| silent.is_some()) {
        Some(page) => &page.silent,
        None => when_off.as_deref().unwrap_or(app.listed()),
    };
    let mine: Vec<&ProblemRow> = listed.iter().filter(|p| p.problem.server == name).collect();
    let (title, lines) = (format!("Problems {}", mine.len()), problems(app, &mine, room(w - half)));
    right.push(match silent {
        Some(d) => (format!("Problems when last seen {}", app.local.day_time(d.heard)), quieted(lines)),
        None => match server.filter(|_| off.is_some()) {
            Some(s) => (format!("Problems at its last report {}", app.local.day_time(s.seen)), quieted(lines)),
            None => (title, lines),
        },
    });
    let height = |panes: &[(String, Vec<Line>)]| panes.iter().map(|(_, l)| l.len() + 2).sum::<usize>();
    let all = height(&left).max(height(&right));
    let mut placed = Vec::new();
    for (x, w, panes) in [(0, half, left), (half, w - half, right)] {
        let mut y = 0;
        let last = panes.len() - 1;
        for (i, (title, lines)) in panes.into_iter().enumerate() {
            // Both columns end on the same row.
            let h = if i == last { all - y } else { lines.len() + 2 };
            let at = Rect::new(x, u16::try_from(y).unwrap_or(u16::MAX), w, u16::try_from(h).unwrap_or(u16::MAX));
            placed.push(Placed { at, title, beside: None, lines });
            y += h;
        }
    }
    let pages = vitals.map(web::pages).unwrap_or_default();
    if pages.is_empty() {
        return (placed, all);
    }
    let lines = shown(web_pages(&pages, room(w)));
    let h = lines.len() + 2;
    let at = Rect::new(0, u16::try_from(all).unwrap_or(u16::MAX), w, u16::try_from(h).unwrap_or(u16::MAX));
    let beside = server.map(|s| format!("reported {}", app.local.day_time(s.seen)));
    placed.push(Placed { at, title: "Web pages".into(), beside, lines });
    (placed, all + h)
}

/// A label and its value, in as many lines as it needs.
fn row(label: &str, parts: Vec<Part>, w: usize) -> Vec<Line<'static>> {
    row_after(label, LABEL_W, parts, w)
}

fn row_after(label: &str, label_w: usize, parts: Vec<Part>, w: usize) -> Vec<Line<'static>> {
    let lines = flow(parts, w.saturating_sub(1 + label_w + 1)).into_iter().enumerate();
    lines
        .map(|(i, line)| {
            let label = fit(if i == 0 { label } else { "" }, label_w);
            Line::from([vec![quiet(&format!(" {label}"))], line].concat())
        })
        .collect()
}

/// `text`, with the mark of the problem it is about when that is there.
fn reading(text: &str, unit: &str, kind: ProblemKind, raised: bool) -> Part {
    if raised {
        vec![words::kind(kind).with(&format!("{text}{unit}"))]
    } else {
        vec![plain(text), quiet(unit)]
    }
}

/// Whether the file raises this problem.
fn has(raised: &[Problem], kind: ProblemKind, subject: &str) -> bool {
    raised.iter().any(|p| p.kind == kind && p.subject == subject)
}

/// What to say over the readings of a server when they are from before: it is silent, its newest
/// files can't be read, or the last check left it out.
fn old(app: &App, s: &ServerRow, desktop: Option<&DesktopRow>) -> Option<String> {
    let silent = desktop.map_or_else(
        || app.state(s) == State::Offline || app.off_since(&s.name).is_some(),
        |d| !d.is_reporting(app.judged_at()),
    );
    let last = match &s.unreadable {
        Some(_) => "last readable report",
        None if s.left_out || silent => "last report",
        None => return None,
    };
    Some(format!("as of its {last}, {}", app.local.day_time(s.seen)))
}

/// `lines` with nothing in them that stands out.
fn quieted(mut lines: Vec<Line<'static>>) -> Vec<Line<'static>> {
    lines.iter_mut().flat_map(|l| &mut l.spans).for_each(|s| s.style = look::quiet());
    lines
}

/// The server's state in a word; for one that can't be read, also when its newest file arrived.
fn condition(app: &App, s: &ServerRow) -> Vec<Part> {
    let (mark, word) = app.condition(s);
    let word = vec![mark.with(word)];
    if let Some(since) = app.off_since(&s.name) {
        let days = app.days_paused(since).map(|n| vec![Mark::Look.with(&format!("{n} days"))]);
        let since = vec![mark.with(&format!("paused since {}", app.local.day_time(since)))];
        return [since].into_iter().chain(days).collect();
    }
    if !app.is_unreadable(s) {
        let note = app.pause_set(&s.name).map(|t| vec![quiet(&format!("pause set {}", app.local.time(t)))]);
        return [word].into_iter().chain(note).collect();
    }
    let day = |t| app.local.day(t);
    let arrived = s.broken.map(|t| match day(t) == day(app.now) {
        true => app.local.time(t),
        false => app.local.day_time_near(t, app.now),
    });
    let arrived = arrived.map(|when| vec![quiet(&format!("file arrived {when}"))]);
    [word].into_iter().chain(arrived).collect()
}

/// Whether the desktop reports, or when it was last seen; with a mark when that is long ago.
fn desktop_condition(app: &App, d: &DesktopRow) -> Vec<Part> {
    let (mark, word) = app.desktop_condition(d);
    if d.is_reporting(app.judged_at()) {
        return vec![vec![mark.with(word)]];
    }
    let seen = mark.with(&format!("{word} {}", app.local.day_time_near(d.heard, app.now)));
    let days = d.days_away(app.now).map(|n| vec![Mark::Look.with(&format!("{n} days"))]);
    [vec![seen]].into_iter().chain(days).collect()
}

/// How the machine is, and since when; its readings come after this.
fn state(app: &App, row_of: Option<&ServerRow>, desktop: Option<&DesktopRow>, w: usize) -> Vec<Line<'static>> {
    let Some(s) = row_of else {
        return vec![Line::from(vec![Span::raw(" "), Mark::Look.with("no file on the hub")])];
    };
    let age = clock::ago(app.now - s.seen);
    let condition = desktop.map_or_else(|| condition(app, s), |d| desktop_condition(app, d));
    let mut l = row("State", condition, w);
    l.extend(row("Last report", vec![vec![plain(&app.local.day_time(s.seen))], vec![quiet(&age)]], w));
    if let Some(why) = &s.unreadable {
        l.extend(row("Unreadable", vec![vec![words::kind(ProblemKind::Unreadable).with(why)]], w));
    }
    if s.no_vitals {
        let machine = desktop.map_or(Side::Servers, |_| Side::Desktops).machine();
        let nothing = format!("no readable file from this {machine} yet");
        l.extend(row("Readings", vec![vec![Mark::NotYet.with(&nothing)]], w));
    }
    l
}

/// What the machine says of itself.
fn machine(v: &Vitals, w: usize) -> Vec<Line<'static>> {
    let mut l = row("Hostname", vec![vec![words::says(key::HOSTNAME, v.get(key::HOSTNAME))]], w);
    l.extend(row("Uptime", vec![vec![words::says(key::UPTIME, v.get(key::UPTIME))]], w));
    let addresses = match v.get(key::IPS) {
        Some(list) if list != value::UNKNOWN => list.split_whitespace().map(|ip| vec![plain(ip)]).collect(),
        other => vec![vec![words::says(key::IPS, other)]],
    };
    l.extend(row("Addresses", addresses, w));
    l
}

fn resources(v: &Vitals, raised: &[Problem], w: usize) -> Vec<Line<'static>> {
    let load = match v.get(key::LOAD) {
        Some(x) if x != value::UNKNOWN => reading(x, "", ProblemKind::Cpu, has(raised, ProblemKind::Cpu, "")),
        other => vec![words::says(key::LOAD, other)],
    };
    let cores = match v.get(key::NPROC) {
        Some("1") => "1 core".to_string(),
        other => format!("{} cores", other.unwrap_or(value::UNKNOWN)),
    };
    let pct = |label: &str, key: &str, raises: Option<(ProblemKind, &str)>| {
        let value = match (v.get(key), raises) {
            (Some(x), Some((kind, about))) if x.parse::<f64>().is_ok() => {
                reading(x, " %", kind, has(raised, kind, about))
            }
            (Some(x), None) if x.parse::<f64>().is_ok() => vec![plain(x), quiet(" %")],
            (other, _) => vec![words::says(key, other)],
        };
        row(label, vec![value], w)
    };
    let mut l = row("Load", vec![load, vec![quiet(&cores)]], w);
    l.extend(pct("Load %", key::LOAD_PCT, None));
    l.extend(pct("Memory used", key::MEM_USED_PCT, Some((ProblemKind::Mem, ""))));
    l.extend(pct("Root disk", key::ROOT_PCT, Some((ProblemKind::Disk, ""))));
    if v.get(key::HOME_PCT).is_some() {
        l.extend(pct("Home disk", key::HOME_PCT, Some((ProblemKind::Disk, status::HOME_DISK))));
    }
    match v.get(key::GPU_CARD).filter(|_| v.get(key::GPU_UTIL) == Some(value::NOT_PRESENT)) {
        Some(card) => l.extend(row("GPU", vec![vec![words::unread_gpu()], vec![quiet(&cut(card, CARD_MAX))]], w)),
        None => l.extend(pct("GPU", key::GPU_UTIL, Some((ProblemKind::Gpu, "")))),
    }
    l
}

fn health(app: &App, v: &Vitals, raised: &[Problem], w: usize) -> Vec<Line<'static>> {
    let says = |key: &str| vec![words::says(key, v.get(key))];
    let mut units = match v.get(key::FAILED_UNITS) {
        // Past a limit the units share one problem, so the first of them stands for all.
        Some(list) if raised.iter().any(|p| p.kind == ProblemKind::Unit) => {
            list.split_whitespace().map(|unit| vec![words::kind(ProblemKind::Unit).with(unit)]).collect()
        }
        _ => vec![says(key::FAILED_UNITS)],
    };
    // Only a desktop has such a list; these have failed too, and nobody needs to look.
    let ignored = v.get(key::FAILED_UNITS_IGNORED).unwrap_or_default().split_whitespace();
    units.extend(ignored.map(|unit| vec![plain(unit), quiet(" ignored")]));
    let mut smart = drives(app, v);
    if matches!(v.get(key::SMART), Some(s) if s != value::NOT_PRESENT && s != value::UNKNOWN) {
        smart.push(vec![quiet("checked daily")]);
    }
    let upgraded = v.get(key::LAST_UPGRADE).and_then(clock::parse_utc_iso).map(|t| app.local.day(t));
    let last = vec![quiet("last "), upgraded.map_or_else(|| Mark::NoValue.with("unknown"), |day| plain(&day))];
    let mut l = row("ZFS", vec![says(key::ZFS)], w);
    l.extend(row("Failed units", units, w));
    l.extend(row("SMART", smart, w));
    if v.drive_gone(0).is_some() {
        l.extend(way_out("if the drive was replaced or removed on purpose:", w));
    } else if v.drive_unsure(0).is_some() {
        l.extend(way_out("if no listed drive is failing:", w));
    }
    l.extend(row("Updates", vec![last, says(key::UPDATES_AVAILABLE)], w));
    if v.get(key::APPS_DIR) == Some(value::UNSAFE) {
        l.extend(row("Apps", vec![says(key::APPS_DIR)], w));
    }
    l
}

/// How to end what a drive left behind that somebody took out, and when to. The command stands there whole or not at all.
fn way_out(when: &str, w: usize) -> Vec<Line<'static>> {
    const COMMAND: &str = "sudo /usr/lib/stix/collect_vitals.sh --forget-drives";
    let lines = if width(COMMAND) + 2 <= w { [when, COMMAND] } else { [when, "F1 says under SMART how to end it"] };
    lines.iter().map(|text| Line::from(quiet(&format!(" {text}")))).collect()
}

/// What SMART says. A drive that only warns has its own words, one that is gone the last day it was there.
fn drives(app: &App, v: &Vitals) -> Vec<Part> {
    let (says, more) = match (v.drive_gone(0), v.drive_warning(0)) {
        (Some(day), _) => (status::DRIVE_GONE, day.map(|t| format!("last seen {}", app.local.day(t)))),
        (None, Some(words)) => (status::DRIVE_WARNS, Some(words.to_string()).filter(|w| !w.is_empty())),
        (None, None) if v.drive_unsure(0) == Some(false) => (status::DRIVE_UNSURE, None),
        (None, None) => return vec![vec![words::says(key::SMART, v.get(key::SMART))]],
    };
    [vec![Mark::Look.with(says)]].into_iter().chain(more.map(|m| vec![plain(&m)])).collect()
}

/// Each registered app: its state, and what it says about it.
fn apps_lines(v: &Vitals, w: usize) -> Vec<Line<'static>> {
    let apps = v.apps();
    // One column for all states, apart from the longest name.
    let longest = apps.iter().map(|a| width(&a.name)).max().unwrap_or(0);
    let label_w = (longest + GAP.len()).clamp(LABEL_W, (w * 2 / 3).max(LABEL_W));
    let app = |a: crate::vitals::AppHealth| {
        let (mark, word) = words::app(a.state);
        let says = a.records.iter().map(|r| vec![plain(r)]);
        row_after(&a.name, label_w, [vec![mark.with(word)]].into_iter().chain(says).collect(), w)
    };
    apps.into_iter().flat_map(app).collect()
}

/// `on_desktop`: who gets in there is its user's own affair, so nothing of it has a mark.
fn logins(app: &App, v: &Vitals, raised: &[Problem], on_desktop: bool, w: usize) -> Vec<Line<'static>> {
    let mut last = match v.get(key::LAST_LOGIN).map(|s| (s, s.split_once(' '))) {
        Some((s, Some((user, t)))) => match clock::parse_utc_iso(t) {
            Some(t) => vec![vec![plain(user)], vec![quiet(&app.local.day_time(t))]],
            None => vec![vec![plain(s)]],
        },
        other => vec![vec![words::says(key::LAST_LOGIN, other.map(|(s, _)| s))]],
    };
    if v.get(key::LAST_LOGIN_VIA) == Some("ssh") {
        last.push(vec![quiet("over ssh")]);
    }
    let failed = match v.get(key::FAILED_LOGINS) {
        Some(n) if n != value::UNKNOWN => {
            reading(n, " in the last hour", ProblemKind::Logins, has(raised, ProblemKind::Logins, ""))
        }
        other => vec![words::says(key::FAILED_LOGINS, other)],
    };
    let mut l = row("Last login", last, w);
    l.extend(row("Failed logins", vec![failed], w));
    let banned = words::says(key::FAIL2BAN, v.get(key::FAIL2BAN));
    let banned = match banned.content.strip_prefix(&format!("{} ", Mark::Look.symbol())) {
        Some(text) if on_desktop => plain(text),
        _ => banned,
    };
    l.extend(row("fail2ban", vec![vec![banned]], w));
    l
}

/// Who used sudo and when; never the command, which stix doesn't collect.
fn sudo(app: &App, v: &Vitals, w: usize) -> Vec<Line<'static>> {
    let list = match v.get(key::SUDO_RECENT) {
        Some(value::NONE) | None => return vec![Line::from(plain(" none"))],
        Some(value::UNKNOWN) => return vec![Line::from(vec![Span::raw(" "), Mark::NoValue.with("unknown")])],
        Some(list) => list,
    };
    let who_w = w.saturating_sub(1 + TIME_W + GAP.len() + 1);
    let mut l = vec![heads(&[("WHEN", TIME_W), ("WHO", who_w)])];
    for rec in list.split('|') {
        let time = rec.split_once(' ').and_then(|(who, t)| Some((who, clock::parse_utc_iso(t)?)));
        // A record that can't be read stands there as it is.
        let (when, who) = time.map_or((String::new(), rec), |(who, t)| (app.local.day_time(t), who));
        let who = wrap(who, who_w, usize::MAX).iter().map(|s| plain(s)).collect();
        l.extend(columns(vec![(vec![quiet(&right(&when, TIME_W))], TIME_W), (who, who_w)]));
    }
    l
}

/// In place of an address whose host doesn't fit.
const TOO_LONG: &str = "address too long to show";

/// An address in `w` columns, in one line. Scheme, host and port are there whole, or nothing of it
/// is: a part of a host could be read as another one. A path that is cut ends in `…`.
fn address(a: &str, w: usize) -> Vec<Span<'static>> {
    if width(a) <= w {
        return vec![plain(a)];
    }
    // At least the path's first sign, so that nobody takes the host for the part that is cut.
    if web::path_start(a) + 2 > w {
        return vec![quiet(TOO_LONG)];
    }
    vec![plain(&a[..w - 1]), quiet("…")]
}

/// The programs with a web page, and where: one line for each. Where it is too narrow for all, the
/// note goes first, then the end of the path.
fn web_pages(pages: &[WebPage], w: usize) -> Vec<Line<'static>> {
    let widest = |cell: fn(&WebPage) -> &str| pages.iter().map(|p| width(cell(p))).max().unwrap_or(0);
    let (name_w, note_w) = (widest(|p| &p.name), widest(|p| p.note.unwrap_or_default()));
    let unknown = Mark::NoValue.with(web::NO_ADDRESS);
    let room = w.saturating_sub(1 + name_w + GAP.len() + 1);
    // The notes stand under each other, but for one after an address that is longer than this.
    let address_w = widest(|p| p.address.as_deref().unwrap_or_default()).max(unknown.width());
    let address_w = address_w.min(room.saturating_sub(GAP.len() + note_w));
    let line = |p: &WebPage| {
        let address = p.address.as_ref().map_or_else(|| vec![unknown.clone()], |a| address(a, room));
        let used = p.address.as_ref().map_or(unknown.width(), |a| width(a));
        let mut spans = vec![Span::raw(" "), plain(&fit(&p.name, name_w)), Span::raw(GAP)];
        spans.extend(address);
        let at = used.max(address_w) + GAP.len();
        if let Some(note) = p.note.filter(|note| at + width(note) <= room) {
            spans.extend([Span::raw(" ".repeat(at - used)), quiet(note)]);
        }
        Line::from(spans)
    };
    pages.iter().map(line).collect()
}

/// This machine's problems, each with all of its text.
fn problems(app: &App, mine: &[&ProblemRow], w: usize) -> Vec<Line<'static>> {
    if mine.is_empty() {
        return vec![Line::from(vec![Span::raw(" "), Mark::Good.with("none")])];
    }
    let since = |p: &ProblemRow| p.since.map(|s| s.full(app.local, app.now)).unwrap_or_default();
    let kind_w = mine.iter().map(|p| width(&p.problem.label())).max().unwrap_or(0).clamp("KIND".len(), KIND_MAX);
    let since_w = mine.iter().map(|p| width(&since(p))).max().unwrap_or(0).max("SINCE".len());
    let kind_col = marks::WIDTH + kind_w;
    let text_w = w.saturating_sub(1 + kind_col + since_w + 2 * GAP.len() + 1);
    let since_head = right("SINCE", since_w);
    let mut l = vec![heads(&[("  KIND", kind_col), ("PROBLEM", text_w), (&since_head, since_w)])];
    for p in mine {
        let mark = words::level(p.problem.is_serious());
        let label = wrap(&p.problem.label(), kind_w, usize::MAX).into_iter().enumerate();
        let label = label.map(|(i, s)| if i == 0 { mark.with(&s) } else { mark.goes_on(&s) }).collect();
        let unknown = p.problem.unknown_since(app.local, app.now).unwrap_or_default();
        let unknown = wrap(&unknown, text_w, usize::MAX).into_iter().filter(|s| !s.is_empty());
        let text = wrap(&p.problem.detail, text_w, usize::MAX).iter().map(|s| plain(s)).collect::<Vec<_>>();
        let text = text.into_iter().chain(unknown.map(|s| quiet(&s))).collect();
        let since = Span::styled(right(&since(p), since_w), look::quiet());
        l.extend(columns(vec![(label, kind_col), (text, text_w), (vec![since], since_w)]));
    }
    l
}
