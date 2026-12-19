//! One check: fetch from the hub, judge, record changes in the problem log.
//!
//! `stix status` and the dashboard both use this, so they always agree
//! (docs/PLAN.md, "How problems combine").

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::error::{Error, ErrorKind, Result};
use crate::fetch::{self, Config, Fetched, Paths};
use crate::problemlog::{self, Key};
use crate::status::{self, Problem};

/// The result of one check.
#[derive(Debug, Clone)]
pub struct Check {
    pub fetched: Fetched,
    pub problems: Vec<Problem>,
    /// When each open problem appeared (UTC ISO), from the problem log.
    pub since: BTreeMap<Key, String>,
    /// When the check ran.
    pub at: SystemTime,
}

/// The client's paths for this user, from `HOME` and the XDG variables.
///
/// # Errors
/// [`ErrorKind::Io`] when `HOME` is not set.
pub fn paths_from_env() -> Result<Paths> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    let home = home.ok_or_else(|| Error::new(ErrorKind::Io, "HOME is not set"))?;
    let xdg = |var: &str| std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from);
    Ok(Paths::under(&home, xdg("XDG_STATE_HOME"), xdg("XDG_CACHE_HOME")))
}

/// Fetches, judges and records.
///
/// # Errors
/// Local file problems; an unreachable hub is a HUB problem, not an error.
pub fn run(cfg: &Config, paths: &Paths) -> Result<Check> {
    let now = SystemTime::now();
    let fetched = fetch::refresh(cfg, paths, now)?;
    let views: Vec<status::ServerView<'_>> = fetched
        .servers
        .iter()
        .map(|c| status::ServerView {
            name: &c.name,
            vitals: c.vitals.as_ref(),
            age: c.age,
            unreadable: c.unreadable.as_deref(),
        })
        .collect();
    let hub = status::HubView { address: &cfg.hub, error: fetched.hub_error.as_deref() };
    let mut problems = status::judge(hub, &views);
    if fetched.hub_error.is_some() {
        problems = status::with_last_shown(problems, problemlog::last_shown(&paths.log));
    }
    problemlog::record(&paths.log, &problems, now)?;
    let since = problemlog::open_since(&paths.log);
    Ok(Check { fetched, problems, since, at: now })
}
