//! The dashboard's state: the last check, turned into the rows the panes show,
//! which screen is open, and where the focus and selection are. No drawing and no
//! I/O here; keys are in `keys`.

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::desktops::{DesktopRow, DesktopsPage};
use super::look::Depth;
use super::marks::Mark;
use super::words;
use crate::check::{Check, Pause};
use crate::clock::{self, Local};
use crate::desktops::{Desktops, LONG_AGO};
use crate::fetch::{Cached, Fetched, HubError};
use crate::problemlog::Entry;
use crate::side::Side;
use crate::since::{Since, Starts};
use crate::status::{self, Problem, ProblemKind, State};
use crate::vitals::{key, value, Vitals};

/// Which pane has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Problems,
    /// The list of the servers, or of the desktops on their page.
    Servers,
}

/// How the first check stands, before any has ended with an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstCheck {
    Running,
    /// It ended without one.
    Lost,
}

/// Which screen is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    /// One server's full vitals.
    Detail,
    /// The problem log.
    Log,
    Help,
    About,
}

/// What the run loop should do after a key: everything that reads or writes files
/// or runs a tool happens there, not in the key handlers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Quit,
    Refresh,
    /// Read the problem log for the log screen.
    LoadLog,
    ClearLog,
    ExportLog,
    /// Ping this address (already checked to be an IP address).
    Ping(IpAddr),
}

/// The ping overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ping {
    /// `node01.local 10.0.0.2`
    pub target: String,
    /// The output, once ping has finished.
    pub lines: Vec<String>,
    pub done: bool,
}

/// One server in the Servers pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRow {
    pub name: String,
    /// When the server's file was written (epoch seconds), so its age ticks between fetches.
    pub seen: i64,
    /// The state while its age says nothing: the one shown last time, for a server this check
    /// left out, or stale, for a file dated in the future.
    pub held: Option<State>,
    /// This check left it out and judged nothing of it; its copy is from an earlier one.
    pub left_out: bool,
    /// Why its newest files could not be read, when that is so.
    pub unreadable: Option<String>,
    /// When the newest of those was written, where stix has it.
    pub broken: Option<i64>,
    /// No good copy at all.
    pub no_vitals: bool,
    pub ips: Vec<String>,
    pub uptime: String,
    /// `user` and when, `none`, or `unknown`.
    pub last_login: Login,
    pub last_upgrade: Option<i64>,
    pub updates_available: bool,
}

/// The last login as the file gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Login {
    At(String, i64),
    None,
    Unknown,
}

/// One line in the Problems pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemRow {
    pub problem: Problem,
    /// When it appeared, from the problem log.
    pub since: Option<Since>,
}

/// A line for the person at the keys, and how it went. It stays until the next key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub mark: Mark,
    pub text: String,
    /// It is about a check, so the next one that starts takes it away.
    pub about_check: bool,
}

impl Message {
    pub fn new(mark: Mark, text: impl Into<String>) -> Self {
        Self { mark, text: text.into(), about_check: false }
    }

    pub fn about_check(self) -> Self {
        Self { about_check: true, ..self }
    }
}

/// The dashboard.
#[derive(Debug, Clone)]
pub struct App {
    /// How many colours the terminal shows.
    pub depth: Depth,
    /// This computer's name.
    pub machine: String,
    /// The hub's address from the config.
    pub hub: String,
    pub local: Local,
    /// The time to draw with (epoch seconds); the run loop sets it every frame.
    pub now: i64,
    pub problems: Vec<ProblemRow>,
    /// The servers with a file on the hub, freshest first.
    pub servers: Vec<ServerRow>,
    /// The names that belong on the list but have no file: a row each, after `servers`.
    pub no_file: Vec<String>,
    /// The servers that are paused on the hub, by name.
    pub paused: BTreeMap<String, Pause>,
    /// The problems that silent servers had when they last reported: not listed.
    pub silent: Vec<ProblemRow>,
    /// The hub's reason, while it can't be reached.
    pub hub_error: Option<HubError>,
    /// When the last check ran; `None` before the first one finishes.
    pub checked: Option<i64>,
    pub refreshing: bool,
    /// When a check last reached the hub.
    pub reached: Option<i64>,
    /// When the next check starts by itself; the run loop sets it every frame.
    pub next_check: Option<i64>,
    /// The computer slept, and the check after that hasn't reached the hub yet: until it did, or gave up, the
    /// machines are as they were at this time, for that they went silent since isn't known.
    pub asleep_since: Option<i64>,
    /// That check didn't reach the hub, and another one follows soon.
    pub trying_again: bool,
    /// Set by the running check: another stix is checking, and this check waits for it.
    pub waits_for_other: Arc<AtomicBool>,
    /// Set by the first check once it has read the copies of the reports that this client keeps.
    pub copies_read: Arc<AtomicBool>,
    /// Why the last check gave no answer, when that is this computer's fault (its cache could not be used).
    pub error: Option<String>,
    /// What is wrong with the problem log, by a check that did its work.
    pub log_error: Option<String>,
    pub focus: Pane,
    pub prob_sel: usize,
    pub srv_sel: usize,
    /// The desktops' page; `None` when this client doesn't read them.
    pub desktops: Option<DesktopsPage>,
    /// Which of the two pages is open, or what is open was opened from.
    pub side: Side,
    pub screen: Screen,
    /// Where Esc in Help goes back to.
    pub help_back: Screen,
    /// The server the Detail screen shows.
    pub detail: Option<String>,
    /// Every server's last good file, for Detail.
    pub vitals: BTreeMap<String, Vitals>,
    /// The problem log, oldest first, as last read.
    pub log: Vec<Entry>,
    /// Scroll offset of the open page (Detail, Log, Help, About).
    pub scroll: usize,
    /// The log screen is asking whether to clear.
    pub confirm_clear: bool,
    /// A one-line message at the bottom (export done, clear failed, …).
    pub message: Option<Message>,
    pub ping: Option<Ping>,
}

impl App {
    pub fn new(hub: &str, local: Local, now: i64) -> Self {
        Self {
            depth: Depth::Exact,
            machine: String::new(),
            hub: hub.to_string(),
            local,
            now,
            problems: Vec::new(),
            servers: Vec::new(),
            no_file: Vec::new(),
            paused: BTreeMap::new(),
            silent: Vec::new(),
            hub_error: None,
            checked: None,
            refreshing: false,
            reached: None,
            next_check: None,
            asleep_since: None,
            trying_again: false,
            waits_for_other: Arc::default(),
            copies_read: Arc::default(),
            error: None,
            log_error: None,
            focus: Pane::Problems,
            prob_sel: 0,
            srv_sel: 0,
            desktops: None,
            side: Side::Servers,
            screen: Screen::Dashboard,
            help_back: Screen::Dashboard,
            detail: None,
            vitals: BTreeMap::new(),
            log: Vec::new(),
            scroll: 0,
            confirm_clear: false,
            message: None,
            ping: None,
        }
    }

    /// The first check, for as long as none has ever ended with an answer.
    pub fn waiting(&self) -> Option<FirstCheck> {
        let first = if self.error.is_none() { FirstCheck::Running } else { FirstCheck::Lost };
        self.checked.is_none().then_some(first)
    }

    /// The same for the desktops: their part of the first check comes after the servers'.
    pub fn waiting_for_desktops(&self) -> Option<FirstCheck> {
        let page = self.desktops.as_ref().filter(|d| !d.answered)?;
        let lost = self.error.is_some() || page.error.is_some();
        Some(if lost { FirstCheck::Lost } else { FirstCheck::Running })
    }

    /// The desktops' page, when that is the open one.
    pub fn desktops_open(&self) -> Option<&DesktopsPage> {
        self.desktops.as_ref().filter(|_| self.side == Side::Desktops)
    }

    fn desktops_open_mut(&mut self) -> Option<&mut DesktopsPage> {
        self.desktops.as_mut().filter(|_| self.side == Side::Desktops)
    }

    /// The problems that the open page lists.
    pub fn listed(&self) -> &[ProblemRow] {
        self.desktops_open().map_or(&self.problems, |d| &d.problems)
    }

    /// The pane in use on the open page.
    pub fn pane(&self) -> Pane {
        self.desktops_open().map_or(self.focus, |d| d.focus)
    }

    /// Goes to the other pane of the open page.
    pub fn switch_pane(&mut self) {
        let other = if self.pane() == Pane::Problems { Pane::Servers } else { Pane::Problems };
        match self.desktops_open_mut() {
            Some(d) => d.focus = other,
            None => self.focus = other,
        }
    }

    /// The selected row of this pane of the open page.
    pub fn selection(&self, pane: Pane) -> usize {
        match (self.desktops_open(), pane) {
            (None, Pane::Problems) => self.prob_sel,
            (None, Pane::Servers) => self.srv_sel,
            (Some(d), Pane::Problems) => d.prob_sel,
            (Some(d), Pane::Servers) => d.row_sel,
        }
    }

    /// Selects a row of the pane in use, or the last one when there are not so many.
    pub fn select(&mut self, row: usize) {
        let pane = self.pane();
        let rows = if pane == Pane::Problems { self.listed().len() } else { self.row_count() };
        let row = row.min(rows.saturating_sub(1));
        match (self.desktops_open_mut(), pane) {
            (None, Pane::Problems) => self.prob_sel = row,
            (None, Pane::Servers) => self.srv_sel = row,
            (Some(d), Pane::Problems) => d.prob_sel = row,
            (Some(d), Pane::Servers) => d.row_sel = row,
        }
    }

    /// The name in row `i` of the open page's list.
    pub fn row_name(&self, i: usize) -> Option<&str> {
        if let Some(d) = self.desktops_open() {
            return d.row_name(i);
        }
        self.server_name(i)
    }

    /// The name in row `i` of the Servers pane.
    fn server_name(&self, i: usize) -> Option<&str> {
        let names = self.servers.iter().map(|s| s.name.as_str());
        names.chain(self.no_file.iter().map(String::as_str)).nth(i)
    }

    /// How many rows the open page's list has.
    pub fn row_count(&self) -> usize {
        self.desktops_open().map_or(self.servers.len() + self.no_file.len(), DesktopsPage::row_count)
    }

    /// The machine under the cursor: the selected one, or the selected problem's.
    pub fn selected(&self) -> Option<&str> {
        let at = self.selection(self.pane());
        match self.pane() {
            Pane::Servers => self.row_name(at),
            Pane::Problems => self.listed().get(at).map(|r| r.problem.server.as_str()),
        }
    }

    /// What the open page has from this machine's report, if there is one.
    pub fn row(&self, name: &str) -> Option<&ServerRow> {
        match self.desktops_open() {
            Some(d) => d.row(name).map(|r| &r.report),
            None => self.servers.iter().find(|s| s.name == name),
        }
    }

    /// The last good file of a machine of the open page.
    pub fn vitals_of(&self, name: &str) -> Option<&Vitals> {
        self.desktops_open().map_or(&self.vitals, |d| &d.vitals).get(name)
    }

    /// Whether there is anything to open for this name.
    pub fn has_file(&self, name: &str) -> bool {
        self.row(name).is_some()
    }

    /// The first address of a machine. It comes from a vitals file (untrusted, rulebook §16), so
    /// only a real IP address counts.
    pub fn address(&self, name: &str) -> Option<IpAddr> {
        self.row(name)?.ips.iter().find_map(|ip| ip.parse().ok())
    }

    /// Whether a window is open over the page; it is then what is in use.
    pub fn window_open(&self) -> bool {
        self.ping.is_some() || self.confirm_clear
    }

    /// The time goes on, also between two checks.
    pub fn set_now(&mut self, now: i64) {
        self.now = now;
        let at = self.judged_at();
        self.paused_go_silent();
        self.desktops.iter_mut().for_each(|d| d.at(at));
    }

    /// The time by which a machine is fresh, silent or offline.
    pub fn judged_at(&self) -> i64 {
        self.asleep_since.unwrap_or(self.now)
    }

    /// The check after a sleep has its answer, or there will be none.
    pub fn sleep_is_over(&mut self) {
        (self.asleep_since, self.trying_again) = (None, false);
    }

    /// A paused server that falls silent between two checks is off: its problems are then no longer listed.
    fn paused_go_silent(&mut self) {
        let off: BTreeSet<String> = self.all_paused().into_iter().collect();
        let silent = |p: &ProblemRow| off.contains(&p.problem.server) && status::offline_hides(&p.problem);
        if self.problems.iter().any(silent) {
            let (went, stay) = std::mem::take(&mut self.problems).into_iter().partition(silent);
            self.problems = stay;
            self.silent.extend::<Vec<_>>(went);
            self.prob_sel = self.prob_sel.min(self.problems.len().saturating_sub(1));
        }
    }

    /// A check starts. It takes away what was said about the one before, and not the check's end:
    /// that can come before the message was ever drawn.
    pub fn check_started(&mut self) {
        self.refreshing = true;
        self.waits_for_other = Arc::default();
        self.message = self.message.take().filter(|m| !m.about_check);
    }

    /// Takes in a finished check. The selection stays on the same server if it is still there.
    pub fn set_check(&mut self, c: &Check) {
        self.sleep_is_over();
        let at = clock::epoch(c.at);
        let keep = self.server_name(self.srv_sel).map(str::to_string);
        self.problems = problem_rows(&c.problems, &c.since);
        self.servers = c.fetched.servers.iter().map(|s| server_row(s, at, &c.problems)).collect();
        self.vitals = vitals_by_name(&c.fetched);
        self.servers.sort_by(|a, b| b.seen.cmp(&a.seen).then_with(|| a.name.cmp(&b.name)));
        // As the problem goes, so goes the row, also while the hub can't be reached.
        let missing = c.problems.iter().filter(|p| p.kind == ProblemKind::Missing).map(|p| p.server.clone());
        let paused = c.paused.iter().filter(|(_, p)| p.off).map(|(name, _)| name.clone());
        self.no_file = missing.chain(paused).filter(|n| self.servers.iter().all(|s| s.name != *n)).collect();
        self.paused = c.paused.clone();
        self.silent = problem_rows(&c.silent, &c.since);
        self.no_file.sort();
        self.hub_error = c.fetched.hub_error.clone();
        self.checked = Some(at);
        if self.hub_error.is_none() {
            self.reached = self.checked;
        }
        self.error = None;
        self.log_error = c.log_error.as_ref().map(ToString::to_string);
        let rows = self.servers.len() + self.no_file.len();
        self.srv_sel = keep_selection(keep.as_deref(), rows, |i| self.server_name(i));
        self.prob_sel = self.prob_sel.min(self.problems.len().saturating_sub(1));
    }

    /// Takes in what the check found about the desktops, after the servers.
    pub fn set_desktops(&mut self, found: &Desktops) {
        let now = self.judged_at();
        if let Some(d) = &mut self.desktops {
            d.set(found);
            d.at(now);
        }
    }

    /// The server whose file is the hub's own: it lists the hub's address among its
    /// IPs, or has the hub's name.
    pub fn hub_server(&self) -> Option<&ServerRow> {
        let short = self.hub.split('.').next().unwrap_or_default();
        self.servers.iter().find(|s| s.ips.contains(&self.hub) || s.name == self.hub || s.name == short)
    }

    /// The problems with the hub: those of its machine, and what a HUB line says about a fetch
    /// that worked. Why the hub can't be reached is shown on its own.
    pub fn hub_problems(&self) -> Vec<&Problem> {
        let machine = self.hub_server().map(|h| h.name.as_str());
        let of_hub = |p: &&Problem| match p.kind {
            ProblemKind::Hub => self.hub_error.is_none(),
            _ => Some(p.server.as_str()) == machine,
        };
        self.problems.iter().map(|r| &r.problem).filter(of_hub).collect()
    }

    /// The state a server is in now, from its age.
    pub fn state(&self, s: &ServerRow) -> State {
        if let Some(held) = s.held {
            return held;
        }
        let age = u64::try_from(self.judged_at() - s.seen).unwrap_or(0);
        status::state_for_age(std::time::Duration::from_secs(age))
    }

    /// Whether its files arrive but can't be read, which is said in place of the state: that is no
    /// good one, however new they are. A server that is offline is that first, as in its problems.
    pub fn is_unreadable(&self, s: &ServerRow) -> bool {
        s.unreadable.is_some() && self.state(s) != State::Offline && self.off_since(&s.name).is_none()
    }

    /// Since when this server is switched off on purpose. One that still reports is not, though its pause is set
    /// (see [`pause_set`](Self::pause_set)).
    pub fn off_since(&self, name: &str) -> Option<i64> {
        // A desktop can have a server's name.
        self.desktops_open().map_or_else(|| self.server_off_since(name), |_| None)
    }

    fn server_off_since(&self, name: &str) -> Option<i64> {
        self.paused.get(name).filter(|pause| pause.is_off(self.judged_at())).map(|pause| pause.since)
    }

    /// When the pause of a server that still reports was set.
    pub fn pause_set(&self, name: &str) -> Option<i64> {
        let pause = self.paused.get(name).filter(|_| self.desktops_open().is_none())?;
        self.off_since(name).is_none().then_some(pause.since)
    }

    /// For how many days a server has been paused, once they are many.
    pub fn days_paused(&self, since: i64) -> Option<u64> {
        let secs = u64::try_from(self.now - since).unwrap_or(0);
        (secs >= LONG_AGO.as_secs()).then_some(secs / (24 * 3600))
    }

    /// The names of the paused servers that are off, in order.
    pub fn all_paused(&self) -> Vec<String> {
        self.paused.keys().filter(|name| self.server_off_since(name).is_some()).cloned().collect()
    }

    /// Of the servers with a file, how many aren't switched off.
    pub fn servers_on(&self) -> usize {
        self.servers.iter().filter(|s| self.server_off_since(&s.name).is_none()).count()
    }

    /// Whether every server is switched off: that none has a problem then says nothing.
    pub fn all_are_paused(&self) -> bool {
        self.servers_on() == 0 && !self.all_paused().is_empty()
    }

    /// The problems that a paused server had at its last report. A client that never saw it report has none of
    /// them in its log: then they are those in the file, and since when isn't known.
    pub fn problems_when_off(&self, name: &str) -> Vec<ProblemRow> {
        let mut rows: Vec<ProblemRow> = self.silent.iter().filter(|p| p.problem.server == name).cloned().collect();
        let of_file = self.vitals.get(name).map(|v| status::content_problems(name, v)).unwrap_or_default();
        for problem in of_file {
            if rows.iter().all(|r| r.problem.identity() != problem.identity()) {
                rows.push(ProblemRow { problem, since: None });
            }
        }
        rows
    }

    /// The paused servers that had a problem at their last report, in order.
    pub fn paused_with_problems(&self) -> Vec<String> {
        self.all_paused().into_iter().filter(|name| !self.problems_when_off(name).is_empty()).collect()
    }

    /// The mark and the word for how a server is, on every screen.
    pub fn condition(&self, s: &ServerRow) -> (Mark, &'static str) {
        if self.is_unreadable(s) {
            (words::kind(ProblemKind::Unreadable), "unreadable")
        } else if self.off_since(&s.name).is_some() {
            (Mark::NotYet, "paused")
        } else {
            match self.state(s) {
                State::Fresh if self.asleep_since.is_some() => (Mark::NotYet, "was fresh"),
                state => words::state(state),
            }
        }
    }

    /// The same for a desktop, where silence is no problem.
    pub fn desktop_condition(&self, d: &DesktopRow) -> (Mark, &'static str) {
        match (d.is_reporting(self.judged_at()), &d.report.unreadable) {
            (true, Some(_)) => (words::kind(ProblemKind::Unreadable), "unreadable"),
            (true, None) if self.asleep_since.is_some() => (Mark::NotYet, "was reporting"),
            (true, None) => (Mark::Now, "reporting"),
            (false, _) => (Mark::NotYet, "last seen"),
        }
    }
}

/// These problems, each with when it appeared.
pub(super) fn problem_rows(problems: &[Problem], since: &Starts) -> Vec<ProblemRow> {
    let row = |p: &Problem| {
        let (kind, server, subject) = p.identity();
        let since = since.get(&(kind, server.to_string(), subject.to_string())).copied();
        ProblemRow { problem: p.clone(), since }
    };
    problems.iter().map(row).collect()
}

pub(super) fn vitals_by_name(fetched: &Fetched) -> BTreeMap<String, Vitals> {
    fetched.servers.iter().filter_map(|s| Some((s.name.clone(), s.vitals.clone()?))).collect()
}

/// The row that has the name `keep` now, or the first.
pub(super) fn keep_selection<'a>(keep: Option<&str>, rows: usize, name: impl Fn(usize) -> Option<&'a str>) -> usize {
    (0..rows).find(|&i| name(i) == keep).unwrap_or(0)
}

pub(super) fn server_row(c: &Cached, at: i64, problems: &[Problem]) -> ServerRow {
    // A left-out server's problems are the ones shown last time, and they name its state.
    let shown = |k: ProblemKind| problems.iter().any(|p| p.kind == k && p.server == c.name);
    // Its copy is dated in the future, and that is an open problem. A CLOCK problem alone may
    // be about the server's own clock, and that makes no row stale.
    let in_future = c.future.is_some() && shown(ProblemKind::Clock);
    let last_state = || {
        if shown(ProblemKind::Offline) {
            State::Offline
        } else if shown(ProblemKind::Stale) || in_future {
            State::Stale
        } else {
            State::Fresh
        }
    };
    let secs = |d: std::time::Duration| i64::try_from(d.as_secs()).unwrap_or(0);
    let seen = at - secs(c.age) + secs(c.ahead);
    let v = c.vitals.as_ref();
    let get = |k: &str| v.and_then(|v| v.get(k)).unwrap_or(value::UNKNOWN).to_string();
    let last_login = match get(key::LAST_LOGIN).as_str() {
        value::NONE => Login::None,
        other => match other.split_once(' ') {
            Some((user, when)) => clock::parse_utc_iso(when).map_or(Login::Unknown, |t| Login::At(user.to_string(), t)),
            None => Login::Unknown,
        },
    };
    ServerRow {
        name: c.name.clone(),
        seen,
        held: (c.left_out || in_future).then(last_state),
        left_out: c.left_out,
        unreadable: c.unreadable.clone(),
        broken: c.broken_ago.map(|ago| at - ago),
        no_vitals: v.is_none(),
        ips: get(key::IPS).split_whitespace().filter(|s| *s != value::UNKNOWN).map(str::to_string).collect(),
        uptime: get(key::UPTIME),
        last_login,
        last_upgrade: clock::parse_utc_iso(&get(key::LAST_UPGRADE)),
        updates_available: get(key::UPDATES_AVAILABLE) == "yes",
    }
}
