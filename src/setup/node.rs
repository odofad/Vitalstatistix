//! A machine that reports, which the hub does too: its role, the collector, its list of web pages.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use super::account::{Account, DESKTOPS, SERVERS};
use super::{say, Machine, DEFAULT_FILE};
use crate::cmd;
use crate::error::{Ctx, Error, ErrorKind, Result};

/// Where the collector is installed (by the package, or `scripts/install-from-git.sh`).
pub const COLLECTOR: &str = "/usr/lib/stix/collect_vitals.sh";
/// The collector's exit status when a desktop can't reach the hub (`NOT_REACHED` there). It prints
/// nothing then, since a desktop is often away from its hub.
const NOT_REACHED: i32 = 75;

/// A list that the machine's admin writes, and how the collector is asked what is wrong in it.
pub(super) struct OwnList {
    file: &'static str,
    check: &'static str,
}

/// A machine's own list of web pages (`WEB_LIST` in the collector).
pub(super) const WEB_LIST: OwnList = OwnList { file: "/etc/stix/web_addresses", check: "--check-web-list" };
/// A desktop's list of units whose failure is no problem (`UNIT_LIST` in the collector).
pub(super) const IGNORED_UNITS: OwnList = OwnList { file: "/etc/stix/ignored_units", check: "--check-ignored-units" };

/// The key of a server or a desktop.
const NODE_KEY: &str = "/etc/stix/node_key";
/// How much of a damaged settings file is shown.
const SHOWN_BYTES: u64 = 4096;
const SHOWN_LINES: usize = 20;
const SHOWN_WIDTH: usize = 100;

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
        Some("") => no_role(on).map(|()| SetUpAs::Nothing),
        Some("hub") => Ok(SetUpAs::Hub),
        Some("node") => Ok(SetUpAs::Reporter(&SERVERS, hub)),
        Some("desktop") => Ok(SetUpAs::Reporter(&DESKTOPS, hub)),
        _ => Err(Error::new(
            ErrorKind::Command,
            format!("{COLLECTOR} is of another version than stix; install both again. Nothing was changed"),
        )),
    }
}

/// The settings name no role. That is a machine which isn't set up, or one whose settings are gone and
/// may be made again. But a file that is there, on a machine with the key of a server or a desktop,
/// is a damaged one: what it was is not to be guessed.
///
/// # Errors
/// It is such a file. What it holds is shown.
fn no_role(on: &Machine) -> Result<()> {
    let there = |path: &str| on.at(path).symlink_metadata().is_ok();
    if !there(DEFAULT_FILE) || !there(NODE_KEY) {
        return Ok(());
    }
    let mut text = Vec::new();
    File::open(on.at(DEFAULT_FILE))
        .and_then(|f| f.take(SHOWN_BYTES).read_to_end(&mut text))
        .ctx(|| format!("reading {DEFAULT_FILE}"))?;
    say(&format!("{DEFAULT_FILE} holds:"));
    lines_to_show(&text).iter().for_each(|line| say(line));
    Err(Error::new(
        ErrorKind::BadInput,
        format!(
            "{DEFAULT_FILE} names no role, but this machine has {NODE_KEY}, the key of a server or a desktop; look at \
             the file and put its STIX_ROLE= line right, or move the file away and run setup again; nothing was changed"
        ),
    ))
}

/// The lines of a damaged file, so that they can be read whatever is in them.
fn lines_to_show(text: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(text);
    if text.is_empty() {
        return vec!["  (nothing)".to_string()];
    }
    let line = |l: &str| format!("  {}", l.escape_debug().take(SHOWN_WIDTH).collect::<String>());
    text.lines().take(SHOWN_LINES).map(line).collect()
}

/// Says which lines of this machine's own list are skipped, and why, or that it could not be checked.
/// No reason to stop: without them the report only says more.
pub(super) fn say_list_faults(on: &Machine, list: &OwnList) {
    match cmd::capture(&on.tool(COLLECTOR), &[list.check], None, cmd::SHORT) {
        Ok(r) if r.ok() => list_faults(list, &r.stdout).iter().for_each(|line| say(line)),
        Ok(r) => say(&not_checked(list, &r.stderr_line())),
        Err(e) => say(&not_checked(list, &e.to_string())),
    }
}

/// The warning for a list that could not be checked. The collector names the file itself.
fn not_checked(list: &OwnList, why: &str) -> String {
    match why.strip_prefix("collect_vitals: ") {
        Some(said) => format!("Warning: {said}"),
        None => format!("Warning: could not check {}: {why}", list.file),
    }
}

/// What to say for the collector's answer: one line per fault, `line 3: REASON` or `ignored: REASON`.
/// It never holds the text of a line, which could be a password in the wrong place.
fn list_faults(list: &OwnList, answer: &str) -> Vec<String> {
    let skipped = |fault: &str| if fault.starts_with("line ") { " (line skipped)" } else { "" };
    answer.lines().map(|fault| format!("{}: {fault}{}", list.file, skipped(fault))).collect()
}

pub(super) fn prove_delivery() -> Result<()> {
    let r = cmd::capture(COLLECTOR, &[], None, cmd::NETWORK)?;
    if !r.ok() {
        let why = not_delivered(r.status.code(), r.stderr_line());
        return Err(Error::new(ErrorKind::Command, format!("first delivery failed: {why}")));
    }
    say("first delivery to the hub worked; cron sends a new file every 10 minutes");
    Ok(())
}

/// Why the collector delivered nothing: `said`, or what its exit status means where it is silent.
fn not_delivered(status: Option<i32>, said: String) -> String {
    if status == Some(NOT_REACHED) {
        "the hub can't be reached; cron tries again every 10 minutes".to_string()
    } else {
        said
    }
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
    fn a_damaged_file_can_be_read() {
        assert_eq!(lines_to_show(b""), ["  (nothing)"]);
        assert_eq!(
            lines_to_show(b"\0STIX_ROLE=node\n\nA=\x1b[2J\xff\r\n"),
            ["  \\0STIX_ROLE=node", "  ", "  A=\\u{1b}[2J\u{fffd}"]
        );
        assert_eq!(lines_to_show("x".repeat(5000).as_bytes())[0].len(), 2 + SHOWN_WIDTH);
        assert_eq!(lines_to_show("x\n".repeat(100).as_bytes()).len(), SHOWN_LINES);
    }

    #[test]
    fn faults_of_a_list_name_its_file() {
        assert!(list_faults(&WEB_LIST, "").is_empty());
        assert_eq!(
            list_faults(&WEB_LIST, "line 2: no name\nignored: not owned by root; entries that it hides may show\n"),
            [
                "/etc/stix/web_addresses: line 2: no name (line skipped)",
                "/etc/stix/web_addresses: ignored: not owned by root; entries that it hides may show"
            ]
        );
        assert_eq!(
            list_faults(&IGNORED_UNITS, "line 1: not a unit name\n"),
            ["/etc/stix/ignored_units: line 1: not a unit name (line skipped)"]
        );
        let late = not_checked(&WEB_LIST, "collect_vitals: could not check /etc/stix/web_addresses in time");
        assert_eq!(late, "Warning: could not check /etc/stix/web_addresses in time");
        assert_eq!(not_checked(&WEB_LIST, "x"), "Warning: could not check /etc/stix/web_addresses: x");
    }

    #[test]
    fn the_collector_and_setup_agree() {
        let collector = include_str!("../../scripts/collect_vitals.sh");
        assert!(collector.contains(&format!("\nreadonly NOT_REACHED={NOT_REACHED}\n")));
        for list in [WEB_LIST, IGNORED_UNITS] {
            assert!(collector.contains(&format!(":-{}}}\"\n", list.file)), "{}", list.file);
            assert!(collector.contains(&format!("\n    {}) check_list ", list.check)), "{}", list.check);
        }
        assert!(not_delivered(Some(NOT_REACHED), String::new()).starts_with("the hub can't be reached"));
        assert_eq!(not_delivered(Some(1), "key refused".into()), "key refused");
    }
}
