//! The Servers pane of the dashboard: four lines for each server, in columns that line up in
//! every block. Pure, like `view`.

use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::app::{App, Login, Pane, ServerRow};
use super::look;
use super::marks::{self, selected, Mark};
use super::view::{no_answer_yet, plain, quiet};
use super::widgets::{as_many_as_fit, cut, cut_lines, fit, hidden, pane, right, top_for, width};
use super::words;
use crate::clock;
use crate::status::{ProblemKind, State};
use crate::vitals::key;

/// Rows one server takes: four lines, and an empty one between two.
const ROWS: usize = 5;
/// The columns of a block. The names' column has the labels' width unless a name needs more.
const LABEL_W: usize = 13;
const STATE_W: usize = 11;
const TIME_W: usize = 8;
const UNREADABLE_W: usize = 14;
const UP_W: usize = 10;
const DATE_W: usize = 14;
const LOGIN: &str = "Login  ";
/// `17 Dec 09:05`.
const LOGIN_TIME_W: usize = 12;
/// Room for the longest usual age, `59 min ago`.
const AGE_W: usize = 10;

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Pane::Servers;
    let block = pane(&format!("Servers {}", app.servers.len()), focused && !app.window_open(), app.depth);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let (w, h) = (usize::from(inner.width), usize::from(inner.height));
    let mut lines = Vec::new();
    if app.row_count() == 0 {
        // Without the hub's answer nobody knows what is on it.
        let known = app.hub_error.is_none();
        let says = if known { " No server has a file on the hub yet." } else { " No server's report has arrived yet." };
        let empty = || Line::from(quiet(says));
        lines.push(app.waiting().map_or_else(empty, no_answer_yet));
    }
    // The empty line after the last one is where the line about the others stands.
    let fits = h / ROWS;
    let top = top_for(app.srv_sel, fits);
    let name_w = name_column(app, w);
    let user_w = user_column(app, w);
    for i in (top..app.row_count()).take(fits) {
        let on = i == app.srv_sel;
        let name = |name: &str| vec![Span::raw(" "), selected(on), plain(&fit(name, name_w - 1)), Span::raw(" ")];
        let mut block = match app.servers.get(i) {
            Some(s) => server_lines(app, s, name(&s.name), w, user_w),
            None => no_file_lines(name(app.row_name(i).unwrap_or_default())),
        };
        if on && focused {
            block[0] = look::bar(std::mem::take(&mut block[0]), w);
        }
        lines.extend(block);
        lines.push(Line::raw(""));
    }
    if let Some(foot) = hidden(top, app.row_count().saturating_sub(top + fits), "") {
        lines.pop();
        lines.push(Line::from(quiet(&format!(" {}{foot}", " ".repeat(marks::WIDTH)))));
    }
    lines.truncate(h);
    f.render_widget(Paragraph::new(cut_lines(lines, w)), inner);
}

/// As wide as the longest name needs and a space after it, as long as the rest of the line has
/// its room.
fn name_column(app: &App, w: usize) -> usize {
    let longest = (0..app.row_count()).filter_map(|i| app.row_name(i)).map(width).max().unwrap_or(0);
    let middle = if app.servers.iter().any(|s| s.unreadable.is_some()) { UNREADABLE_W } else { TIME_W };
    let most = w.saturating_sub(1 + marks::WIDTH + STATE_W + middle + AGE_W + 1);
    (longest + 1).clamp(LABEL_W, most.max(LABEL_W))
}

/// As wide as the longest user name in the last logins needs, as long as the time after it fits.
fn user_column(app: &App, w: usize) -> usize {
    let user = |s: &ServerRow| match &s.last_login {
        Login::At(user, _) => width(user),
        Login::None | Login::Unknown => 0,
    };
    let longest = app.servers.iter().map(user).max().unwrap_or(0);
    longest.min(w.saturating_sub(1 + marks::WIDTH + LABEL_W + UP_W + LOGIN.len() + 2 + LOGIN_TIME_W + 1))
}

/// The start of a line under the name.
fn label(text: &str) -> Span<'static> {
    quiet(&format!(" {}{}", " ".repeat(marks::WIDTH), fit(text, LABEL_W)))
}

/// `span` with the spaces that fill `w` columns.
fn filled(span: Span<'static>, w: usize) -> [Span<'static>; 2] {
    let pad = " ".repeat(w.saturating_sub(span.width()));
    [span, Span::raw(pad)]
}

fn server_lines(
    app: &App,
    s: &ServerRow,
    mut first: Vec<Span<'static>>,
    w: usize,
    user_w: usize,
) -> Vec<Line<'static>> {
    let state = app.state(s);
    let (mark, word) = words::state(state);
    first.extend(filled(mark.with(word), STATE_W));
    // The mark says more than the clock time, which the age repeats.
    first.extend(match s.unreadable {
        Some(_) => filled(words::kind(ProblemKind::Unreadable).with("unreadable"), UNREADABLE_W),
        None => filled(quiet(&app.local.time(s.seen)), TIME_W),
    });
    first.push(quiet(&clock::ago(app.now - s.seen)));
    if s.no_vitals {
        let indent = Span::raw(" ".repeat(1 + marks::WIDTH));
        let nothing = Line::from(vec![indent, Mark::NotYet.with("no readable file yet")]);
        return vec![Line::from(first), nothing, Line::raw(""), Line::raw("")];
    }
    let room = w.saturating_sub(1 + marks::WIDTH + LABEL_W + 1);
    let address = match s.ips.is_empty() {
        true => Mark::NoValue.with("none reported"),
        false => plain(&as_many_as_fit(&s.ips, "  ", room)),
    };
    // Nobody knows whether a server that is silent is still up.
    let up = match state {
        State::Offline => Mark::NoValue.alone(),
        _ => words::says(key::UPTIME, Some(&s.uptime)),
    };
    let up = Span::styled(cut(&up.content, UP_W - 1), up.style);
    let mut upgraded = vec![label("Upgraded")];
    let date = s.last_upgrade.map_or_else(|| Mark::NoValue.with("unknown"), |t| plain(&app.local.day(t)));
    upgraded.extend(filled(date, DATE_W));
    if s.updates_available {
        upgraded.push(Mark::Look.with(words::UPDATES_WAITING));
    }
    let login = login(app, &s.last_login, user_w);
    vec![Line::from(first), Line::from(vec![label("Address"), address]), up_line(up, login), Line::from(upgraded)]
}

fn up_line(up: Span<'static>, login: Vec<Span<'static>>) -> Line<'static> {
    let mut spans = vec![label("Up")];
    spans.extend(filled(up, UP_W));
    spans.push(quiet(LOGIN));
    spans.extend(login);
    Line::from(spans)
}

/// Who logged in last, in `w` columns, and when.
fn login(app: &App, login: &Login, w: usize) -> Vec<Span<'static>> {
    match login {
        Login::At(user, t) => {
            // At the right, so that the 9th stands under the 17th.
            let when = right(&app.local.day_time_near(*t, app.now), LOGIN_TIME_W);
            vec![plain(&fit(user, w)), quiet(&format!("  {when}"))]
        }
        Login::None => vec![plain("none")],
        Login::Unknown => vec![Mark::NoValue.with("unknown")],
    }
}

/// The block of a name without a file: as high as the others, with a dash for what isn't known.
fn no_file_lines(mut first: Vec<Span<'static>>) -> Vec<Line<'static>> {
    first.push(words::kind(ProblemKind::Missing).with("no file on the hub"));
    let dash = || Mark::NoValue.alone();
    vec![
        Line::from(first),
        Line::from(vec![label("Address"), dash()]),
        up_line(dash(), vec![dash()]),
        Line::from(vec![label("Upgraded"), dash()]),
    ]
}
