//! Whether the hub's SSH server lets its two accounts in, and keeps them in their folders, by the
//! settings that it goes by.
//!
//! `sshd -t` says only that the settings can be read. Another line of the admin's can still keep an
//! account out, or come before stix's own. This asks sshd what holds for each account
//! (`sshd -T -C user=...`), on each port that it listens on; it changes nothing.

use std::fs;
use std::time::Duration;

use super::account::{Account, SERVERS};
use super::hub::{SSHD, SSHD_CONF_TEXT};
use super::{Machine, SSHD_CONF};
use crate::cmd;

const SSHD_CONFIG: &str = "/etc/ssh/sshd_config";
const SSH_PORT: &str = "22";
/// How long sshd may take to answer.
const ANSWER: Duration = if cfg!(test) { Duration::from_secs(5) } else { cmd::SHORT };
/// Those of stix's own lines that lock an account in, but for the ones about forwarding.
const LOCKS: [&str; 4] = ["AuthorizedKeysFile", "ChrootDirectory", "ForceCommand", "PasswordAuthentication"];

/// What `sshd -T` always has a line for, of all that is looked at here. An answer without one of them is in words
/// that stix doesn't know. The others have no line where they aren't set, and `RefuseConnection` has none before
/// OpenSSH 9.9.
const ALWAYS: [&str; 17] = [
    "Port",
    "ListenAddress",
    "MaxAuthTries",
    "MaxSessions",
    "PubkeyAuthentication",
    "PasswordAuthentication",
    "X11Forwarding",
    "PermitTTY",
    "GatewayPorts",
    "AllowTcpForwarding",
    "DisableForwarding",
    "AllowStreamLocalForwarding",
    "ForceCommand",
    "ChrootDirectory",
    "PubkeyAcceptedAlgorithms",
    "AuthenticationMethods",
    "PermitTunnel",
];

/// What sshd makes of an account, with what to tell the admin when that isn't what stix needs.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Login {
    Works,
    /// It works, but not all is as stix wrote it.
    Differs(String),
    /// sshd gave no answer.
    Unknown(String),
    /// It is shut out, or not locked in.
    Wrong(String),
}

/// How `account` stands on this hub, which is called `hub`.
pub(super) fn login_of(on: &Machine, account: &Account, hub: &str) -> Login {
    let user = account.user;
    asked_on_each_port(on, account, hub).unwrap_or_else(|no| match no {
        NoAnswer::None(why) => Login::Unknown(format!(
            "sshd did not say whether it lets {user} log in: {why}; look into that, and run setup again"
        )),
        NoAnswer::Fails(why) => Login::Wrong(format!(
            "sshd fails on the hub's ssh settings for {user}, so it can't log in ({why}); a `Subsystem` line \
             under a Match line does that; put it right, reload ssh, and run setup again"
        )),
    })
}

/// Why there is no answer about an account.
enum NoAnswer {
    /// A tool can't be run, or hangs.
    None(String),
    /// sshd ended with an error on these settings, which it could read. It goes by them for each
    /// connection, so that fails too.
    Fails(String),
}

/// # Errors
/// Why sshd or `id` gave no answer.
fn asked_on_each_port(on: &Machine, account: &Account, hub: &str) -> Result<Login, NoAnswer> {
    let ask = |tool: &str, args: &[&str]| match cmd::capture(&on.tool(tool), args, None, ANSWER) {
        Ok(asked) if asked.ok() => Ok(asked.stdout),
        Ok(asked) => {
            let words = asked.stderr_line();
            // One that crashes says nothing itself.
            let why = if words.is_empty() { format!("it ended with {}", asked.status) } else { words };
            Err(if tool == SSHD { NoAnswer::Fails(why) } else { NoAnswer::None(format!("{tool}: {why}")) })
        }
        Err(e) => Err(NoAnswer::None(e.to_string())),
    };
    let addr = own_address(on, hub);
    // All that a Match line can ask for: sshd stops at one that it can't answer.
    let on_port = |port: &str| {
        let who = format!("user={},host={addr},addr={addr},laddr={addr},lport={port}", account.user);
        ask(SSHD, &["-T", "-C", &who])
    };
    let first = on_port(SSH_PORT)?;
    let groups = ask("id", &["-Gn", account.user])?;
    let groups: Vec<&str> = groups.split_whitespace().collect();
    let ports = Settings(&first).ports();
    let mut found = Vec::new();
    for port in &ports {
        let says = if *port == SSH_PORT { first.clone() } else { on_port(port)? };
        found.push((*port, Settings(&says).against(account, &groups)));
    }
    Ok(of_all_ports(account, includes_ours(on), &found))
}

/// The answer for all ports together, from what is wrong on each. An account has to be locked in on
/// every one. But stix comes in by port 22, so where sshd listens on that one, it alone decides whether
/// the account is shut out. Where it doesn't, something leads to the others, and one of them will do.
fn of_all_ports(account: &Account, included: bool, found: &[(&str, Option<Why>)]) -> Login {
    let says = |port: &str, why: &Why| {
        let place = if found.len() > 1 { format!("on port {port}: ") } else { String::new() };
        place + &why.says(account, included)
    };
    let first = |which: &dyn Fn(&str, &Why) -> bool| {
        found.iter().find_map(|(p, w)| w.as_ref().filter(|w| which(p, w)).map(|w| says(p, w)))
    };
    if let Some(open) = first(&|_, why| why.is_open()) {
        return Login::Wrong(open);
    }
    let on_22 = found.iter().any(|(p, _)| *p == SSH_PORT);
    let decides = |port: &str| port == SSH_PORT || !on_22;
    let way_in = found.iter().any(|(p, w)| decides(p) && !w.as_ref().is_some_and(Why::shuts_out));
    if way_in {
        first(&|_, _| true).map_or(Login::Works, Login::Differs)
    } else {
        first(&|port, _| decides(port)).map_or(Login::Works, Login::Wrong)
    }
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

/// What is wrong with the settings for an account.
#[derive(Debug, PartialEq, Eq)]
enum Why {
    /// sshd's answer has no line for these, which it always names. So nobody knows how the account stands.
    NotRead(Vec<&'static str>),
    /// Lines of stix's own that lock the account in don't hold: `NAME is VALUE`.
    NotLockedIn(String),
    /// It could forward connections, which needs no command: the settings that allow it.
    Forwards(String),
    /// A setting that keeps every key out, such as `PubkeyAuthentication is no`.
    NoKeys(String),
    NotAllowed,
    GroupNotAllowed,
    /// `DenyUsers` or `DenyGroups`.
    Denied(&'static str),
    /// No `Subsystem sftp`. sshd refuses sftp and scp then, whatever the forced command.
    NoSftp,
    /// Other lines of stix's own don't hold. The account is locked in all the same.
    NotOurs(String),
}

impl Why {
    /// Whether it isn't locked in, or that can't be told.
    fn is_open(&self) -> bool {
        matches!(self, Why::NotRead(_) | Why::NotLockedIn(_) | Why::Forwards(_))
    }

    fn shuts_out(&self) -> bool {
        !self.is_open() && !matches!(self, Why::NotOurs(_))
    }

    fn says(&self, account: &Account, included: bool) -> String {
        let user = account.user;
        let shut = format!("the hub's ssh settings do not let {user} log in");
        let before = format!("another ssh setting comes before stix's own for {user}");
        let again = "reload ssh, and run setup again";
        match self {
            Why::NotRead(names) => {
                let more = if names.len() > 3 { format!(" and {} more", names.len() - 3) } else { String::new() };
                format!(
                    "stix can't read what sshd says about {user}: there is nothing about {}{more}, so stix can't tell \
                     whether the account is locked in; this sshd may be newer than stix: update stix, and run setup again",
                    names[..names.len().min(3)].join(", ")
                )
            }
            Why::NotLockedIn(_) | Why::Forwards(_) if !included => format!(
                "sshd does not read {SSHD_CONF}, so {user} can't log in as it should: {SSHD_CONFIG} has no line \
                 `Include /etc/ssh/sshd_config.d/*.conf`; add it at the top, {again}"
            ),
            Why::NotLockedIn(what) => format!("{before}: {what}; take {user} out of it, {again}"),
            Why::Forwards(what) => {
                format!("the hub's ssh settings let {user} forward connections ({what}); turn that off for it, {again}")
            }
            Why::NoKeys(what) => format!("{shut} ({what}); change that for it, {again}"),
            Why::NotAllowed => format!("{shut} (AllowUsers or a similar line); add the account there, {again}"),
            Why::GroupNotAllowed => format!("{shut} (AllowGroups); add its group {user} there, {again}"),
            Why::Denied(name) => format!("{shut} ({name}); take it out there, {again}"),
            Why::NoSftp => format!(
                "the hub's ssh settings have no `Subsystem sftp` line, and without one {user} can't copy files; add \
                 `Subsystem sftp internal-sftp` to {SSHD_CONFIG}, above any Match line, {again}"
            ),
            Why::NotOurs(what) => {
                format!("{before}: {what}. It is locked in all the same; better take {user} out of that setting")
            }
        }
    }
}

/// What `sshd -T` prints: one setting a line. The names are in lower case up to OpenSSH 10.2, and as in the manual
/// in 10.5 (`ForceCommand`); the values are the same in both. A list of users or groups has a line for each.
struct Settings<'a>(&'a str);

impl<'a> Settings<'a> {
    fn lines(&self, name: &str) -> impl Iterator<Item = &'a str> + use<'a, '_> {
        let name = name.to_string();
        let named = move |l: &'a str| l.split_once(' ').filter(|(n, _)| n.eq_ignore_ascii_case(&name));
        self.0.lines().filter_map(move |l| named(l).map(|(_, value)| value.trim()))
    }

    fn words(&self, name: &str) -> Vec<&'a str> {
        self.lines(name).flat_map(str::split_whitespace).collect()
    }

    /// The ports that sshd listens on.
    fn ports(&self) -> Vec<&'a str> {
        // `ADDRESS:PORT`, and maybe ` rdomain NAME`.
        let port = |a: &'a str| a.split(' ').next()?.rsplit(':').next();
        let mut ports: Vec<&str> = self.lines("ListenAddress").filter_map(port).collect();
        if ports.is_empty() {
            ports = self.words("Port");
        }
        ports.retain(|p| p.parse::<u16>().is_ok());
        ports.sort_unstable();
        ports.dedup();
        if ports.is_empty() {
            ports.push(SSH_PORT);
        }
        ports
    }

    /// What is wrong for `account`, which is in these groups: first what leaves it open, then what is in
    /// its way, in sshd's own order.
    fn against(&self, account: &Account, groups: &[&str]) -> Option<Why> {
        let missing: Vec<&str> = ALWAYS.into_iter().filter(|n| self.lines(n).next().is_none()).collect();
        if !missing.is_empty() {
            return Some(Why::NotRead(missing));
        }
        let there = |name: &str| self.lines(name).next().unwrap_or("not set");
        let is = |names: &[&str]| names.iter().map(|n| format!("{n} is {}", there(n))).collect::<Vec<_>>().join(", ");
        let (locks, others): (Vec<&str>, Vec<&str>) =
            ours(account).filter(|(n, value)| there(n) != *value).map(|(n, _)| n).partition(|n| LOCKS.contains(n));
        if !locks.is_empty() {
            return Some(Why::NotLockedIn(is(&locks)));
        }
        let open = self.forwards();
        if !open.is_empty() {
            return Some(Why::Forwards(is(&open)));
        }
        self.shuts_out(account, groups).or_else(|| (!others.is_empty()).then(|| Why::NotOurs(is(&others))))
    }

    /// The settings by which a connection could be forwarded; empty when none can.
    fn forwards(&self) -> Vec<&'static str> {
        let off = |name: &str| self.words(name).iter().all(|v| *v == "no");
        let mut open = Vec::new();
        // That one covers all of these. In OpenSSH 10.2 it covers tunnels too, but stix has a line of
        // its own against those, so that not all hangs on one, and asks for it by itself below.
        if self.words("DisableForwarding") != ["yes"] {
            open.extend(
                ["AllowTcpForwarding", "AllowStreamLocalForwarding", "GatewayPorts"].iter().filter(|n| !off(n)),
            );
            if !open.is_empty() {
                open.insert(0, "DisableForwarding");
            }
        }
        if !off("PermitTunnel") {
            open.push("PermitTunnel");
        }
        open
    }

    fn shuts_out(&self, account: &Account, groups: &[&str]) -> Option<Why> {
        for (name, value) in
            [("RefuseConnection", "yes"), ("MaxAuthTries", "0"), ("MaxSessions", "0"), ("PubkeyAuthentication", "no")]
        {
            if self.words(name) == [value] {
                return Some(Why::NoKeys(format!("{name} is {value}")));
            }
        }
        // stix's keys are all of this kind.
        let kinds = self.words("PubkeyAcceptedAlgorithms");
        if !kinds.is_empty() && !kinds.iter().flat_map(|k| k.split(',')).any(|k| k == "ssh-ed25519") {
            return Some(Why::NoKeys("PubkeyAcceptedAlgorithms is without ssh-ed25519".to_string()));
        }
        let methods = self.words("AuthenticationMethods");
        if !methods.is_empty() && !methods.iter().any(|m| matches!(*m, "any" | "publickey")) {
            return Some(Why::NoKeys(format!("AuthenticationMethods is {}", methods.join(" "))));
        }
        let user = account.user;
        if self.words("DenyUsers").iter().any(|p| names_user(p, user, Host::Any)) {
            return Some(Why::Denied("DenyUsers"));
        }
        let allowed = self.words("AllowUsers");
        if !allowed.is_empty() && !allowed.iter().any(|p| names_user(p, user, Host::Some)) {
            return Some(Why::NotAllowed);
        }
        if names_group(&self.words("DenyGroups"), groups) {
            return Some(Why::Denied("DenyGroups"));
        }
        let allowed = self.words("AllowGroups");
        if !allowed.is_empty() && !names_group(&allowed, groups) {
            return Some(Why::GroupNotAllowed);
        }
        // What it runs doesn't matter, the forced command takes its place. But sshd has to know the name.
        let sftp = self.lines("Subsystem").any(|s| s.split_whitespace().next() == Some("sftp"));
        (!sftp).then_some(Why::NoSftp)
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
    let (name, host) = pattern.rsplit_once('@').unwrap_or((pattern, "*"));
    matches(name, user) && (hosts == Host::Some || host == "*")
}

/// Whether one of the groups is named. Each word is one pattern, as it stands: commas and `!` mean
/// something in Match lines only.
fn names_group(patterns: &[&str], groups: &[&str]) -> bool {
    groups.iter().any(|group| patterns.iter().any(|p| matches(p, group)))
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
        format!(
            "port 22\nlistenaddress 0.0.0.0:22\nlistenaddress [::]:22\nmaxauthtries 6\nmaxsessions 10\n\
             refuseconnection no\nsubsystem sftp /usr/lib/openssh/sftp-server\npubkeyauthentication yes\nauthenticationmethods any\ngatewayports no\n\
             pubkeyacceptedalgorithms rsa-sha2-512,ssh-ed25519\nallowstreamlocalforwarding yes\n\
             {ours}{more}"
        )
    }

    /// An answer in the words of OpenSSH 10.5, which writes the names as its manual does.
    fn in_capitals(says: &str) -> String {
        let not_always = [
            "RefuseConnection",
            "AuthorizedKeysFile",
            "Subsystem",
            "AllowUsers",
            "DenyUsers",
            "AllowGroups",
            "DenyGroups",
        ];
        let names = || ALWAYS.into_iter().chain(not_always);
        let line = |l: &str| {
            let (name, value) = l.split_once(' ').unwrap();
            let name = names().find(|n| n.eq_ignore_ascii_case(name)).unwrap_or_else(|| panic!("{name}?"));
            format!("{name} {value}\n")
        };
        says.lines().map(line).collect()
    }

    /// What is wrong for the desktops' account, which has to be the same in the words of both versions.
    fn judged(says: &str) -> Option<Why> {
        let of = |says: &str| Settings(says).against(&DESKTOPS, &["vitals-desktops"]);
        let (old, new) = (of(says), of(&in_capitals(says)));
        assert_eq!(old, new, "in lower case, and as in the manual: {says}");
        new
    }

    fn why(more: &str) -> Option<Why> {
        judged(&sshd_says(&DESKTOPS, more))
    }

    /// The same with some of the lines changed, each `NAME=VALUE`.
    fn changed(changes: &str) -> Option<Why> {
        let mut says = sshd_says(&DESKTOPS, "");
        for change in changes.split_whitespace() {
            let (name, value) = change.split_once('=').unwrap();
            let old = says.lines().find(|l| l.split(' ').next() == Some(name)).unwrap().to_string();
            says = says.replace(&old, &format!("{name} {value}"));
        }
        judged(&says)
    }

    /// From an answer of OpenSSH 10.5p1 on Ubuntu 26.10, for the servers' account.
    const SAYS_10_5: &str = "\
Port 22
AddressFamily any
ListenAddress [::]:22
ListenAddress 0.0.0.0:22
UsePAM yes
PAMServiceName sshd
MaxAuthTries 6
MaxSessions 10
StrictModes yes
PermitRootLogin prohibit-password
HostbasedAuthentication no
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitTTY no
PermitEmptyPasswords no
X11Forwarding no
AllowTcpForwarding no
AllowAgentForwarding yes
DisableForwarding yes
AllowStreamLocalForwarding yes
GatewayPorts no
PermitTunnel no
PermitOpen any
PermitListen any
PubkeyAcceptedAlgorithms ssh-ed25519-cert-v01@openssh.com,ssh-ed25519,rsa-sha2-512
AuthenticationMethods any
AuthorizedKeysFile /etc/stix/authorized_keys/%u
ForceCommand internal-sftp -u 0027 -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename
ChrootDirectory /var/server-status
AuthorizedKeysCommand none
AuthorizedPrincipalsFile none
TrustedUserCAKeys none
Subsystem sftp /usr/lib/openssh/sftp-server
RefuseConnection no
PubkeyAuthOptions none
";

    #[test]
    fn the_words_of_openssh_10_5() {
        let of = |says: &str| Settings(says).against(&SERVERS, &["vitals"]);
        assert_eq!(of(SAYS_10_5), None);
        let old = |l: &str| l.split_once(' ').map(|(name, value)| format!("{} {value}\n", name.to_ascii_lowercase()));
        assert_eq!(of(&SAYS_10_5.lines().filter_map(old).collect::<String>()), None, "10.2 would say it so");
        assert_eq!(Settings(SAYS_10_5).ports(), ["22"]);
        let opened = SAYS_10_5.replace("DisableForwarding yes", "DisableForwarding no");
        let why = Why::Forwards("DisableForwarding is no, AllowStreamLocalForwarding is yes".into());
        assert_eq!(of(&opened), Some(why));
        assert_eq!(of(&format!("{SAYS_10_5}DenyUsers vitals\n")), Some(Why::Denied("DenyUsers")));
        // The names of users and folders are as they are.
        assert_eq!(of(&format!("{SAYS_10_5}AllowUsers Vitals\n")), Some(Why::NotAllowed));
        let elsewhere = of(&SAYS_10_5.replace("/var/server-status", "/var/Server-status"));
        assert_eq!(elsewhere, Some(Why::NotLockedIn("ChrootDirectory is /var/Server-status".into())));
    }

    /// An answer that lacks a name is not one in which all is well, and is no fault of the settings.
    #[test]
    fn an_answer_that_stix_cannot_read() {
        for name in ALWAYS {
            let says = sshd_says(&DESKTOPS, "");
            let rest: String =
                in_capitals(&says).lines().filter(|l| !l.starts_with(name)).fold(String::new(), |t, l| t + l + "\n");
            let why = judged(&rest).unwrap();
            assert_eq!(why, Why::NotRead(vec![name]));
            assert!(matches!(of_all_ports(&DESKTOPS, true, &[("22", None), ("2222", Some(why))]), Login::Wrong(_)));
        }
        let all = judged("").unwrap().says(&SERVERS, false);
        let want = "stix can't read what sshd says about vitals: there is nothing about Port, ListenAddress, MaxAuthTries \
                    and 14 more, so stix can't tell whether the account is locked in; this sshd may be newer than stix: \
                    update stix, and run setup again";
        assert_eq!(all, want);
        assert_eq!(judged(&sshd_says(&DESKTOPS, "").replace("refuseconnection no\n", "")), None, "before 9.9");
        // `AuthorizedKeysFile none` has no line.
        let no_list = sshd_says(&DESKTOPS, "").replace("authorizedkeysfile /etc/stix/authorized_keys/%u\n", "");
        assert_eq!(judged(&no_list), Some(Why::NotLockedIn("AuthorizedKeysFile is not set".into())));
    }

    #[test]
    fn what_lets_an_account_in() {
        assert_eq!(ours(&SERVERS).count(), 9);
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
            // One word is one name, with its commas.
            "denygroups vitals,vitals-desktops\n",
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
            ("allowgroups ssh-users,vitals,vitals-desktops\n", Why::GroupNotAllowed),
            ("allowgroups *,!guests\n", Why::GroupNotAllowed),
            ("denyusers vitals-*\n", Why::Denied("DenyUsers")),
            ("denyusers vitals-desktops@*\n", Why::Denied("DenyUsers")),
            ("denygroups vitals-desktops\n", Why::Denied("DenyGroups")),
        ] {
            assert_eq!(why(line), Some(want), "{line}");
        }
        for (change, want) in [
            ("pubkeyauthentication=no", "PubkeyAuthentication is no"),
            ("authenticationmethods=publickey,password", "AuthenticationMethods is publickey,password"),
            ("refuseconnection=yes", "RefuseConnection is yes"),
            ("maxauthtries=0", "MaxAuthTries is 0"),
            ("maxsessions=0", "MaxSessions is 0"),
            (
                "pubkeyacceptedalgorithms=ssh-ed25519-cert-v01@openssh.com",
                "PubkeyAcceptedAlgorithms is without ssh-ed25519",
            ),
        ] {
            assert_eq!(changed(change), Some(Why::NoKeys(want.into())), "{change}");
        }
    }

    /// The name of the subsystem counts, not what it runs.
    #[test]
    fn copying_needs_the_sftp_subsystem() {
        let says = |line: &str| {
            let says = sshd_says(&DESKTOPS, "").replace("subsystem sftp /usr/lib/openssh/sftp-server\n", line);
            judged(&says)
        };
        assert_eq!(says("subsystem other /bin/true\nsubsystem sftp internal-sftp -l INFO\n"), None);
        for line in ["", "subsystem SFTP internal-sftp\n", "subsystem other sftp\n"] {
            assert_eq!(says(line), Some(Why::NoSftp), "{line:?}");
        }
        assert!(Why::NoSftp.shuts_out());
    }

    /// What has to hold of the lock-down, and what is only said.
    #[test]
    fn what_leaves_an_account_open() {
        for (change, want) in [
            ("chrootdirectory=/srv", Why::NotLockedIn("ChrootDirectory is /srv".into())),
            ("forcecommand=none", Why::NotLockedIn("ForceCommand is none".into())),
            (
                "passwordauthentication=yes authorizedkeysfile=.ssh/authorized_keys",
                Why::NotLockedIn("AuthorizedKeysFile is .ssh/authorized_keys, PasswordAuthentication is yes".into()),
            ),
            (
                "disableforwarding=no allowtcpforwarding=yes",
                Why::Forwards(
                    "DisableForwarding is no, AllowTcpForwarding is yes, AllowStreamLocalForwarding is yes".into(),
                ),
            ),
            (
                "disableforwarding=no allowtcpforwarding=local allowstreamlocalforwarding=no",
                Why::Forwards("DisableForwarding is no, AllowTcpForwarding is local".into()),
            ),
            (
                "disableforwarding=no allowstreamlocalforwarding=no gatewayports=clientspecified",
                Why::Forwards("DisableForwarding is no, GatewayPorts is clientspecified".into()),
            ),
            ("permittunnel=point-to-point", Why::Forwards("PermitTunnel is point-to-point".into())),
            // Nothing can be forwarded.
            ("disableforwarding=no allowstreamlocalforwarding=no", Why::NotOurs("DisableForwarding is no".into())),
            ("allowtcpforwarding=yes", Why::NotOurs("AllowTcpForwarding is yes".into())),
            ("permittty=yes x11forwarding=yes", Why::NotOurs("PermitTTY is yes, X11Forwarding is yes".into())),
            // The worse one is told.
            ("permittty=yes maxsessions=0", Why::NoKeys("MaxSessions is 0".into())),
            ("maxsessions=0 permittunnel=yes", Why::Forwards("PermitTunnel is yes".into())),
        ] {
            assert_eq!(changed(change), Some(want), "{change}");
        }
    }

    #[test]
    fn each_port_counts() {
        let ports = |says: &str| {
            let (old, new) = (Settings(says).ports().join(" "), Settings(&in_capitals(says)).ports().join(" "));
            assert_eq!(old, new);
            new
        };
        assert_eq!(ports("port 22\nlistenaddress 0.0.0.0:22\nlistenaddress [::]:22\n"), "22");
        // sshd names the port of `Port` also where `ListenAddress` has another.
        assert_eq!(ports("port 22\nlistenaddress 10.0.0.1:2222\nlistenaddress [fd00::1]:2200\n"), "2200 2222");
        assert_eq!(ports("port 22\nlistenaddress 10.0.0.1:2222 rdomain blue\n"), "2222");
        assert_eq!(ports("port 2222\n"), "2222");
        assert_eq!(ports(""), "22");

        let all = |found: &[(&str, Option<Why>)]| of_all_ports(&DESKTOPS, true, found);
        let open = || Some(Why::Forwards("PermitTunnel is yes".into()));
        assert_eq!(all(&[("22", None), ("2222", None)]), Login::Works);
        let some = all(&[("22", None), ("2222", Some(Why::NotAllowed))]);
        assert!(matches!(&some, Login::Differs(w) if w.starts_with("on port 2222: the hub's ssh")), "{some:?}");
        let shut = || Some(Why::NotAllowed);
        // Setup and the machines use port 22: where sshd listens on it, no other makes up for it.
        let on_22 = all(&[("22", Some(Why::Denied("DenyUsers"))), ("2222", None)]);
        assert!(matches!(&on_22, Login::Wrong(w) if w.starts_with("on port 22: ")), "{on_22:?}");
        let warned = all(&[("2222", shut()), ("22", Some(Why::NotOurs("x".into())))]);
        assert!(matches!(&warned, Login::Differs(w) if w.starts_with("on port 2222: ")), "{warned:?}");
        assert!(matches!(all(&[("2200", shut()), ("2222", None)]), Login::Differs(_)), "none is 22");
        assert!(matches!(all(&[("2200", shut()), ("2222", shut())]), Login::Wrong(_)));
        let each = all(&[("22", Some(Why::NotAllowed)), ("2222", Some(Why::GroupNotAllowed))]);
        assert!(matches!(&each, Login::Wrong(w) if w.starts_with("on port 22: ")), "{each:?}");
        let one = all(&[("22", Some(Why::NotAllowed)), ("2222", open())]);
        assert!(matches!(&one, Login::Wrong(w) if w.starts_with("on port 2222: ")), "{one:?}");
        assert!(matches!(all(&[("22", Some(Why::NotOurs("x".into())))]), Login::Differs(_)));
        assert!(matches!(all(&[("22", Some(Why::NotAllowed))]), Login::Wrong(w) if w.starts_with("the hub's")));
    }

    #[test]
    fn what_the_admin_reads() {
        assert_eq!(
            Why::NotAllowed.says(&DESKTOPS, true),
            "the hub's ssh settings do not let vitals-desktops log in (AllowUsers or a similar line); \
             add the account there, reload ssh, and run setup again"
        );
        assert_eq!(
            Why::NoSftp.says(&SERVERS, true),
            "the hub's ssh settings have no `Subsystem sftp` line, and without one vitals can't copy files; add \
             `Subsystem sftp internal-sftp` to /etc/ssh/sshd_config, above any Match line, reload ssh, and run setup again"
        );
        let not_read = Why::NotLockedIn("ChrootDirectory is none".into()).says(&SERVERS, false);
        assert!(not_read.contains("has no line `Include /etc/ssh/sshd_config.d/*.conf`"), "{not_read}");
    }
}
