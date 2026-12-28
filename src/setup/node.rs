//! A machine that reports, which the hub does too: its role, the collector, its list of web pages.

use std::path::Path;

use super::account::{Account, DESKTOPS, SERVERS};
use super::{say, Machine, DEFAULT_FILE};
use crate::cmd;
use crate::error::{Error, ErrorKind, Result};

/// Where the collector is installed (by the package, or `scripts/install-from-git.sh`).
pub const COLLECTOR: &str = "/usr/lib/stix/collect_vitals.sh";
/// A machine's own list of web pages (`WEB_LIST` in the collector).
const WEB_LIST: &str = "/etc/stix/web_addresses";

/// What this machine is set up as.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SetUpAs {
    Nothing,
    Hub,
    /// A server or a desktop, and the hub that it reports to.
    Reporter(&'static Account, String),
}

/// What /etc/default/stix makes of this machine. The collector reads it, so that setup and the report
/// always see the same.
///
/// # Errors
/// The collector isn't installed, or the file can't be read in one way: that is never taken for a
/// machine that isn't set up, and nothing may be changed then.
pub(super) fn set_up_as(on: &Machine) -> Result<SetUpAs> {
    let collector = on.tool(COLLECTOR);
    if !Path::new(&collector).exists() {
        return Err(not_installed());
    }
    let r = cmd::capture(&collector, &["--settings"], None, cmd::SHORT)?;
    if !r.ok() {
        let why = r.stderr_line();
        let why = why.strip_prefix("collect_vitals: ").unwrap_or(&why);
        return Err(Error::new(ErrorKind::BadInput, format!("{why}; nothing was changed")));
    }
    if let Some(roles) = r.stdout.lines().find_map(|l| l.strip_prefix("roles=")) {
        let roles = if roles == "2" { "two" } else { roles };
        say(&format!("Warning: {roles} STIX_ROLE lines in {DEFAULT_FILE}; the last is used"));
    }
    let of = |key: &str| r.stdout.lines().find_map(|l| l.strip_prefix(key));
    let hub = of("hub=").filter(|h| !h.is_empty()).unwrap_or("its hub").to_string();
    match of("role=") {
        Some("") => Ok(SetUpAs::Nothing),
        Some("hub") => Ok(SetUpAs::Hub),
        Some("node") => Ok(SetUpAs::Reporter(&SERVERS, hub)),
        Some("desktop") => Ok(SetUpAs::Reporter(&DESKTOPS, hub)),
        _ => Err(Error::new(
            ErrorKind::Command,
            format!("{COLLECTOR} is of another version than stix; install both again. Nothing was changed"),
        )),
    }
}

/// Says which lines of this machine's own list of web pages are skipped, and why. No reason to stop:
/// that list is a directory, so a check that fails says nothing either.
pub(super) fn say_web_list_faults(on: &Machine) {
    if let Ok(r) = cmd::capture(&on.tool(COLLECTOR), &["--check-web-list"], None, cmd::SHORT) {
        web_list_faults(&r.stdout).iter().for_each(|line| say(line));
    }
}

/// What to say for the collector's answer: one line per fault, `line 3: REASON` or `ignored: REASON`.
/// It never holds the text of a line, which could be a password in the wrong place.
fn web_list_faults(answer: &str) -> Vec<String> {
    let skipped = |fault: &str| if fault.starts_with("line ") { " (line skipped)" } else { "" };
    answer.lines().map(|fault| format!("{WEB_LIST}: {fault}{}", skipped(fault))).collect()
}

pub(super) fn prove_delivery() -> Result<()> {
    let r = cmd::capture(COLLECTOR, &[], None, cmd::NETWORK)?;
    if !r.ok() {
        return Err(Error::new(ErrorKind::Command, format!("first delivery failed: {}", r.stderr_line())));
    }
    say("first delivery to the hub worked; cron sends a new file every 10 minutes");
    Ok(())
}

/// `/etc/default/stix` for a machine that reports: the role `node` or `desktop`.
pub(super) fn render_default(role: &str, hub: &str) -> String {
    format!("STIX_ROLE={role}\nSTIX_HUB_HOST={hub}\n")
}

pub(super) fn run_collector_once(on: &Machine) -> Result<()> {
    let collector = on.tool(COLLECTOR);
    if !Path::new(&collector).exists() {
        return Err(not_installed());
    }
    let r = cmd::capture(&collector, &[], None, cmd::NETWORK)?;
    if r.ok() {
        Ok(())
    } else {
        Err(Error::new(ErrorKind::Command, format!("collector run failed: {}", r.stderr_line())))
    }
}

pub(super) fn not_installed() -> Error {
    Error::new(
        ErrorKind::Command,
        format!("{COLLECTOR} is missing; install the stix package first (or scripts/install-from-git.sh)"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faults_of_the_web_list_name_the_file() {
        assert!(web_list_faults("").is_empty());
        assert_eq!(
            web_list_faults("line 2: no name\nignored: not owned by root; entries that it hides may show\n"),
            [
                "/etc/stix/web_addresses: line 2: no name (line skipped)",
                "/etc/stix/web_addresses: ignored: not owned by root; entries that it hides may show"
            ]
        );
    }
}
