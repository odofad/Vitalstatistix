//! The Servers pane of the dashboard, and the Desktops pane of the desktops' page: four lines for each
//! machine, in columns that line up in every block. Pure, like `view`.

use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::app::{App, Login, Pane, ServerRow};
use super::desktops::{DesktopRow, DesktopsPage};
use super::look;
use super::marks::{self, selected, Mark};
use super::view::{bad_log, failure, no_answer_yet, plain, quiet};
use super::widgets::{as_many_as_fit, capital, cut, cut_lines, fit, hidden, pane, right, top_for, width, InUse};
use super::words;
use crate::clock;
use crate::desktops::Quiet;
use crate::fetch::HubError;
use crate::status::{self, ProblemKind, State};
use crate::vitals::key;

/// Rows one machine takes: four lines, and an empty one between two.
const ROWS: usize = 5;
/// The columns of a block. The names' column has the labels' width unless a name needs more.
const LABEL_W: usize = 13;
const STATE_W: usize = 11;
const DESKTOP_STATE_W: usize = 13;
const TIME_W: usize = 8;
const UP_W: usize = 10;
const DATE_W: usize = 14;
const LOGIN: &str = "Login  ";
/// `17 Dec 09:05`.
const LOGIN_TIME_W: usize = 12;
/// Room for the longest usual age, `59 min ago`.
const AGE_W: usize = 10;

/// How wide the columns are that depend on what is in the list, and the pane.
struct Widths {
    pane: usize,
    name: usize,
    user: usize,
}

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    match app.desktops_open() {
        Some(d) => draw_desktops(f, app, d, area),
        None => draw_servers(f, app, area),
    }
}

fn draw_servers(f: &mut Frame, app: &App, area: Rect) {
    let mut above = Vec::new();
    if app.row_count() == 0 {
        // Without the hub's answer nobody knows what is on it.
        let known = app.hub_error.is_none();
        let says = if known { " No server has a file on the hub yet." } else { " No server's report has arrived yet." };
        let empty = || Line::from(quiet(says));
        above.push(app.waiting().map_or_else(empty, no_answer_yet));
    }
    let inner = inner(app, area);
    let widths = widths(app, app.servers.iter(), STATE_W, inner);
    let block = |i: usize, name: Vec<Span<'static>>| match app.servers.get(i) {
        Some(s) => server_lines(app, s, name, &widths),
        None => match app.row_name(i).and_then(|name| app.off_since(name)) {
            Some(since) => no_file_lines(name, paused(app, 0, since, room(&widths))),
            None => no_file_lines(name, vec![words::kind(ProblemKind::Missing).with("no file on the hub")]),
        },
    };
    draw_list(f, app, area, &format!("Servers {}", app.servers.len()), above, widths.name, &block);
}

fn draw_desktops(f: &mut Frame, app: &App, d: &DesktopsPage, area: Rect) {
    let inner = inner(app, area);
    let mut above = not_read(app, d, inner);
    if !above.is_empty() {
        above.push(Line::raw(""));
    } else if let Some(first) = app.waiting_for_desktops() {
        above.push(no_answer_yet(first));
    } else if d.row_count() == 0 {
        let lines = [Quiet::NoneYet.says(), "On a desktop: sudo stix setup desktop --hub ADDR"];
        above.extend(lines.map(|text| Line::from(quiet(&format!(" {text}")))));
    }
    let widths = widths(app, d.rows.iter().map(|r| &r.report), DESKTOP_STATE_W, inner);
    let block = |i: usize, name: Vec<Span<'static>>| match d.rows.get(i) {
        Some(row) => desktop_lines(app, d, row, name, &widths),
        None => no_file_lines(name, vec![Mark::NotYet.with("never reported")]),
    };
    draw_list(f, app, area, &format!("Desktops {}", d.row_count()), above, widths.name, &block);
}

/// Why the list is not of now, when the last check could not read the desktops.
fn not_read(app: &App, d: &DesktopsPage, w: usize) -> Vec<Line<'static>> {
    const HELP: &str = "F1 says under HUB what to do. r checks again.";
    let hub_away = matches!(app.hub_error, Some(HubError::Unreachable(_)));
    match (app.error.as_ref().or(d.error.as_ref()), &d.hub_error) {
        (Some(e), _) => failure(app, w, &capital(e), None, "F1 says under Troubleshooting what to do. r checks again."),
        (None, Some(e)) if hub_away => {
            failure(app, w, &format!("The hub {} can't be reached.", app.hub), Some(e.reason()), HELP)
        }
        (None, Some(e)) => failure(app, w, "The desktops' folder on the hub can't be read.", Some(e.reason()), HELP),
        (None, None) => app.log_error.as_ref().or(d.log_error.as_ref()).map_or_else(Vec::new, |e| bad_log(e, w)),
    }
}

/// The columns inside the pane in `area`.
fn inner(app: &App, area: Rect) -> usize {
    usize::from(pane("", InUse::No, app.depth).inner(area).width)
}

/// `above`, and then as many blocks as there is room for. `block` has the lines of row `i`, of which the
/// first starts with these spans.
fn draw_list(
    f: &mut Frame,
    app: &App,
    area: Rect,
    title: &str,
    above: Vec<Line<'static>>,
    name_w: usize,
    block: &dyn Fn(usize, Vec<Span<'static>>) -> Vec<Line<'static>>,
) {
    let focused = app.pane() == Pane::Servers;
    let border = pane(title, InUse::when(focused && !app.window_open()), app.depth);
    let inner = border.inner(area);
    f.render_widget(border, area);
    let (w, h) = (usize::from(inner.width), usize::from(inner.height));
    // The empty line after the last one is where the line about the others stands.
    let fits = h.saturating_sub(above.len()) / ROWS;
    let mut lines = above;
    let (rows, sel) = (app.row_count(), app.selection(Pane::Servers));
    let top = top_for(sel, fits);
    for i in (top..rows).take(fits) {
        let on = i == sel;
        let name = fit(app.row_name(i).unwrap_or_default(), name_w - 1);
        let mut block = block(i, vec![Span::raw(" "), selected(on), plain(&name), Span::raw(" ")]);
        if on && focused {
            block[0] = look::bar(std::mem::take(&mut block[0]), w);
        }
        lines.extend(block);
        lines.push(Line::raw(""));
    }
    if let Some(foot) = hidden(top, rows.saturating_sub(top + fits), "") {
        lines.pop();
        lines.push(Line::from(quiet(&format!(" {}{foot}", " ".repeat(marks::WIDTH)))));
    }
    lines.truncate(h);
    f.render_widget(Paragraph::new(cut_lines(lines, w)), inner);
}

/// The names' column is as wide as the longest name needs and a space after it, as long as the rest of
/// the line has its room. The users' is as wide as the longest user name in the last logins needs, as
/// long as the time after it fits.
fn widths<'a>(app: &App, rows: impl Iterator<Item = &'a ServerRow>, state_w: usize, w: usize) -> Widths {
    let longest = (0..app.row_count()).filter_map(|i| app.row_name(i)).map(width).max().unwrap_or(0);
    let most = w.saturating_sub(1 + marks::WIDTH + state_w + TIME_W + AGE_W + 1);
    let user = |s: &ServerRow| match &s.last_login {
        Login::At(user, _) => width(user),
        Login::None | Login::Unknown => 0,
    };
    let most_user = w.saturating_sub(1 + marks::WIDTH + LABEL_W + UP_W + LOGIN.len() + 2 + LOGIN_TIME_W + 1);
    Widths {
        pane: w,
        name: (longest + 1).clamp(LABEL_W, most.max(LABEL_W)),
        user: rows.map(user).max().unwrap_or(0).min(most_user),
    }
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

fn server_lines(app: &App, s: &ServerRow, mut first: Vec<Span<'static>>, widths: &Widths) -> Vec<Line<'static>> {
    if let Some(since) = app.off_since(&s.name) {
        let open = app.problems_when_off(&s.name).len();
        first.extend(paused(app, open, since, room(widths)));
        return with_report(app, s, first, false, widths);
    }
    let (mark, word) = app.condition(s);
    let asleep = app.asleep_since.is_some();
    let age = clock::ago(app.now - s.seen);
    let note = app.pause_set(&s.name).map(|t| format!("  pause set {}", app.local.time(t)));
    let state_w = if asleep { STATE_W + TIME_W } else { STATE_W };
    if let Some(note) = note.filter(|n| state_w + width(&age) + width(n) <= room(widths)) {
        // It needs the room of the clock time, as below. Nothing goes but what the age repeats.
        first.extend(filled(mark.with(word), state_w));
        first.push(quiet(&(age + &note)));
        return with_report(app, s, first, true, widths);
    }
    if app.is_unreadable(s) || asleep {
        // It needs the room of the clock time, which the age repeats.
        first.extend(filled(mark.with(word), STATE_W + TIME_W));
    } else {
        first.extend(filled(mark.with(word), STATE_W));
        first.extend(filled(quiet(&app.local.time(s.seen)), TIME_W));
    }
    first.push(quiet(&age));
    // Nobody knows whether a server that is silent is still up.
    with_report(app, s, first, app.state(s) != State::Offline, widths)
}

fn desktop_lines(
    app: &App,
    page: &DesktopsPage,
    d: &DesktopRow,
    mut first: Vec<Span<'static>>,
    widths: &Widths,
) -> Vec<Line<'static>> {
    let reporting = d.is_reporting(app.judged_at());
    if reporting {
        let (mark, word) = app.desktop_condition(d);
        if app.asleep_since.is_some() {
            first.extend(filled(mark.with(word), DESKTOP_STATE_W + TIME_W));
        } else {
            first.extend(filled(mark.with(word), DESKTOP_STATE_W));
            first.extend(filled(quiet(&app.local.time(d.heard)), TIME_W));
        }
        first.push(quiet(&clock::ago(app.now - d.heard)));
    } else {
        let open = page.open_of(&d.report.name);
        first.extend(last_seen(app, d, open, room(widths)));
    }
    with_report(app, &d.report, first, reporting, widths)
}

/// What is left of the pane after a name.
fn room(widths: &Widths) -> usize {
    widths.pane.saturating_sub(1 + marks::WIDTH + widths.name + 1)
}

/// Since when a server is switched off on purpose, and at the right end that it had `open` problems then, and
/// that this is long: the second goes first when both don't fit.
fn paused(app: &App, open: usize, since: i64, w: usize) -> Vec<Span<'static>> {
    let problems = (open > 0).then(|| Mark::Look.with(&status::count(open, "problem")));
    let days = app.days_paused(since).map(|n| Mark::Look.with(&format!("{n} days")));
    let (day, short) = (app.local.day(since), app.local.day_month(since));
    let texts = [format!("paused since {day}"), format!("paused since {short}"), "paused".to_string()];
    with_marks(&texts, problems.into_iter().chain(days).collect(), w)
}

/// When a silent desktop was last seen, and at the right end of `w` columns what to look at: that it had
/// problems then, and how long it is gone. The second goes first when both don't fit. Before the mark
/// goes, the time gets shorter.
fn last_seen(app: &App, d: &DesktopRow, open: usize, w: usize) -> Vec<Span<'static>> {
    let problems = (open > 0).then(|| Mark::Look.with(&status::count(open, "problem")));
    let days = d.days_away(app.now).map(|n| Mark::Look.with(&status::count(usize::try_from(n).unwrap_or(0), "day")));
    let marks: Vec<Span> = problems.into_iter().chain(days).collect();
    let when = app.local.day_time_near(d.heard, app.now);
    let day = when.split_once(':').and_then(|(day, _)| day.rsplit_once(' ')).map_or("", |(day, _)| day);
    let texts = [format!("last seen {when}"), format!("last seen {day}"), "last seen".to_string()];
    with_marks(&texts, marks, w)
}

/// The longest of these texts that leaves room for the first of the marks, and at the right end of `w` columns
/// the marks, as many as fit.
fn with_marks(texts: &[String; 3], marks: Vec<Span<'static>>, w: usize) -> Vec<Span<'static>> {
    let one = marks.first().map_or(0, |m| 2 + m.width());
    let fits = |text: &&String| marks::WIDTH + width(text.trim_end()) + one <= w;
    let text = texts.iter().find(fits).unwrap_or(&texts[2]);
    let text = Mark::NotYet.with(text.trim_end());
    let mut room = w.saturating_sub(text.width());
    let mut shown = Vec::new();
    for mark in marks {
        if shown.is_empty() || 2 + mark.width() <= room {
            room = room.saturating_sub(2 + mark.width());
            shown.extend([Span::raw("  "), mark]);
        }
    }
    [vec![text, Span::raw(" ".repeat(room))], shown].concat()
}

/// `first`, and three lines of what the last good report says. `up` is whether it is known to be on.
fn with_report(app: &App, s: &ServerRow, first: Vec<Span<'static>>, up: bool, widths: &Widths) -> Vec<Line<'static>> {
    if s.no_vitals {
        let indent = Span::raw(" ".repeat(1 + marks::WIDTH));
        let nothing = Line::from(vec![indent, Mark::NotYet.with("no readable file yet")]);
        return vec![Line::from(first), nothing, Line::raw(""), Line::raw("")];
    }
    let room = widths.pane.saturating_sub(1 + marks::WIDTH + LABEL_W + 1);
    let address = match s.ips.is_empty() {
        true => Mark::NoValue.with("none reported"),
        false => plain(&as_many_as_fit(&s.ips, "  ", room)),
    };
    let up = if up { words::says(key::UPTIME, Some(&s.uptime)) } else { Mark::NoValue.alone() };
    let up = Span::styled(cut(&up.content, UP_W - 1), up.style);
    let mut upgraded = vec![label("Upgraded")];
    let date = s.last_upgrade.map_or_else(|| Mark::NoValue.with("unknown"), |t| plain(&app.local.day(t)));
    upgraded.extend(filled(date, DATE_W));
    if s.updates_available {
        upgraded.push(Mark::Look.with(words::UPDATES_WAITING));
    }
    let login = login(app, &s.last_login, widths.user);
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
fn no_file_lines(mut first: Vec<Span<'static>>, says: Vec<Span<'static>>) -> Vec<Line<'static>> {
    first.extend(says);
    let dash = || Mark::NoValue.alone();
    vec![
        Line::from(first),
        Line::from(vec![label("Address"), dash()]),
        up_line(dash(), vec![dash()]),
        Line::from(vec![label("Upgraded"), dash()]),
    ]
}
