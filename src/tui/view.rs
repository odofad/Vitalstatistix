//! Drawing the dashboard (docs/mockups/stix.md): the Hub box and the Problems table, of the servers
//! or on the desktops' page of those; `servers` has the third pane. Pure: it reads the [`App`] only.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::app::{App, FirstCheck, Pane, ProblemRow, Screen, ServerRow};
use super::desktops::DesktopsPage;
use super::look;
use super::marks::{self, selected, Mark};
use super::widgets::{
    as_many_as_fit, capital, cut, cut_lines, fit, hidden, pane, right, top_for, width, wrap, InUse, GAP,
};
use super::{frame, pages, servers, words};
use super::{MIN_H, MIN_W};
use crate::clock;
use crate::desktops::Quiet;
use crate::fetch::HubError;
use crate::side::Side;
use crate::status::{count, Problem, ProblemKind, State, FRESH_UNDER};

/// The labels in the Hub box; a long name of the hub gets more, up to the second.
const LABEL_W: usize = 15;
const LABEL_MAX: usize = 26;
/// The most lines that a reason gets in the Hub box.
const REASON_ROWS: usize = 3;
/// The narrowest and widest KIND. The widest SERVER or DESKTOP is a quarter of the pane.
const KIND_W: (usize, usize) = (4, 12);

pub fn draw(f: &mut Frame, app: &App) {
    draw_screen(f, app);
    look::suit(f.buffer_mut(), app.depth);
}

/// Whether the window has room for the screens of stix.
pub fn fits(area: Rect) -> bool {
    area.width >= MIN_W && area.height >= MIN_H
}

fn draw_screen(f: &mut Frame, app: &App) {
    let area = f.area();
    if !fits(area) {
        let msg = format!(
            "The terminal is {}×{}; stix needs at least {MIN_W}×{MIN_H}. Make the window larger, or press q to quit.",
            area.width, area.height
        );
        f.render_widget(Paragraph::new(msg).wrap(ratatui::widgets::Wrap { trim: true }), area);
        return;
    }
    frame::draw(f, app, area);
    if app.screen == Screen::Dashboard {
        draw_dashboard(f, app, area);
    } else {
        pages::draw_page(f, app, area);
    }
    pages::draw_overlays(f, app, area);
}

/// The dashboard's two columns.
fn columns(area: Rect) -> [Rect; 2] {
    let [_, page, _] = frame::areas(area);
    Layout::horizontal([Constraint::Ratio(8, 15), Constraint::Ratio(7, 15)]).areas(page)
}

/// Where the list of servers or desktops is: the ping window covers exactly it.
pub fn servers_area(area: Rect) -> Rect {
    columns(area)[1]
}

fn draw_dashboard(f: &mut Frame, app: &App, area: Rect) {
    let [left, right] = columns(area);
    servers::draw(f, app, right);
    if app.desktops_open().is_some() {
        return draw_problems(f, app, left);
    }
    let inner = usize::from(left.width.saturating_sub(2));
    let hub = hub_lines(app, inner);
    let height = u16::try_from(hub.len() + 2).unwrap_or(u16::MAX);
    let [top, below] = Layout::vertical([Constraint::Length(height), Constraint::Min(0)]).areas(left);
    f.render_widget(Paragraph::new(cut_lines(hub, inner)).block(pane("Hub", InUse::No, app.depth)), top);
    draw_problems(f, app, below);
}

/// A pane's text before the first answer.
pub fn no_answer_yet(first: FirstCheck) -> Line<'static> {
    let says = match first {
        FirstCheck::Running => Mark::Now.with("checking …"),
        FirstCheck::Lost => Mark::NotYet.with("not checked yet"),
    };
    Line::from(vec![Span::raw(" "), says])
}

/// The worst of these kinds of problem, for a line that names several.
fn worst(problems: &[&Problem]) -> Mark {
    if problems.iter().any(|p| p.is_serious()) {
        Mark::Stop
    } else {
        Mark::Look
    }
}

/// Two lines, and a third for what the HUB lines say beside problems of the hub's own machine.
/// When the last check got nothing, why that is and what to do about it stands there instead.
fn hub_lines(app: &App, w: usize) -> Vec<Line<'static>> {
    if let Some(e) = &app.error {
        return failure(app, w, &capital(e), None, "F1 says under Troubleshooting what to do. r checks again.");
    }
    let mut lines = hub_itself(app, w);
    lines.extend(app.log_error.iter().flat_map(|e| bad_log(e, w)));
    lines
}

/// A check that did its work, but for the problem log.
pub fn bad_log(error: &str, w: usize) -> Vec<Line<'static>> {
    let room = w.saturating_sub(2 + marks::WIDTH);
    let below = " ".repeat(1 + marks::WIDTH);
    let said = wrap(&format!("The check is done, but stix {error}"), room, REASON_ROWS).into_iter().enumerate();
    let said = said.map(|(i, text)| {
        let text = if i == 0 { Mark::Look.with(&text) } else { Mark::Look.goes_on(&text) };
        Line::from(vec![Span::raw(" "), text])
    });
    let help = wrap("F1 says under Troubleshooting what to do.", room, REASON_ROWS);
    said.chain(help.into_iter().map(|text| Line::from(quiet(&format!("{below}{text}"))))).collect()
}

/// What there is to say about the hub.
fn hub_itself(app: &App, w: usize) -> Vec<Line<'static>> {
    if let Some(first) = app.waiting() {
        let checking = Mark::Now.with(&format!("checking {} …", app.hub));
        return vec![match first {
            FirstCheck::Running => Line::from(vec![Span::raw(" "), checking]),
            FirstCheck::Lost => no_answer_yet(first),
        }];
    }
    if let Some(e) = &app.hub_error {
        let what = match e {
            HubError::Unreachable(_) => format!("The hub {} can't be reached.", app.hub),
            HubError::FolderUnreadable(_) => format!("The hub {} answers, but its folder can't be read.", app.hub),
        };
        return failure(app, w, &what, Some(e.reason()), "F1 says under HUB what to do. r checks again.");
    }
    let name = app.hub_server().map(|s| format!("{} file", s.name));
    let label_w = name.as_deref().map_or(0, |n| width(n) + GAP.len()).clamp(LABEL_W, LABEL_MAX);
    let label = |text: &str| quiet(&format!(" {}{GAP}", fit(text, label_w - GAP.len())));
    let mut lines = vec![match app.hub_server() {
        Some(s) => {
            let (mark, word) = app.condition(s);
            // Of a long name the end goes, and "file" stays.
            let name = cut(&s.name, label_w - GAP.len() - " file".len());
            let age = quiet(&format!("   {}", clock::ago(app.now - s.seen)));
            Line::from(vec![label(&format!("{name} file")), mark.with(word), age])
        }
        None => Line::from(vec![label("Its own file"), Mark::Look.with("not there")]),
    }];
    let (sentences, machine): (Vec<_>, Vec<_>) =
        app.hub_problems().into_iter().partition(|p| p.kind == ProblemKind::Hub);
    let mut title = "Hub problems";
    for group in [machine, sentences].iter().filter(|g| !g.is_empty()) {
        let text = |p: &&Problem| match p.kind {
            ProblemKind::Hub => p.detail.clone(),
            _ => format!("{} {}", p.label(), p.text(app.local, app.now)),
        };
        let texts: Vec<String> = group.iter().map(text).collect();
        let room = w.saturating_sub(1 + label_w + marks::WIDTH + 1);
        lines.push(Line::from(vec![label(title), worst(group).with(&as_many_as_fit(&texts, "; ", room))]));
        title = "";
    }
    if lines.len() == 1 {
        lines.push(Line::from(vec![label(title), plain("none")]));
    }
    lines
}

/// Why there is no new answer, in whole sentences: what is so, what the tool said, what the
/// screen still shows, and what to do.
pub fn failure(app: &App, w: usize, what: &str, reason: Option<&str>, to_do: &str) -> Vec<Line<'static>> {
    let room = w.saturating_sub(2 + marks::WIDTH);
    let below = |text: String| Line::from(quiet(&format!(" {}{text}", " ".repeat(marks::WIDTH))));
    let mut lines = Vec::new();
    for (i, text) in wrap(what, room, REASON_ROWS).into_iter().enumerate() {
        // The mark is in front of the first; the others start under its word.
        lines.push(if i == 0 {
            Line::from(vec![Span::raw(" "), Mark::Stop.with(&text)])
        } else {
            Line::from(vec![Span::raw(" "), Mark::Stop.goes_on(&text)])
        });
    }
    lines.extend(reason.into_iter().flat_map(|r| wrap(r, room, REASON_ROWS)).map(below));
    let shown = if app.row_count() > 0 { "The last reports are still shown. " } else { "" };
    lines.extend(wrap(&format!("{shown}{to_do}"), room, REASON_ROWS).into_iter().map(below));
    lines
}

/// The widths of KIND and of the machine's name under its head, from all the rows, so that they don't
/// change while scrolling.
fn problem_columns(problems: &[ProblemRow], machine: &str, w: usize) -> (usize, usize) {
    let widest = |text: fn(&Problem) -> String| problems.iter().map(|r| width(&text(&r.problem))).max().unwrap_or(0);
    let kind = widest(Problem::label).clamp(KIND_W.0, KIND_W.1);
    (kind, widest(|p| p.server.clone()).clamp(width(machine), (w / 4).max(width(machine))))
}

fn draw_problems(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.pane() == Pane::Problems;
    let problems = app.listed();
    let block = pane(&format!("Problems {}", problems.len()), InUse::when(focused && !app.window_open()), app.depth);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let (w, h) = (usize::from(inner.width), usize::from(inner.height));
    let desktops = app.desktops_open();
    let waiting = if desktops.is_some() { app.waiting_for_desktops() } else { app.waiting() };
    let foot = desktops.map_or_else(|| vec![CURRENT_ONLY.to_string()], |d| who_is_listed(d, w));
    let nobody = desktops.and_then(|d| d.quiet(app.judged_at()));
    let mut lines = match waiting {
        Some(first) => vec![no_answer_yet(first)],
        None if problems.is_empty() => {
            let mut lines = match nobody {
                Some(quiet) => vec![foot_line(quiet.says())],
                None => nothing_wrong(app, w),
            };
            if desktops.is_some() && nobody != Some(Quiet::NoneYet) {
                lines.resize(h.saturating_sub(foot.len()).max(lines.len()), Line::raw(""));
                lines.extend(foot.iter().map(|text| foot_line(text)));
            }
            lines
        }
        None => problem_table(app, focused, w, h, &foot),
    };
    lines.truncate(h);
    f.render_widget(Paragraph::new(cut_lines(lines, w)), inner);
}

const CURRENT_ONLY: &str = "Current problems only. Resolved ones are in the log.";

fn foot_line(text: &str) -> Line<'static> {
    Line::from(quiet(&format!(" {text}")))
}

/// What a list of the desktops' problems leaves out: a desktop that is off or away is not in it.
fn who_is_listed(d: &DesktopsPage, w: usize) -> Vec<String> {
    let mut lines = vec!["Only desktops that are reporting are listed here.".to_string()];
    let others: Vec<String> = d.silent_with_problems().into_iter().map(str::to_string).collect();
    if !others.is_empty() {
        let says = if others.len() == 1 { "other" } else { "others" };
        let start = format!("{} {says} had a problem when last seen: ", others.len());
        let names = as_many_as_fit(&others, ", ", w.saturating_sub(width(&start) + 2));
        lines.push(start + &names);
    }
    lines
}

/// The heads, as many rows as there is room for, and `below` at the bottom. When not all rows show, how
/// many don't stands there too: before what the desktops' page always says, or in place of the servers'
/// one line.
fn problem_table(app: &App, focused: bool, w: usize, h: usize, below: &[String]) -> Vec<Line<'static>> {
    let (problems, sel) = (app.listed(), app.selection(Pane::Problems));
    let machine = app.desktops_open().map_or(Side::Servers, |_| Side::Desktops).machine().to_uppercase();
    let (kind_w, name_w) = problem_columns(problems, &machine, w);
    let always = if app.desktops_open().is_some() { below } else { &[] };
    // Up to PROBLEM: a space, the selection, the mark, and two columns.
    let before = 1 + 2 * marks::WIDTH + kind_w + name_w + 2 * GAP.len();
    let room = w.saturating_sub(before + 1);
    // `more` stands after the problem, quiet, as far as there is room.
    let line = |left: Vec<Span<'static>>, problem: &str, more: &str, since: &str, style: fn(&str) -> Span<'static>| {
        // SINCE is as wide as what it says, so a short time leaves more of the problem.
        let since_w = if since.is_empty() { 0 } else { width(since) + 1 };
        let room = room.saturating_sub(since_w);
        let text = if more.is_empty() { fit(problem, room) } else { cut(problem, room) };
        let rest = room.saturating_sub(width(&text));
        // Without room there is nothing to cut either: the problem's own "…" is the sign.
        let more = if more.is_empty() || rest == 0 { String::new() } else { fit(more, rest) };
        let mut spans = left;
        spans.extend([style(&text), quiet(&more), quiet(&right(since, since_w)), Span::raw(" ")]);
        Line::from(spans)
    };
    let heads =
        format!("{}{}{GAP}{}{GAP}", " ".repeat(1 + 2 * marks::WIDTH), fit("KIND", kind_w), fit(&machine, name_w));
    let mut lines = vec![line(vec![quiet(&heads)], "PROBLEM", "", "SINCE", quiet)];
    let mut rows = h.saturating_sub(1 + below.len());
    if problems.len() > rows {
        rows = h.saturating_sub(2 + always.len());
    }
    let top = top_for(sel, rows);
    for (i, r) in problems.iter().enumerate().skip(top).take(rows) {
        let on = i == sel;
        let left = vec![
            Span::raw(" "),
            selected(on),
            words::level(r.problem.is_serious()).with(&fit(&r.problem.label(), kind_w)),
            plain(&format!("{GAP}{}{GAP}", fit(&r.problem.server, name_w))),
        ];
        let since = r.since.map(|s| s.narrow(app.local, app.now)).unwrap_or_default();
        let unknown = r.problem.unknown_since(app.local, app.now).map(|says| format!("; {says}")).unwrap_or_default();
        let row = line(left, &r.problem.detail, &unknown, &since, plain);
        // The other pane keeps its place too; the bar is where the keys go.
        lines.push(if on && focused { look::bar(row, w) } else { row });
    }
    let foot = match hidden(top, problems.len().saturating_sub(top + rows), "") {
        Some(rest) => [&[rest], always].concat(),
        None => below.to_vec(),
    };
    lines.resize(h.saturating_sub(foot.len()), Line::raw(""));
    lines.extend(foot.iter().map(|text| foot_line(text)));
    lines
}

/// What the Problems pane says without a problem, and nothing that isn't so.
fn nothing_wrong(app: &App, w: usize) -> Vec<Line<'static>> {
    let minutes = FRESH_UNDER.as_secs() / 60;
    // By its age now: a check that left a server out, or none lately, says nothing about it.
    let fresh = |s: &&ServerRow| s.held.is_none() && app.state(s) == State::Fresh && !app.is_unreadable(s);
    let (reported, all, side) = match app.desktops_open() {
        Some(d) => (d.reporting(app.judged_at()), d.row_count(), Side::Desktops),
        None => {
            let on = |s: &&ServerRow| app.off_since(&s.name).is_none();
            (app.servers.iter().filter(on).filter(fresh).count(), app.servers_on(), Side::Servers)
        }
    };
    let machine = side.machine();
    let machines = match (reported, all) {
        (_, 0) => "No server has a file on the hub yet.".to_string(),
        (1, 1) => format!("The one {machine} reported in the last {minutes} minutes."),
        (n, _) if n == all => format!("All {all} {machine}s reported in the last {minutes} minutes."),
        (n, _) => format!("{n} of {all} {machine}s reported in the last {minutes} minutes."),
    };
    let (off, off_with_problems) = match app.desktops_open() {
        Some(_) => (Vec::new(), Vec::new()),
        None => (app.all_paused(), app.paused_with_problems()),
    };
    // Lines further down name the others: nobody knows that their problems are solved.
    let others =
        !off_with_problems.is_empty() || app.desktops_open().is_some_and(|d| !d.silent_with_problems().is_empty());
    let none = app.desktops_open().is_none() && app.all_are_paused();
    // After a sleep nothing is said as if it were so now.
    let asleep = app.asleep_since.is_some();
    let failed = app.error.is_some() || (asleep && app.hub_error.is_some());
    // After a mark they stand under its text.
    let indent = if (none || (others && !asleep)) && !failed { 0 } else { marks::WIDTH };
    let below = |text: &str| Line::from(quiet(&format!(" {}{text}", " ".repeat(indent))));
    let marked = |text| Line::from(vec![Span::raw(" "), text]);
    let found_none = "The last check that worked found no problems";
    let first = match (asleep, failed) {
        (_, false) if none => None,
        (true, _) if others && !none => {
            Some(marked(Mark::NotYet.with(&format!("No problems on {machine}s that were reporting"))))
        }
        (true, true) => Some(marked(Mark::NotYet.with(found_none))),
        (true, false) => Some(marked(Mark::NotYet.with("There were no problems before this computer slept"))),
        (false, true) => Some(marked(Mark::Look.with(found_none))),
        (false, false) if others => Some(below(&format!("No problems on {machine}s that are reporting."))),
        (false, false) => Some(marked(Mark::Good.with("Nothing needs attention"))),
    };
    let names = |start: String, names: &[String]| {
        let room = w.saturating_sub(indent + 2 + width(&start));
        (!names.is_empty()).then(|| below(&(start + &as_many_as_fit(names, ", ", room))))
    };
    let are = if off.len() == 1 { "is" } else { "are" };
    let gap = first.is_some().then(|| Line::raw(""));
    let (reported, paused) = if none {
        let is = if asleep { "was" } else { "is" };
        (names(format!("No server {is} reporting; {} {are} paused: ", off.len()), &off), None)
    } else {
        ((!asleep).then(|| below(&machines)), names(format!("{} {are} paused: ", count(off.len(), "server")), &off))
    };
    let lines = [
        first,
        gap,
        reported,
        names("paused with a problem when last seen: ".to_string(), &off_with_problems),
        paused,
        Some(below(if asleep { "Nothing newer is known yet." } else { "Resolved problems are in the log." })),
    ];
    lines.into_iter().flatten().collect()
}

pub fn quiet(s: &str) -> Span<'static> {
    Span::styled(s.to_string(), look::quiet())
}

pub fn plain(s: &str) -> Span<'static> {
    Span::styled(s.to_string(), look::text())
}
