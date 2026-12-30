//! The About page, as Magvault's: the version and the commit it is built from, copyright
//! and licence, where to find more, and the third-party software with its licences.
//! `stix about` prints all of it under a logo; the dashboard's About (F1, then `a`) shows
//! the same without the logo, which the splash has, and with the crates counted by licence.

use crate::clock::{self, Local};

/// The logo of `stix about`: a pulse line, a vital sign. Plain ASCII so it shows in any terminal.
const LOGO: [&str; 6] = [
    r"                      /\",
    r"                     /  \          /\",
    r"   _________________/    \        /  \    ____________________",
    r"                          \      /    \  /",
    r"                           \    /      \/",
    r"                            \__/",
];

/// Under the logo.
pub const NAME: &str = "   V I T A L S T A T I S T I X";
pub const TAGLINE: &str = "exception-only server monitor";
pub const COMPANY: &str = "Painted Dog TV (Pty) Ltd";

/// The crates stix is built from (`share/third-party.txt`, written by
/// `tests/third-party.sh` from Cargo.lock).
const THIRD_PARTY: &str = include_str!("../share/third-party.txt");

/// Software stix runs but does not contain, with its licence.
const TOOLS: [(&str, &str); 8] = [
    ("OpenSSH (scp, ssh, sshd)", "BSD"),
    ("systemd (journalctl, systemctl)", "LGPL-2.1+"),
    ("util-linux (flock, runuser, last)", "GPL-2.0"),
    ("GNU coreutils (timeout, install)", "GPL-3.0"),
    ("iputils (ping)", "GPL-2.0+ and BSD"),
    ("smartmontools (smartctl)", "GPL-2.0"),
    ("OpenZFS (zpool)", "CDDL-1.0"),
    ("fail2ban (fail2ban-client)", "GPL-2.0"),
];

/// The commit this program is built from, and its date (build.rs). Tests use fixed
/// values, so drawings such as the mockups never depend on how the build was made.
#[cfg(not(test))]
const COMMIT: &str = env!("STIX_COMMIT");
#[cfg(not(test))]
const COMMIT_DATE: &str = env!("STIX_COMMIT_DATE");
#[cfg(test)]
const COMMIT: &str = "abc1234";
#[cfg(test)]
const COMMIT_DATE: &str = "2026-12-19";

/// `0.1.0 (4a9d61a)`: the version and the commit it is built from.
pub fn version() -> String {
    format!("{} ({COMMIT})", env!("CARGO_PKG_VERSION"))
}

/// One crate of the third-party list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crate {
    pub name: String,
    pub version: String,
    pub licence: String,
}

/// The crates in `share/third-party.txt`.
pub fn crates() -> Vec<Crate> {
    THIRD_PARTY
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("format:") && !l.trim().is_empty())
        .filter_map(|l| {
            let mut w = l.splitn(3, ' ');
            Some(Crate { name: w.next()?.into(), version: w.next()?.into(), licence: w.next()?.into() })
        })
        .collect()
}

/// The top of the page: the name, and who, what and which licence.
fn head(commit_date: &str) -> Vec<String> {
    let mut l = vec![format!("{NAME}      {TAGLINE}"), String::new()];
    l.push(format!("Version    {}, built from commit {COMMIT} of {commit_date}", env!("CARGO_PKG_VERSION")));
    l.push(format!("Copyright  © 2026 {COMPANY}"));
    l.push("Licence    Apache License 2.0, the LICENSE file in the source".into());
    l.push("Source     https://github.com/odofad/Vitalstatistix".into());
    l
}

/// The tools stix runs; `per_line` tools to a line.
fn tools(per_line: usize) -> Vec<String> {
    let mut l = vec!["Runs, not included (each only where it is installed):".into()];
    l.extend(TOOLS.chunks(per_line).map(|row| {
        let cells: Vec<String> = row.iter().map(|(t, lic)| format!("{t:<36}{lic:<18}")).collect();
        format!("  {}", cells.join("")).trim_end().to_string()
    }));
    l
}

/// `stix about`: everything, every crate on its own line.
pub fn full() -> Vec<String> {
    let crates = crates();
    let mut l: Vec<String> = LOGO.iter().map(|s| (*s).to_string()).collect();
    l.push(String::new());
    l.extend(head(COMMIT_DATE));
    l.push(String::new());
    l.push(format!("Built from {} Rust crates, each under its own licence:", crates.len()));
    let w = crates.iter().map(|c| c.name.len() + c.version.len() + 1).max().unwrap_or(0) + 2;
    l.extend(crates.iter().map(|c| format!("  {:<w$}{}", format!("{} {}", c.name, c.version), c.licence)));
    l.push(String::new());
    l.extend(tools(1));
    l
}

/// The dashboard's About: as [`full`] without the logo, with the crates counted by licence and
/// the date as on every screen.
pub fn short() -> Vec<String> {
    let crates = crates();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for c in &crates {
        let lic = same_licence(&c.licence);
        match counts.iter_mut().find(|(l, _)| *l == lic) {
            Some((_, n)) => *n += 1,
            None => counts.push((lic, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let date = clock::parse_utc_iso(&format!("{COMMIT_DATE}T00:00:00Z")).map(|t| Local { offset: 0 }.day(t));
    let mut l = head(date.as_deref().unwrap_or(COMMIT_DATE));
    l.push(String::new());
    l.push(format!("Built from {} Rust crates (every one by name: stix about):", crates.len()));
    l.extend(counts.iter().take(3).map(|(lic, n)| format!("  {n:>3}  {lic}")));
    let rest: usize = counts.iter().skip(3).map(|(_, n)| n).sum();
    if rest > 0 {
        l.push(format!("  {rest:>3}  under other open licences"));
    }
    l.push(String::new());
    l.extend(tools(2));
    l
}

/// A licence expression with its choices in one order, so `MIT/Apache-2.0` and
/// `Apache-2.0 OR MIT` count as one licence.
fn same_licence(expr: &str) -> String {
    let mut choices: Vec<&str> = expr.split(" OR ").flat_map(|c| c.split('/')).map(str::trim).collect();
    choices.sort_unstable();
    choices.dedup();
    choices.join(" OR ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_licence_counts_once_however_its_choices_are_written() {
        assert_eq!(same_licence("MIT/Apache-2.0"), "Apache-2.0 OR MIT");
        assert_eq!(same_licence("MIT OR Apache-2.0"), same_licence("Apache-2.0 OR MIT"));
        assert_eq!(same_licence("MIT"), "MIT");
    }

    #[test]
    fn the_page_names_the_build_the_licence_and_every_crate() {
        let full = full().join("\n");
        assert!(full.contains("V I T A L S T A T I S T I X"));
        assert!(full.contains(&format!("Version    {}", env!("CARGO_PKG_VERSION"))));
        assert!(version().starts_with(&format!("{} (", env!("CARGO_PKG_VERSION"))), "stix --version");
        assert!(full.contains("Apache License 2.0"));
        let crates = crates();
        assert!(crates.iter().any(|c| c.name == "ratatui"), "ratatui is in share/third-party.txt");
        for c in &crates {
            assert!(full.contains(&format!("{} {}", c.name, c.version)), "{}", c.name);
        }
        assert!(full.contains("\nCopyright  "), "stix about stays at the left edge");
        let short = short().join("\n");
        assert!(full.contains("commit abc1234 of 2026-12-19\n") && short.contains("commit abc1234 of 19 Dec 2026\n"));
        assert!(!full.contains("Family") && !short.contains("Family"));
        assert!(short.contains(&format!("Built from {} Rust crates", crates.len())));
        assert!(short.contains("OpenSSH (scp, ssh, sshd)"));
        assert!(LOGO.iter().all(|l| l.is_ascii() && l.len() <= 80));
    }
}
