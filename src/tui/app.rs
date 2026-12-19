//! The dashboard's state: the last check, turned into the rows the panes show,
//! and where the focus and selection are. No drawing and no I/O here.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::check::Check;
use crate::clock::{self, Local};
use crate::fetch::Cached;
use crate::status::{self, Problem, ProblemKind, State};
use crate::vitals::{key, value};

/// Which pane has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Problems,
    Servers,
}

/// What the run loop should do after a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    Refresh,
}

/// One server in the Servers pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRow {
    pub name: String,
    /// When the server's file was written (epoch seconds), so its age ticks between fetches.
    pub seen: i64,
    /// Why its newest files could not be read, when that is so.
    pub unreadable: Option<String>,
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
    /// When it appeared (epoch seconds), from the problem log.
    pub since: Option<i64>,
}

/// The dashboard.
#[derive(Debug, Clone)]
pub struct App {
    /// The hub's address from the config.
    pub hub: String,
    pub local: Local,
    /// The time to draw with (epoch seconds); the run loop sets it every frame.
    pub now: i64,
    pub problems: Vec<ProblemRow>,
    pub servers: Vec<ServerRow>,
    /// The hub's reason, while it can't be reached.
    pub hub_error: Option<String>,
    /// When the last check ran; `None` before the first one finishes.
    pub checked: Option<i64>,
    pub refreshing: bool,
    /// A local error from the last check (the cache or log could not be used).
    pub error: Option<String>,
    pub focus: Pane,
    pub prob_sel: usize,
    pub srv_sel: usize,
}

impl App {
    pub fn new(hub: &str, local: Local, now: i64) -> Self {
        Self {
            hub: hub.to_string(),
            local,
            now,
            problems: Vec::new(),
            servers: Vec::new(),
            hub_error: None,
            checked: None,
            refreshing: false,
            error: None,
            focus: Pane::Problems,
            prob_sel: 0,
            srv_sel: 0,
        }
    }

    /// Takes in a finished check. The selection stays on the same server if it is still there.
    pub fn set_check(&mut self, c: &Check) {
        let at = clock::epoch(c.at);
        let keep = self.servers.get(self.srv_sel).map(|s| s.name.clone());
        self.problems = c
            .problems
            .iter()
            .map(|p| {
                let (kind, server, subject) = p.identity();
                let since =
                    c.since.get(&(kind, server.to_string(), subject.to_string())).and_then(|s| clock::parse_utc_iso(s));
                ProblemRow { problem: p.clone(), since }
            })
            .collect();
        self.servers = c.fetched.servers.iter().map(|s| server_row(s, at)).collect();
        self.servers.sort_by(|a, b| b.seen.cmp(&a.seen).then_with(|| a.name.cmp(&b.name)));
        self.hub_error = c.fetched.hub_error.clone();
        self.checked = Some(at);
        self.error = None;
        self.srv_sel = keep.and_then(|n| self.servers.iter().position(|s| s.name == n)).unwrap_or(0);
        self.prob_sel = self.prob_sel.min(self.problems.len().saturating_sub(1));
    }

    /// The server whose file is the hub's own: it lists the hub's address among its
    /// IPs, or has the hub's name.
    pub fn hub_server(&self) -> Option<&ServerRow> {
        let short = self.hub.split('.').next().unwrap_or_default();
        self.servers.iter().find(|s| s.ips.contains(&self.hub) || s.name == self.hub || s.name == short)
    }

    /// The problems on the hub machine itself (not HUB, which is shown on its own).
    pub fn hub_problems(&self) -> Vec<&Problem> {
        let Some(h) = self.hub_server() else { return Vec::new() };
        self.problems.iter().map(|r| &r.problem).filter(|p| p.kind != ProblemKind::Hub && p.server == h.name).collect()
    }

    /// The state a server is in now, from its age.
    pub fn state(&self, s: &ServerRow) -> State {
        let age = u64::try_from(self.now - s.seen).unwrap_or(0);
        status::state_for_age(std::time::Duration::from_secs(age))
    }

    /// Handles one key press on the dashboard.
    pub fn on_key(&mut self, k: KeyEvent) -> Option<Action> {
        match k.code {
            KeyCode::Char('q') => Some(Action::Quit),
            KeyCode::Char('r') => Some(Action::Refresh),
            KeyCode::Tab | KeyCode::Left | KeyCode::Right | KeyCode::BackTab => {
                self.focus = if self.focus == Pane::Problems { Pane::Servers } else { Pane::Problems };
                None
            }
            KeyCode::Up => {
                let s = self.sel_mut();
                *s = s.saturating_sub(1);
                None
            }
            KeyCode::Down => {
                let len = if self.focus == Pane::Problems { self.problems.len() } else { self.servers.len() };
                let s = self.sel_mut();
                *s = (*s + 1).min(len.saturating_sub(1));
                None
            }
            KeyCode::Home => {
                *self.sel_mut() = 0;
                None
            }
            _ => None,
        }
    }

    fn sel_mut(&mut self) -> &mut usize {
        match self.focus {
            Pane::Problems => &mut self.prob_sel,
            Pane::Servers => &mut self.srv_sel,
        }
    }
}

/// The word for a state, as the Servers pane shows it.
pub fn state_word(s: State) -> &'static str {
    match s {
        State::Fresh => "fresh",
        State::Stale => "stale",
        State::Offline => "offline",
    }
}

fn server_row(c: &Cached, at: i64) -> ServerRow {
    let seen = at - i64::try_from(c.age.as_secs()).unwrap_or(0);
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
        unreadable: c.unreadable.clone(),
        no_vitals: v.is_none(),
        ips: get(key::IPS).split_whitespace().filter(|s| *s != value::UNKNOWN).map(str::to_string).collect(),
        uptime: get(key::UPTIME),
        last_login,
        last_upgrade: clock::parse_utc_iso(&get(key::LAST_UPGRADE)),
        updates_available: get(key::UPDATES_AVAILABLE) == "yes",
    }
}
