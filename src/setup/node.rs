//! A machine that reports, which the hub does too: its role, the collector, its list of web pages.

use std::fs;
use std::io;
use std::path::Path;

use super::{say, Machine};
use crate::cmd;
use crate::error::{Ctx, Error, ErrorKind, Result};

/// Where the collector is installed (by the package, or `scripts/install-from-git.sh`).
pub const COLLECTOR: &str = "/usr/lib/stix/collect_vitals.sh";
/// A machine's own list of web pages (`WEB_LIST` in the collector).
const WEB_LIST: &str = "/etc/stix/web_addresses";

/// The hub a node reports to, when `default_file` says this machine is a node.
///
/// # Errors
/// The file exists but can't be read.
pub(super) fn node_of(default_file: &Path) -> Result<Option<String>> {
    let text = match fs::read_to_string(default_file) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Error::from(e)).ctx(|| format!("reading {}", default_file.display())),
    };
    if !text.lines().any(|l| l.trim() == "STIX_ROLE=node") {
        return Ok(None);
    }
    let hub = text.lines().find_map(|l| l.trim().strip_prefix("STIX_HUB_HOST=")).unwrap_or("its hub");
    Ok(Some(hub.to_string()))
}

/// Is this machine a hub? Its role says so, or the hub's sshd lock-down is here.
pub(super) fn is_hub(default_file: &Path, sshd_conf: &Path) -> bool {
    let role_hub = fs::read_to_string(default_file).is_ok_and(|t| t.lines().any(|l| l.trim() == "STIX_ROLE=hub"));
    role_hub || sshd_conf.exists()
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

/// `/etc/default/stix` for a node.
pub(super) fn render_node_default(hub: &str) -> String {
    format!("STIX_ROLE=node\nSTIX_HUB_HOST={hub}\n")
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
    use std::env;

    #[test]
    fn faults_of_the_web_list_name_the_file() {
        assert!(web_list_faults("").is_empty());
        assert_eq!(
            web_list_faults("line 2: no name\nignored: not owned by root\n"),
            [
                "/etc/stix/web_addresses: line 2: no name (line skipped)",
                "/etc/stix/web_addresses: ignored: not owned by root"
            ]
        );
    }

    #[test]
    fn a_hub_is_recognised_by_its_role_or_its_sshd_block() {
        let dir = env::temp_dir().join(format!("stix-is-hub-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (def, conf) = (dir.join("stix"), dir.join("stix.conf"));
        assert!(!is_hub(&def, &conf), "nothing set up");
        fs::write(&def, "STIX_ROLE=node\nSTIX_HUB_HOST=10.77.0.1\n").unwrap();
        assert!(!is_hub(&def, &conf));
        fs::write(&def, "STIX_ROLE=hub\n").unwrap();
        assert!(is_hub(&def, &conf));
        fs::write(&def, "").unwrap();
        fs::write(&conf, "Match User vitals\n").unwrap();
        assert!(is_hub(&def, &conf), "the lock-down alone is enough");
        assert_eq!(node_of(&def).unwrap(), None);
        fs::write(&def, "STIX_ROLE=node\nSTIX_HUB_HOST=10.77.0.1\n").unwrap();
        assert_eq!(node_of(&def).unwrap().as_deref(), Some("10.77.0.1"), "setup hub refuses on a node (A-M4)");
        fs::remove_dir_all(&dir).unwrap();
    }
}
