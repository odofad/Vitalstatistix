//! What stands around every page: the header line, and the foot line with what comes next. Pure:
//! it reads the [`App`] only.

use std::net::IpAddr;
use std::sync::atomic::Ordering;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::app::{App, Pane, Screen};
use super::look;
use super::marks::Mark;
use super::pages;
use super::widgets::{cut, cut_line, width};
use super::words;
use crate::desktops::Quiet;
use crate::fetch::HubError;
use crate::side::Side;

/// Between two parts of the header, and between two keys of the foot.
const GAP: &str = "   ";
/// The computer's name is cut to this before the open page's name is touched.
const SHORTEST_NAME: usize = 4;

/// The header, the page and the foot; an empty line is under the header.
pub fn areas(area: Rect) -> [Rect; 3] {
    let [header, _, page, foot] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(0), Constraint::Length(1)])
            .areas(area);
    [header, page, foot]
}

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let [header, _, foot] = areas(area);
    f.render_widget(Paragraph::new(header_line(app, usize::from(header.width))), header);
    let line = match &app.message {
        Some(m) => Line::from(vec![Span::raw(" "), m.mark.with(&m.text)]),
        None => keys_line(&next(app, area)),
    };
    f.render_widget(Paragraph::new(cut_line(line, usize::from(foot.width))), foot);
}

/// What is open on top of the main page.
pub fn opened(app: &App) -> Option<&str> {
    match app.screen {
        Screen::Dashboard => None,
        Screen::Detail => app.detail.as_deref(),
        Screen::Log => Some("Problem log"),
        Screen::Help => Some("Help"),
        Screen::About => Some("About stix"),
    }
}

/// The pages that everything else is opened from.
fn page_name(side: Side) -> &'static str {
    match side {
        Side::Servers => "Servers",
        Side::Desktops => "Desktops",
    }
}

/// The header in `w` columns. When it gets too long, the computer's name is shortened first, and
/// then the name of what is open.
fn header_line(app: &App, w: usize) -> Line<'static> {
    let mut left = vec![Span::styled(" stix ", look::chip())];
    let open = opened(app);
    if open.is_some() {
        left.push(Span::styled(format!("  {} > ", page_name(app.side)), look::quiet()));
    } else if app.desktops.is_none() {
        left.push(Span::styled(format!("  {}", page_name(Side::Servers)), look::quiet()));
        left.extend(problem_counts(app, Side::Servers));
    } else {
        for (side, before) in [(Side::Servers, "  "), (Side::Desktops, GAP)] {
            let style = if side == app.side { look::strong() } else { look::quiet() };
            left.extend([Span::raw(before), Span::styled(page_name(side), style)]);
            left.extend(problem_counts(app, side));
        }
    }
    let mut right = state_of_checks(app);
    let taken = |spans: &[Span]| spans.iter().map(Span::width).sum::<usize>();
    let room = w.saturating_sub(taken(&left) + taken(&right) + GAP.len() * (right.len() + 1) + 1);
    let wanted = open.map_or(0, width);
    let name = cut(&app.machine, room.saturating_sub(wanted).max(SHORTEST_NAME));
    if let Some(open) = open {
        left.push(Span::styled(cut(open, room.saturating_sub(width(&name))), look::strong()));
    }
    right.insert(0, Span::styled(name, look::quiet()));
    let right: Vec<Span> = right.into_iter().filter(|s| s.width() > 0).flat_map(|s| [Span::raw(GAP), s]).collect();
    let pad = w.saturating_sub(taken(&left) + taken(&right) + 1);
    left.push(Span::raw(" ".repeat(pad)));
    left.extend(right);
    left.push(Span::raw(" "));
    cut_line(Line::from(left), w)
}

/// `✖ 6 ! 8`: how many problems of this side are serious and how many are warnings; nothing before the
/// first answer.
fn problem_counts(app: &App, side: Side) -> Vec<Span<'static>> {
    let (waiting, problems) = match (side, &app.desktops) {
        (Side::Desktops, Some(d)) => (app.waiting_for_desktops(), &d.problems),
        _ => (app.waiting(), &app.problems),
    };
    if waiting.is_some() {
        return Vec::new();
    }
    let kinds = || problems.iter().map(|r| words::level(r.problem.is_serious()));
    let mut counts = Vec::new();
    for mark in [Mark::Stop, Mark::Look] {
        let n = kinds().filter(|m| *m == mark).count();
        if n > 0 {
            counts.push(mark.with(&n.to_string()));
        }
    }
    let page = app.desktops.as_ref().filter(|_| side == Side::Desktops);
    let silent = page.map_or(0, |d| d.silent_with_problems().len());
    let paused = if side == Side::Servers { app.paused_with_problems().len() } else { 0 };
    if counts.is_empty() {
        let all_off = (side == Side::Servers && app.all_are_paused()).then_some(Quiet::NoneNow);
        counts.push(match page.and_then(|d| d.quiet(app.judged_at())).or(all_off) {
            // Nobody knows that their problems are solved.
            None if silent > 0 => Mark::NotYet.with(&format!("{silent} silent with a problem")),
            None if paused > 0 => Mark::NotYet.with(&format!("{paused} paused with a problem")),
            None if app.asleep_since.is_some() => Mark::NotYet.with("had no problems"),
            None => Mark::Good.with("no problems"),
            Some(Quiet::NoneYet) => Mark::NoValue.with("none yet"),
            Some(Quiet::NoneNow) => Mark::NoValue.with("none reporting"),
        });
    }
    counts.into_iter().flat_map(|c| [Span::raw(" "), c]).collect()
}

/// The hub and the checks. A check that failed says nothing about the hub, and the time is always
/// that of the last one that reached it.
fn state_of_checks(app: &App) -> Vec<Span<'static>> {
    let mut parts = Vec::new();
    if app.trying_again {
        let at = app.next_check.filter(|_| !app.refreshing).map(|t| format!(", trying again at {}", app.local.time(t)));
        parts.push(Mark::Look.with(&format!("hub not reached{}", at.unwrap_or_default())));
    } else if app.waiting().is_none() && app.error.is_none() && app.asleep_since.is_none() {
        parts.push(match &app.hub_error {
            None => Mark::Live.with("hub reachable"),
            Some(HubError::Unreachable(_)) => Mark::Stop.with("hub unreachable"),
            Some(HubError::FolderUnreadable(_)) => Mark::Stop.with("hub folder can't be read"),
        });
    }
    if app.refreshing {
        let waits = app.waits_for_other.load(Ordering::Relaxed);
        parts.push(Mark::Now.with(if waits { "waiting for another stix" } else { "checking" }));
        return parts;
    }
    if app.trying_again {
        let last = app.reached.map(|t| Mark::Look.with(&format!("last checked {}", app.local.time(t))));
        return parts.into_iter().chain(last).collect();
    }
    if app.error.is_some() {
        parts.push(Mark::Stop.with("check failed"));
    }
    let failed = app.error.is_some() || app.hub_error.is_some();
    match app.reached.map(|t| app.local.time(t)) {
        Some(time) if failed => parts.push(Mark::Look.with(&format!("last checked {time}"))),
        Some(time) => parts.push(Mark::Good.with(&format!("checked {time}"))),
        // No check has reached the hub, and what the last one met stands before this.
        None if failed => {}
        None => parts.push(Mark::NotYet.with("not checked yet")),
    }
    if let Some(t) = app.next_check {
        parts.push(Span::styled(format!("next {}", app.local.time(t)), look::quiet()));
    }
    parts
}

/// A key and what it does.
type Key = (&'static str, &'static str);

fn keys_line(keys: &[Key]) -> Line<'static> {
    let mut spans = Vec::new();
    for (i, (key, does)) in keys.iter().enumerate() {
        spans.push(Span::raw(if i == 0 { " " } else { GAP }));
        spans.push(Span::styled(*key, look::strong()));
        spans.push(Span::styled(format!(" {does}"), look::quiet()));
    }
    Line::from(spans)
}

/// What comes next: the keys that do something now, the likeliest first. A window takes every
/// key, so it has its own.
pub fn next(app: &App, area: Rect) -> Vec<Key> {
    if app.ping.is_some() {
        return vec![("any key", "closes")];
    }
    if app.confirm_clear {
        return vec![("y", "clear"), ("any other key", "keep it")];
    }
    let scrolls = pages::max_scroll(app, area) > 0;
    match app.screen {
        Screen::Dashboard => those_that_fit(next_on_dashboard(app), usize::from(area.width)),
        Screen::Detail => next_on_detail(app, scrolls),
        Screen::Log => next_on_log(app, scrolls),
        Screen::Help => next_on_help(scrolls),
        Screen::About => next_on_about(app, scrolls),
    }
}

/// The keys of `all` whose condition holds.
fn those_that_work(all: &[(bool, Key)]) -> Vec<Key> {
    all.iter().filter(|(works, _)| *works).map(|(_, key)| *key).collect()
}

/// The dashboard's keys in `w` columns. Ping goes first, then the last ones; checking now and the list of
/// all keys always stay.
fn those_that_fit(mut keys: Vec<Key>, w: usize) -> Vec<Key> {
    while keys_line(&keys).width() > w {
        let ping = keys.iter().position(|k| *k == PING);
        let Some(least) = ping.or_else(|| keys.iter().rposition(|k| ![CHECK_NOW, ALL_KEYS].contains(k))) else { break };
        keys.remove(least);
    }
    keys
}

const CHECK_NOW: Key = ("r", "check now");
const ALL_KEYS: Key = ("F1", "all keys");
const PING: Key = ("p", "ping");
const BACK: Key = ("Esc", "back");
const SCROLL: Key = ("↑↓", "scroll");

/// The key for the page that isn't open, for a client that has both.
fn other_page(app: &App) -> (bool, Key) {
    let key = if app.side == Side::Servers { ("2", "desktops") } else { ("1", "servers") };
    (app.desktops.is_some(), key)
}

fn next_on_dashboard(app: &App) -> Vec<Key> {
    let selected = app.selected();
    let opens = selected.is_some_and(|name| app.has_file(name));
    let address = selected.and_then(|name| app.address(name));
    let other = match (app.pane(), app.side) {
        (Pane::Servers, _) => "problems",
        (Pane::Problems, Side::Servers) => "servers",
        (Pane::Problems, Side::Desktops) => "desktops",
    };
    those_that_work(&[
        (opens, ("Enter", "details")),
        (app.pane() == Pane::Servers && address.is_some(), PING),
        (true, ("Tab", other)),
        other_page(app),
        (true, ("l", "log")),
        (!app.refreshing, CHECK_NOW),
        (true, ALL_KEYS),
        // With a page more, the key that everybody finds stays out.
        (app.desktops.is_none(), ("q", "quit")),
    ])
}

fn next_on_detail(app: &App, scrolls: bool) -> Vec<Key> {
    let address: Option<IpAddr> = app.detail.as_deref().and_then(|name| app.address(name));
    those_that_work(&[
        (true, BACK),
        (scrolls, SCROLL),
        (address.is_some(), PING),
        (!app.refreshing, CHECK_NOW),
        (true, ALL_KEYS),
    ])
}

fn next_on_log(app: &App, scrolls: bool) -> Vec<Key> {
    let any = !app.log.is_empty();
    those_that_work(&[
        (true, BACK),
        (scrolls, SCROLL),
        (any, ("e", "export")),
        (any, ("c", "clear")),
        other_page(app),
        (!app.refreshing, CHECK_NOW),
        (true, ALL_KEYS),
    ])
}

fn next_on_help(scrolls: bool) -> Vec<Key> {
    those_that_work(&[(scrolls, SCROLL), (scrolls, ("PgDn", "next page")), (true, ("a", "about stix")), (true, BACK)])
}

fn next_on_about(app: &App, scrolls: bool) -> Vec<Key> {
    those_that_work(&[(true, BACK), (scrolls, SCROLL), (!app.refreshing, CHECK_NOW), (true, ALL_KEYS)])
}
