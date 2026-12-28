//! Whether the hub's SSH server lets its two accounts in, by the settings that it goes by.
//!
//! `sshd -t` says only that the settings can be read. Another line of the admin's can still keep an
//! account out, or come before stix's own. This asks sshd what holds for each account
//! (`sshd -T -C user=...`); it changes nothing.

use std::fs;

use super::account::{Account, SERVERS};
use super::hub::{SSHD, SSHD_CONF_TEXT};
use super::{Machine, SSHD_CONF};
use crate::cmd;
use crate::error::Result;

const SSHD_CONFIG: &str = "/etc/ssh/sshd_config";

/// Whether an account can log in, with what to tell the admin when not.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Login {
    Works,
    ShutOut(String),
    /// sshd gave no answer.
    Unknown(String),
}

/// Whether `account` can log in on this hub, which is called `hub`.
///
/// # Errors
/// A tool that can't be run.
pub(super) fn login_of(on: &Machine, account: &Account, hub: &str) -> Result<Login> {
    let addr = own_address(on, hub);
    // All that a Match line can ask for: sshd stops at one that it can't answer.
    let who = format!("user={},host={addr},addr={addr},laddr={addr},lport=22", account.user);
    let asked = cmd::capture(&on.tool(SSHD), &["-T", "-C", &who], None, cmd::SHORT)?;
    if !asked.ok() {
        return Ok(Login::Unknown(format!(
            "sshd did not say whether it lets {} log in: {}; look into that, and run setup again",
            account.user,
            asked.stderr_line()
        )));
    }
    let groups = cmd::capture(&on.tool("id"), &["-Gn", account.user], None, cmd::SHORT)?.stdout;
    let groups: Vec<&str> = groups.split_whitespace().collect();
    let why = Settings(&asked.stdout).against(account, &groups);
    Ok(why.map_or(Login::Works, |why| Login::ShutOut(why.says(account, includes_ours(on)))))
}

/// The address from which a machine would most likely come: one of the hub's own, WireGuard first, as
/// in its report. Only a Match line that asks for an address makes a difference by it.
fn own_address(on: &Machine, hub: &str) -> String {
    let report = fs::read_to_string(on.at(&format!("{}/{hub}.vitals", SERVERS.files))).unwrap_or_default();
    let ips = report.lines().find_map(|l| l.strip_prefix("ips=")).unwrap_or_default();
    let first = ips.split_whitespace().next().filter(|ip| ip.parse::<std::net::IpAddr>().is_ok());
    first.unwrap_or("127.0.0.1").to_string()
}

/// Whether sshd's main file has the line that reads the folder of stix's own; true when that can't be
/// told.
fn includes_ours(on: &Machine) -> bool {
    let Ok(text) = fs::read_to_string(on.at(SSHD_CONFIG)) else { return true };
    text.lines().any(|line| {
        let line = line.trim_start();
        line.get(..7).is_some_and(|word| word.eq_ignore_ascii_case("include"))
            && (line.contains("sshd_config.d/") || line.contains(SSHD_CONF))
    })
}

/// Why an account can't log in.
#[derive(Debug, PartialEq, Eq)]
enum Why {
    /// One of stix's own lines doesn't hold: its name, what holds in its place.
    NotOurs(String, String),
    /// A setting that keeps every key out: its name, its value.
    NoKeys(&'static str, String),
    NotAllowed,
    GroupNotAllowed,
    /// `DenyUsers` or `DenyGroups`.
    Denied(&'static str),
}

impl Why {
    fn says(&self, account: &Account, included: bool) -> String {
        let user = account.user;
        let shut = format!("the hub's ssh settings do not let {user} log in");
        let again = "reload ssh, and run setup again";
        match self {
            Why::NotOurs(..) if !included => format!(
                "sshd does not read {SSHD_CONF}, so {user} can't log in as it should: {SSHD_CONFIG} has no line \
                 `Include /etc/ssh/sshd_config.d/*.conf`; add it at the top, {again}"
            ),
            Why::NotOurs(name, there) => format!(
                "another ssh setting comes before stix's own for {user}: {name} is {there}; \
                 take {user} out of it, {again}"
            ),
            Why::NoKeys(name, value) => {
                format!("{shut} ({name} is {value}); let it use a key there, {again}")
            }
            Why::NotAllowed => format!("{shut} (AllowUsers or a similar line); add the account there, {again}"),
            Why::GroupNotAllowed => format!("{shut} (AllowGroups); add its group {user} there, {again}"),
            Why::Denied(name) => format!("{shut} ({name}); take it out there, {again}"),
        }
    }
}

/// What `sshd -T` prints: one setting a line, its name in lower case. One with several values has a
/// line for each.
struct Settings<'a>(&'a str);

impl<'a> Settings<'a> {
    fn lines(&self, name: &str) -> impl Iterator<Item = &'a str> + use<'a, '_> {
        let name = name.to_ascii_lowercase();
        self.0.lines().filter_map(move |l| l.split_once(' ').filter(|(n, _)| *n == name).map(|(_, value)| value.trim()))
    }

    fn words(&self, name: &str) -> Vec<&'a str> {
        self.lines(name).flat_map(str::split_whitespace).collect()
    }

    /// The first thing in the way of `account`, which is in these groups. In sshd's own order.
    fn against(&self, account: &Account, groups: &[&str]) -> Option<Why> {
        for (name, value) in ours(account) {
            let there = self.lines(name).next().unwrap_or("not set");
            if there != value {
                return Some(Why::NotOurs(name.to_string(), there.to_string()));
            }
        }
        if self.words("pubkeyauthentication") == ["no"] {
            return Some(Why::NoKeys("PubkeyAuthentication", "no".to_string()));
        }
        let methods = self.words("authenticationmethods");
        if !methods.is_empty() && !methods.iter().any(|m| matches!(*m, "any" | "publickey")) {
            return Some(Why::NoKeys("AuthenticationMethods", methods.join(" ")));
        }
        let user = account.user;
        if self.words("denyusers").iter().any(|p| names_user(p, user, Host::Any)) {
            return Some(Why::Denied("DenyUsers"));
        }
        let allowed = self.words("allowusers");
        if !allowed.is_empty() && !allowed.iter().any(|p| names_user(p, user, Host::Some)) {
            return Some(Why::NotAllowed);
        }
        if names_group(&self.words("denygroups"), groups) {
            return Some(Why::Denied("DenyGroups"));
        }
        let allowed = self.words("allowgroups");
        (!allowed.is_empty() && !names_group(&allowed, groups)).then_some(Why::GroupNotAllowed)
    }
}

/// The settings of the account's own block in `stix.conf`.
fn ours(account: &Account) -> impl Iterator<Item = (&'static str, &'static str)> + use<> {
    let head = format!("Match User {}", account.user);
    SSHD_CONF_TEXT
        .lines()
        .skip_while(move |l| *l != head)
        .skip(1)
        .take_while(|l| l.starts_with(' '))
        .filter_map(|l| l.trim().split_once(' '))
}

/// For which hosts a `USER@HOST` pattern has to hold. A machine's address isn't known here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    /// For some: such a line lets the account in.
    Some,
    /// For every one: only such a line keeps it out altogether.
    Any,
}

fn names_user(pattern: &str, user: &str, hosts: Host) -> bool {
    let (name, host) = pattern.split_once('@').unwrap_or((pattern, "*"));
    matches(name, user) && (hosts == Host::Some || host == "*")
}

/// Whether one of the groups is named. A pattern can be a list with commas, where `!` in front of one
/// ends the search.
fn names_group(patterns: &[&str], groups: &[&str]) -> bool {
    let mut named = false;
    for group in groups {
        for pattern in patterns {
            let one = |p: &str| p.strip_prefix('!').map_or((false, matches(p, group)), |p| (true, matches(p, group)));
            let found: Vec<bool> = pattern.split(',').map(one).filter(|(_, m)| *m).map(|(not, _)| not).collect();
            if found.contains(&true) {
                return false;
            }
            named |= !found.is_empty();
        }
    }
    named
}

/// sshd's patterns: `*` for any text, `?` for one character.
fn matches(pattern: &str, text: &str) -> bool {
    match (pattern.chars().next(), text.chars().next()) {
        (None, None) => true,
        (Some('*'), _) => matches(&pattern[1..], text) || (!text.is_empty() && matches(pattern, after_first(text))),
        (Some(p), Some(t)) if p == '?' || p == t => matches(after_first(pattern), after_first(text)),
        _ => false,
    }
}

fn after_first(s: &str) -> &str {
    let mut chars = s.chars();
    chars.next();
    chars.as_str()
}

#[cfg(test)]
mod tests {
    use super::super::account::DESKTOPS;
    use super::*;

    /// What sshd says of the account with stix's own settings, and with these lines.
    fn sshd_says(account: &Account, more: &str) -> String {
        let ours: String = ours(account).map(|(n, v)| format!("{} {v}\n", n.to_ascii_lowercase())).collect();
        format!("port 22\npubkeyauthentication yes\nauthenticationmethods any\n{ours}{more}")
    }

    fn why(more: &str) -> Option<Why> {
        Settings(&sshd_says(&DESKTOPS, more)).against(&DESKTOPS, &["vitals-desktops"])
    }

    #[test]
    fn what_lets_an_account_in() {
        assert_eq!(ours(&SERVERS).count(), 8);
        for fine in [
            "",
            "allowusers admin\nallowusers vitals-desktops\n",
            "allowusers admin vitals-desktops\n",
            "allowusers vitals*\n",
            "allowusers vitals-desktops@10.0.0.*\n",
            "denyusers vitals\ndenyusers guest\n",
            // Only some machines are kept out, and which ones isn't known here.
            "denyusers vitals-desktops@10.0.9.*\n",
            "allowgroups ssh-users\nallowgroups vitals-*\n",
            "denygroups guests\n",
        ] {
            assert_eq!(why(fine), None, "{fine}");
        }
    }

    #[test]
    fn what_keeps_an_account_out() {
        for (line, want) in [
            ("allowusers admin\nallowusers vitals\n", Why::NotAllowed),
            ("allowusers vitals-desktop?x\n", Why::NotAllowed),
            ("allowgroups ssh-users\n", Why::GroupNotAllowed),
            ("allowgroups vitals*,!vitals-desktops\n", Why::GroupNotAllowed),
            ("denyusers vitals-*\n", Why::Denied("DenyUsers")),
            ("denyusers vitals-desktops@*\n", Why::Denied("DenyUsers")),
            ("denygroups vitals-desktops\n", Why::Denied("DenyGroups")),
        ] {
            assert_eq!(why(line), Some(want), "{line}");
        }
        let changed = |from: &str, to: &str| {
            let says = sshd_says(&DESKTOPS, "").replace(from, to);
            Settings(&says).against(&DESKTOPS, &[]).unwrap().says(&DESKTOPS, true)
        };
        for (from, to, want) in [
            ("chrootdirectory /var/desktop-status", "chrootdirectory /srv", "ChrootDirectory is /srv"),
            ("forcecommand ", "x ", "ForceCommand is not set"),
            ("pubkeyauthentication yes", "pubkeyauthentication no", "(PubkeyAuthentication is no)"),
            ("methods any", "methods publickey,password", "(AuthenticationMethods is publickey,password)"),
        ] {
            let says = changed(from, to);
            assert!(says.contains(want), "{says}");
        }
    }

    #[test]
    fn what_the_admin_reads() {
        assert_eq!(
            Why::NotAllowed.says(&DESKTOPS, true),
            "the hub's ssh settings do not let vitals-desktops log in (AllowUsers or a similar line); \
             add the account there, reload ssh, and run setup again"
        );
        let not_read = Why::NotOurs("ChrootDirectory".into(), "none".into()).says(&SERVERS, false);
        assert!(not_read.contains("has no line `Include /etc/ssh/sshd_config.d/*.conf`"), "{not_read}");
    }
}
