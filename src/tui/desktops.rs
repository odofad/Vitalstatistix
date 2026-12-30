//! The state of the desktops' page: what the last check found on that side, and where the selection
//! is. It is there only when this client reads the desktops. No drawing and no I/O, like `app`.

use std::collections::{BTreeMap, BTreeSet};

use super::app::{keep_selection, problem_rows, server_row, vitals_by_name, Pane, ProblemRow, ServerRow};
use crate::clock;
use crate::desktops::{Desktops, Quiet, Seen, LONG_AGO};
use crate::fetch::HubError;
use crate::status::{ProblemKind, FRESH_UNDER};
use crate::vitals::Vitals;

/// One desktop with a file on the hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopRow {
    /// What its report says.
    pub report: ServerRow,
    /// When it was last heard from, in epoch seconds by this client's clock.
    pub heard: i64,
}

#[derive(Debug, Clone)]
pub struct DesktopsPage {
    /// Those with a file on the hub, the last heard from first.
    pub rows: Vec<DesktopRow>,
    /// The expected ones that never reported, by name: a row each, after `rows`.
    pub never: Vec<String>,
    /// The problems of those that report.
    pub problems: Vec<ProblemRow>,
    /// The open problems of the others, which are not listed.
    pub silent: Vec<ProblemRow>,
    /// Every desktop's last good file.
    pub vitals: BTreeMap<String, Vitals>,
    /// The hub's reason, while the desktops can't be read.
    pub hub_error: Option<HubError>,
    /// Why the last check has no answer about them, when the reason is on this computer.
    pub error: Option<String>,
    /// What is wrong with the problem log, by a check that did its work.
    pub log_error: Option<String>,
    /// Whether any check has had an answer.
    pub answered: bool,
    pub focus: Pane,
    pub prob_sel: usize,
    pub row_sel: usize,
}

impl Default for DesktopsPage {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            never: Vec::new(),
            problems: Vec::new(),
            silent: Vec::new(),
            vitals: BTreeMap::new(),
            hub_error: None,
            error: None,
            log_error: None,
            answered: false,
            focus: Pane::Problems,
            prob_sel: 0,
            row_sel: 0,
        }
    }
}

impl DesktopRow {
    /// Whether it was heard from within the last 15 minutes.
    pub fn is_reporting(&self, now: i64) -> bool {
        self.silent_for(now) < FRESH_UNDER.as_secs()
    }

    /// The days that it hasn't been seen, once they are many.
    pub fn days_away(&self, now: i64) -> Option<u64> {
        let secs = self.silent_for(now);
        (secs >= LONG_AGO.as_secs()).then_some(secs / (24 * 3600))
    }

    fn silent_for(&self, now: i64) -> u64 {
        u64::try_from(now - self.heard).unwrap_or(0)
    }
}

impl DesktopsPage {
    /// Takes in what a check found. The selection stays on the same desktop if it is still there.
    pub fn set(&mut self, d: &Desktops) {
        let at = clock::epoch(d.at);
        let keep = self.row_name(self.row_sel).map(str::to_string);
        self.problems = problem_rows(&d.problems, &d.since);
        self.silent = problem_rows(&d.silent, &d.since);
        let heard = |name: &str| {
            d.rows.iter().find(|r| r.name == name).and_then(|r| match r.seen {
                Seen::Reporting(then) | Seen::Last(then) => Some(then),
                Seen::Never => None,
            })
        };
        let row = |c| {
            let report = server_row(c, at, &d.problems);
            DesktopRow { heard: heard(&report.name).unwrap_or(report.seen), report }
        };
        self.rows = d.fetched.servers.iter().map(row).collect();
        self.rows.sort_by(|a, b| b.heard.cmp(&a.heard).then_with(|| a.report.name.cmp(&b.report.name)));
        self.never = d.rows.iter().filter(|r| r.seen == Seen::Never).map(|r| r.name.clone()).collect();
        self.vitals = vitals_by_name(&d.fetched);
        self.hub_error = d.fetched.hub_error.clone();
        self.error = None;
        self.log_error = d.log_error.as_ref().map(ToString::to_string);
        self.answered = true;
        self.row_sel = keep_selection(keep.as_deref(), self.row_count(), |i| self.row_name(i));
        self.prob_sel = self.prob_sel.min(self.problems.len().saturating_sub(1));
    }

    /// Between two checks a desktop can go silent too. Its problems are then no longer listed.
    pub fn at(&mut self, now: i64) {
        let gone: BTreeSet<&str> =
            self.rows.iter().filter(|r| !r.is_reporting(now)).map(|r| r.report.name.as_str()).collect();
        let silent = |p: &ProblemRow| p.problem.kind != ProblemKind::Hub && gone.contains(p.problem.server.as_str());
        if self.problems.iter().any(silent) {
            let (went, stay) = std::mem::take(&mut self.problems).into_iter().partition(silent);
            self.problems = stay;
            self.silent.extend::<Vec<_>>(went);
            self.prob_sel = self.prob_sel.min(self.problems.len().saturating_sub(1));
        }
    }

    /// How many are reporting.
    pub fn reporting(&self, now: i64) -> usize {
        self.rows.iter().filter(|r| r.is_reporting(now)).count()
    }

    /// Whether, and why, none of them is.
    pub fn quiet(&self, now: i64) -> Option<Quiet> {
        Quiet::of(self.rows.len(), self.reporting(now))
    }

    pub fn row(&self, name: &str) -> Option<&DesktopRow> {
        self.rows.iter().find(|r| r.report.name == name)
    }

    /// The name in row `i` of the list.
    pub fn row_name(&self, i: usize) -> Option<&str> {
        let names = self.rows.iter().map(|r| r.report.name.as_str());
        names.chain(self.never.iter().map(String::as_str)).nth(i)
    }

    pub fn row_count(&self) -> usize {
        self.rows.len() + self.never.len()
    }

    /// How many problems this one had when it was last seen.
    pub fn open_of(&self, name: &str) -> usize {
        self.silent.iter().filter(|p| p.problem.server == name).count()
    }

    /// The desktops that had a problem when they were last seen, by name.
    pub fn silent_with_problems(&self) -> BTreeSet<&str> {
        self.silent.iter().map(|p| p.problem.server.as_str()).collect()
    }
}
