//! The hub: `stix setup hub`, `stix hub add-key` and `stix hub forget`.

use std::fs;
use std::io;
use std::path::Path;

use super::account::{Account, DESKTOPS, SERVERS};
use super::login::{login_of, Login};
use super::node::{run_collector_once, say_web_list_faults, set_up_as, SetUpAs};
use super::{
    fingerprint_of, hostname_of, read_if_there, require, run_ok, say, usage, write_atomic, Machine, RunBy,
    DEFAULT_FILE, NODE_DIR, SSHD_CONF,
};
use crate::cmd;
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::fetch;
use crate::sshkey::{self, Label, PublicKey};

pub(super) const SSHD: &str = "/usr/sbin/sshd";
/// What the label of a client's key starts with.
const CLIENT: &str = "client-";
/// What a label can start with.
const KINDS: [&str; 3] = [SERVERS.label, DESKTOPS.label, CLIENT];
const HOST_KEY_PUB: &str = "/etc/ssh/ssh_host_ed25519_key.pub";

/// The sshd blocks that limit both accounts to SFTP (docs/PLAN.md, "Hub").
pub(super) const SSHD_CONF_TEXT: &str = include_str!("stix.conf");

/// `sudo stix setup hub`: the two accounts with their folders and key lists, the sshd blocks, the
/// role. On a hub that is set up already it adds what is missing.
///
/// # Errors
/// Any failed step, with the tool's own message.
pub fn setup_hub() -> Result<()> {
    require(RunBy::Root, "setup hub")?;
    make_hub(&Machine::this())
}

/// The work of [`setup_hub`].
fn make_hub(on: &Machine) -> Result<()> {
    if let SetUpAs::Reporter(account, hub) = set_up_as(on)? {
        // A machine turned hub stops reporting to the real hub.
        return Err(Error::new(
            ErrorKind::BadInput,
            format!(
                "this machine is a {} reporting to {hub}; setup hub would stop that. \
                 To make it the hub instead, remove {DEFAULT_FILE} first",
                account.machine
            ),
        ));
    }
    // Whom it was set up for before: their key list, when missing, is a lost one.
    let had = read_if_there(&on.at(SSHD_CONF))?.unwrap_or_default();
    let mut lost = Vec::new();
    for account in [&SERVERS, &DESKTOPS] {
        ensure_user(on, account)?;
        prepare_chroot(on, account)?;
        let set_up = had.lines().any(|l| l.trim() == format!("Match User {}", account.user));
        if !ensure_key_list(on, account)? && set_up {
            lost.push(account);
        }
        say(&format!("{} account and {} are in place", account.user, account.files));
    }
    install_sshd_conf(on)?;
    write_atomic(&on.at(DEFAULT_FILE), "STIX_ROLE=hub\n", 0o644)?;
    say(&format!("{DEFAULT_FILE}: STIX_ROLE=hub"));
    run_collector_once(on)?;
    say_web_list_faults(on);
    let host = hostname_of(on)?;
    let own = format!("{}/{host}.vitals", SERVERS.files);
    if on.at(&own).exists() {
        say(&format!("the hub's own file {own} is written"));
    }
    let fp = local_fingerprint(on)?;
    let logins = [login_of(on, &SERVERS, &host)?, login_of(on, &DESKTOPS, &host)?];
    let ready = if logins == [Login::Works, Login::Works] { "Hub ready. " } else { "" };
    say("");
    say(&format!("{ready}Host key fingerprint: {fp}"));
    say("Nodes and clients will show this fingerprint and ask you to confirm it.");
    for account in &lost {
        say(&format!("The key list {} was missing, so a new, empty one was made.", account.keys()));
        say(&format!("No {} can report until it registers again, and no client can read them.", account.machine));
    }
    say(if lost.is_empty() { "Next:" } else { "Run again on EVERY machine that did so before:" });
    say("on each server:   sudo stix setup node --hub <this hub's address>");
    say("on each desktop:  sudo stix setup desktop --hub <this hub's address>");
    say("on each client:   stix setup client --hub <this hub's address>");
    let [servers, desktops] = logins;
    if let Login::ShutOut(why) | Login::Unknown(why) = desktops {
        say(&format!("\nWarning: {why}"));
    }
    match servers {
        Login::Works => Ok(()),
        Login::Unknown(why) => {
            say(&format!("\nWarning: {why}"));
            Ok(())
        }
        // Without the servers' account there is no hub.
        Login::ShutOut(why) => Err(Error::new(ErrorKind::Command, why)),
    }
}

/// Makes the account's key list when there is none; returns whether there was one.
fn ensure_key_list(on: &Machine, account: &Account) -> Result<bool> {
    let keys = on.at(&account.keys());
    make_folder(on, "root", "root", "755", &[&on.at(NODE_DIR), keys.parent().unwrap_or(&keys)])?;
    let there = keys.exists();
    if !there {
        write_atomic(&keys, "", 0o644)?;
    }
    if on.at(account.home).join(".ssh/authorized_keys").exists() {
        say(&format!(
            "note: keys in {}/.ssh are not used; register each machine again \
             (sudo stix hub add-key) so its key is in {}",
            account.home,
            account.keys()
        ));
    }
    Ok(there)
}

/// The account's folder, root's own (sshd requires it), and in it the one for the files, which is the
/// account's.
///
/// An older layout kept the servers' files beside the present folder, in one that was the account's.
/// Once that is root's, nothing the account planted there can be swapped any more, so its old
/// entries are unlinked (never followed). The desktops' folder never had another layout: what is
/// in there is somebody's, and is left as it is.
fn prepare_chroot(on: &Machine, account: &Account) -> Result<()> {
    let (chroot, files) = (on.at(account.chroot), on.at(account.files));
    let old_layout = *account == SERVERS;
    if old_layout {
        make_folder(on, "root", account.user, "750", &[&chroot])?;
    }
    if old_layout || chroot.exists() {
        for entry in fs::read_dir(&chroot).ctx(|| format!("reading {}", account.chroot))? {
            let path = entry.ctx(|| format!("reading {}", account.chroot))?.path();
            let meta = fs::symlink_metadata(&path).ctx(|| format!("checking {}", path.display()))?;
            if path == files && meta.is_dir() {
                continue;
            }
            if meta.is_dir() || !old_layout {
                let what = if meta.is_dir() { "folder" } else { "file" };
                let msg = format!("unexpected {what} {}; remove it first", path.display());
                return Err(Error::new(ErrorKind::Command, msg));
            }
            fs::remove_file(&path).ctx(|| format!("removing {}", path.display()))?;
        }
    }
    if !old_layout {
        make_folder(on, "root", account.user, "750", &[&chroot])?;
    }
    make_folder(on, account.user, account.user, "750", &[&files])
}

/// Makes these folders, or gives those that are there this owner, group and mode.
fn make_folder(on: &Machine, owner: &str, group: &str, mode: &str, folders: &[&Path]) -> Result<()> {
    let folders: Vec<String> = folders.iter().map(|f| f.display().to_string()).collect();
    let mut args = vec!["-d", "-o", owner, "-g", group, "-m", mode];
    args.extend(folders.iter().map(String::as_str));
    run_ok(&on.tool("install"), &args)
}

fn ensure_user(on: &Machine, account: &Account) -> Result<()> {
    if cmd::capture(&on.tool("id"), &["-u", account.user], None, cmd::SHORT)?.ok() {
        return Ok(());
    }
    let args = ["-r", "-m", "-d", account.home, "-s", "/usr/sbin/nologin", account.user];
    run_ok(&on.tool("useradd"), &args)?;
    say(&format!("created the {} user", account.user));
    Ok(())
}

/// Writes `stix.conf`; if `sshd -t` rejects the result, puts the old file back.
fn install_sshd_conf(on: &Machine) -> Result<()> {
    let conf = &on.at(SSHD_CONF);
    let old = read_if_there(conf)?;
    let check = || cmd::capture(&on.tool(SSHD), &["-t"], None, cmd::SHORT);
    let reload = || run_ok(&on.tool("systemctl"), &["try-reload-or-restart", "ssh"]);
    if old.as_deref() == Some(SSHD_CONF_TEXT) {
        // A setup that was stopped may have written it without the reload, which ends no connection.
        let test = check()?;
        if !test.ok() {
            say(&format!("note: sshd was not reloaded, its settings have an error: {}", test.stderr_line()));
            return Ok(());
        }
        reload()?;
        say(&format!("{SSHD_CONF} already in place"));
        return Ok(());
    }
    write_atomic(conf, SSHD_CONF_TEXT, 0o644)?;
    let test = check()?;
    if !test.ok() {
        match &old {
            Some(text) => write_atomic(conf, text, 0o644)?,
            None => fs::remove_file(conf).ctx(|| format!("removing {SSHD_CONF}"))?,
        }
        return Err(Error::new(
            ErrorKind::Command,
            format!("sshd -t rejected {SSHD_CONF}; the previous state is restored: {}", test.stderr_line()),
        ));
    }
    reload()?;
    say(&format!("{SSHD_CONF} written, checked with sshd -t, sshd reloaded"));
    Ok(())
}

fn local_fingerprint(on: &Machine) -> Result<String> {
    let r = cmd::capture(&on.tool("ssh-keygen"), &["-lf", HOST_KEY_PUB], None, cmd::SHORT)?;
    fingerprint_of(&r.stdout)
        .ok_or_else(|| Error::new(ErrorKind::Command, format!("cannot read the fingerprint of {HOST_KEY_PUB}")))
}

/// `sudo stix hub add-key '<key>' <label>`: add or replace one `authorized_keys` line.
///
/// # Errors
/// [`ErrorKind::Usage`] for wrong arguments, [`ErrorKind::BadInput`] for a bad key
/// or label, or the failing file step.
pub fn hub_add_key(args: &[String]) -> Result<()> {
    let [key, label] = args else {
        return Err(usage("hub add-key needs exactly two arguments: '<ssh-ed25519 key>' <label>"));
    };
    require(RunBy::Root, "hub add-key")?;
    let key = PublicKey::parse(key)?;
    let label = registration_label(label)?;
    add_key(&Machine::this(), &key, &label)
}

/// The work of [`hub_add_key`]. A key is a server's, a desktop's or a client's, and only one of them:
/// where it is another's already, nothing is changed. A server's goes only in the servers' list and a
/// desktop's only in the desktops'; a client reads both, so its key goes in both.
fn add_key(on: &Machine, key: &PublicKey, label: &Label) -> Result<()> {
    let accounts: &[&Account] = match of_label(label) {
        Some(DESKTOPS) => &[&DESKTOPS],
        Some(_) => &[&SERVERS],
        None => &[&SERVERS, &DESKTOPS],
    };
    let lacks = |a: &&&Account| !on.at(&a.keys()).is_file();
    // A hub from before there were desktops: its clients go on as they did.
    let no_desktops_yet = accounts.len() > 1 && lacks(&&&DESKTOPS);
    let accounts = if no_desktops_yet { &accounts[..1] } else { accounts };
    if let Some(account) = accounts.iter().find(lacks) {
        let msg = format!("no key list for {}s here; run `sudo stix setup hub` first", account.machine);
        return Err(Error::new(ErrorKind::Command, msg));
    }
    not_anothers(on, key, of_label(label).as_ref())?;
    let mut replaced = false;
    for account in accounts {
        replaced |= add_key_to(&on.at(&account.keys()), key, label)?;
    }
    say(&format!("{} the key for {label}", if replaced { "Replaced" } else { "Added" }));
    if no_desktops_yet {
        say("This hub takes no desktops yet. When it is to: `sudo stix setup hub` here, then setup client again.");
    }
    Ok(())
}

/// Whose key a label is for; `None` for a client's, which reads both.
fn of_label(label: &Label) -> Option<Account> {
    [SERVERS, DESKTOPS].into_iter().find(|a| label.as_str().starts_with(a.label))
}

/// Refuses a key that is in a list as another kind: `account`'s machines, or clients for `None`. A
/// machine that was set up as the other kind keeps its key, and no machine may write on both sides.
fn not_anothers(on: &Machine, key: &PublicKey, account: Option<&Account>) -> Result<()> {
    let mut there = Vec::new();
    for list in [&SERVERS, &DESKTOPS] {
        let text = read_if_there(&on.at(&list.keys()))?.unwrap_or_default();
        if let Some(label) = sshkey::label_for(&text, key) {
            // A bare label is from before they were checked: a machine's of that list.
            let kind = if label.starts_with(CLIENT) { None } else { Some(list) };
            if kind != account {
                there.push((list, kind, label.to_string()));
            }
        }
    }
    let Some((list, kind, label)) = there.first() else { return Ok(()) };
    let lists = there.iter().map(|(list, ..)| list.keys()).collect::<Vec<_>>().join(" ");
    let first = match kind {
        _ if label.is_empty() => format!("take its line out of {lists}"),
        // `hub forget` is for machines.
        None => format!("run `sudo sed -i '/ stix:{}$/d' {lists}`", label.replace('.', "\\.")),
        Some(_) => {
            let name = label.strip_prefix(list.label).unwrap_or(label);
            format!("run `sudo stix hub forget {name} --{}`", list.machine)
        }
    };
    let whose = kind.map_or("client", |a| a.machine);
    let named = if label.is_empty() { String::new() } else { format!(", as {label}") };
    let msg = format!(
        "this key is a {whose}'s already{named} (in {lists}); nothing was changed. \
         To use it here, {first} first, then add it again"
    );
    Err(Error::new(ErrorKind::BadInput, msg))
}

/// A label `hub add-key` accepts: `node-<host>`, `desktop-<host>` or `client-<host>-<user>`, as
/// setup prints them. `hub forget NAME` finds a machine's key by that, so a bare label would hide a
/// key from it.
///
/// # Errors
/// [`ErrorKind::BadInput`] for any other label.
fn registration_label(s: &str) -> Result<Label> {
    let label = Label::parse(s)?;
    let known = KINDS.iter().find_map(|kind| label.as_str().strip_prefix(kind));
    if known.is_none_or(str::is_empty) {
        return Err(Error::new(
            ErrorKind::BadInput,
            format!(
                "the label must be node-<hostname>, desktop-<hostname> or client-<hostname>-<user>, \
                 as setup prints it, not {label}"
            ),
        ));
    }
    Ok(label)
}

/// `sudo stix hub forget <name> [--server|--desktop]`: a retired machine's file and its key go, so
/// it drops off every client at their next check and can't report again.
///
/// # Errors
/// [`ErrorKind::Usage`] or [`ErrorKind::BadInput`] for the arguments, or a failing file step.
pub fn hub_forget(args: &[String]) -> Result<()> {
    let (name, account) = forget_args(args)?;
    require(RunBy::Root, "hub forget")?;
    forget(&Machine::this(), name, account)
}

/// The name, and the account when it is said.
fn forget_args(args: &[String]) -> Result<(&str, Option<&'static Account>)> {
    let mut account = None;
    let mut names = Vec::new();
    for arg in args {
        match arg.as_str() {
            "--server" if account.is_none() => account = Some(&SERVERS),
            "--desktop" if account.is_none() => account = Some(&DESKTOPS),
            name if !name.starts_with("--") => names.push(name),
            _ => return Err(usage("hub forget takes a name, and --server or --desktop when both have it")),
        }
    }
    let [name] = names[..] else {
        return Err(usage("hub forget needs exactly one name: the server's or the desktop's, as stix shows it"));
    };
    if !fetch::safe_name(name) {
        return Err(Error::new(ErrorKind::BadInput, format!("bad name {name:?}")));
    }
    if account.is_none() && (name.starts_with("node-") || name.starts_with(CLIENT)) {
        // Most likely a label, not a name. A machine's own name can well start with "desktop-".
        return Err(Error::new(
            ErrorKind::BadInput,
            format!(
                "give the machine's name as stix shows it, not a key label ({name}); \
                 if {name} is its name, add --server or --desktop"
            ),
        ));
    }
    Ok((name, account))
}

/// The work of [`hub_forget`].
fn forget(on: &Machine, name: &str, account: Option<&Account>) -> Result<()> {
    if !on.at(&SERVERS.keys()).is_file() {
        return Err(Error::new(ErrorKind::Command, "no vitals key list here; run this on the hub"));
    }
    let mut has = Vec::new();
    for one in [&SERVERS, &DESKTOPS].into_iter().filter(|one| account.is_none_or(|a| a == *one)) {
        if is_known(on, one, name)? {
            has.push(one);
        }
    }
    let account = match has[..] {
        [account] => account,
        [] => return Err(nobody_of(name, account)),
        _ => {
            let msg = format!(
                "a server and a desktop are called {name}; nothing was changed. \
                 Say which: `sudo stix hub forget {name} --server` or `--desktop`"
            );
            return Err(Error::new(ErrorKind::BadInput, msg));
        }
    };
    if *account == SERVERS && hostname_of(on)? == name {
        return Err(Error::new(ErrorKind::BadInput, format!("{name} is this hub; it can't be forgotten")));
    }
    let (file_gone, removed) = forget_in(on, account, name)?;
    if file_gone {
        say(&format!("removed {}/{name}.vitals", account.files));
    }
    match removed {
        Some(label) => say(&format!("removed the key {label}: {name} can't report again")),
        // After a rename, setup already moved the key to the new name.
        None => say(&format!(
            "no key {}{name} is left: if {name} was renamed, its key moved with it and nothing more \
             is needed; if it still runs as {name}, it reports again (find its key in {})",
            account.label,
            account.keys()
        )),
    }
    say("Clients drop it at their next check.");
    Ok(())
}

fn nobody_of(name: &str, account: Option<&Account>) -> Error {
    let machine = account.map_or("server or desktop", |a| a.machine);
    let label = [&SERVERS, &DESKTOPS].iter().find_map(|a| name.strip_prefix(a.label)).filter(|rest| !rest.is_empty());
    let hint = label.map_or(String::new(), |rest| format!(" ({name} is the label of the key of {rest})"));
    let msg = format!("no {machine} {name} on this hub, no file and no key; check the name as stix shows it{hint}");
    Error::new(ErrorKind::BadInput, msg)
}

/// The labels that a machine's key can have: as setup writes it, and for a server the bare name from
/// before `add-key` checked labels.
fn labels_of(account: &Account, name: &str) -> Vec<String> {
    let mut labels = vec![format!("{}{name}", account.label)];
    // A machine can be called node-red or client-room. As a label that is another one's.
    if *account == SERVERS && !KINDS.iter().any(|kind| name.starts_with(kind)) {
        labels.push(name.to_string());
    }
    labels
}

/// Whether the account has a file or a key of the machine `name`.
fn is_known(on: &Machine, account: &Account, name: &str) -> Result<bool> {
    let keys = read_if_there(&on.at(&account.keys()))?.unwrap_or_default();
    let file = on.at(account.files).join(format!("{name}.vitals"));
    Ok(file.symlink_metadata().is_ok() || labels_of(account, name).iter().any(|l| sshkey::has_label(&keys, l)))
}

/// Removes the file and the key of the machine `name`: returns whether the file was there, and the
/// label of the key. The file is unlinked, never followed.
fn forget_in(on: &Machine, account: &Account, name: &str) -> Result<(bool, Option<String>)> {
    let file = on.at(account.files).join(format!("{name}.vitals"));
    let file_gone = match fs::remove_file(&file) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(Error::from(e)).ctx(|| format!("removing {}", file.display())),
    };
    let auth = on.at(&account.keys());
    let mut keys = read_if_there(&auth)?.unwrap_or_default();
    let mut removed = None;
    for label in labels_of(account, name) {
        let (without, gone) = sshkey::remove_label(&keys, &label);
        keys = without;
        if gone {
            removed = removed.or(Some(label));
        }
    }
    if removed.is_some() {
        write_atomic(&auth, &keys, 0o644)?;
    }
    Ok((file_gone, removed))
}

/// Adds or replaces the line for `key`/`label` in the key list at `auth`.
/// Returns whether a line was replaced. The list stays root-owned and 644.
fn add_key_to(auth: &Path, key: &PublicKey, label: &Label) -> Result<bool> {
    let existing = match fs::read_to_string(auth) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(Error::from(e)).ctx(|| format!("reading {}", auth.display())),
    };
    let (content, replaced) = sshkey::replace_entry(&existing, key, label);
    write_atomic(auth, &content, 0o644)?;
    Ok(replaced)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{real_collector, script};
    use super::*;
    use std::env;
    use std::os::unix::fs::PermissionsExt;

    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHVbXUiys61fp05wWaXvxugz4RjauynH/KfyoN0SgiwC test@host";

    /// A folder that stands for a hub. Its tools are stand-ins, which note how they were called in
    /// `calls`. `install` makes the folders with their mode; their owner is only noted.
    fn scratch(name: &str) -> Machine {
        let root = env::temp_dir().join(format!("stix-hub-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in ["bin", "etc/default", "etc/ssh/sshd_config.d", "var/lib", "var/users"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let on = Machine { root: root.display().to_string() };
        let collector = format!(
            r#"case "$1" in
--settings) {} ;;
'') printf 'ips=10.77.0.1 10.0.0.1\nend=1\n' > "$R/var/server-status/files/thishub.vitals" ;;
esac"#,
            real_collector(&on)
        );
        // What the real one answers with the lock-down; `sshd_adds` holds the admin's lines.
        let sshd = r#"if [ "$1" = -T ]; then
  who="${3#user=}"; who="${who%%,*}"
  awk -v who="$who" '$1 == "Match" { on = $3 == who; next } on { $1 = tolower($1); print }' "$R/etc/ssh/sshd_config.d/stix.conf"
  [ ! -e "$R/sshd_adds" ] || cat "$R/sshd_adds"; exit
fi
cp "$R/etc/ssh/sshd_config.d/stix.conf" "$R/tested"; [ ! -e "$R/sshd_says_no" ] || { echo "bad line" >&2; exit 255; }"#;
        for (tool, does) in [
            ("id", r#"[ "$1" != -Gn ] || echo "$2"; [ -e "$R/var/users/$2" ]"#),
            ("useradd", r#"for name; do :; done; : > "$R/var/users/$name""#),
            ("install", r#"shift 5; mode="$2"; shift 2; mkdir -p "$@" && chmod "$mode" "$@""#),
            ("sshd", sshd),
            ("systemctl", ""),
            ("hostname", "echo thishub"),
            ("ssh-keygen", "echo '256 SHA256:abc root@thishub (ED25519)'"),
            ("collect_vitals.sh", collector.as_str()),
        ] {
            // `stop_at` holds the number of the call that fails.
            let note = format!(
                r#"echo "{tool} $*" >> "$R/calls"
[ ! -e "$R/stop_at" ] || [ "$(wc -l < "$R/calls")" -lt "$(cat "$R/stop_at")" ] || exit 1"#
            );
            script(&on.tool(tool), &format!("R='{}'\n{note}\n{does}", on.root));
        }
        on
    }

    /// The calls since the last time, one line each.
    fn calls(on: &Machine) -> String {
        let calls = fs::read_to_string(on.at("/calls")).unwrap_or_default();
        let _ = fs::remove_file(on.at("/calls"));
        calls.replace(&on.root, "")
    }

    fn text(on: &Machine, path: &str) -> String {
        fs::read_to_string(on.at(path)).unwrap()
    }

    fn mode(on: &Machine, path: &str) -> u32 {
        fs::symlink_metadata(on.at(path)).unwrap().permissions().mode() & 0o7777
    }

    const MADE: &str = "\
collect_vitals.sh --settings
id -u vitals
useradd -r -m -d /var/lib/vitals -s /usr/sbin/nologin vitals
install -d -o root -g vitals -m 750 /var/server-status
install -d -o vitals -g vitals -m 750 /var/server-status/files
install -d -o root -g root -m 755 /etc/stix /etc/stix/authorized_keys
id -u vitals-desktops
useradd -r -m -d /var/lib/vitals-desktops -s /usr/sbin/nologin vitals-desktops
install -d -o root -g vitals-desktops -m 750 /var/desktop-status
install -d -o vitals-desktops -g vitals-desktops -m 750 /var/desktop-status/files
install -d -o root -g root -m 755 /etc/stix /etc/stix/authorized_keys
sshd -t
systemctl try-reload-or-restart ssh
collect_vitals.sh 
collect_vitals.sh --check-web-list
hostname -s
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
sshd -T -C user=vitals,host=10.77.0.1,addr=10.77.0.1,laddr=10.77.0.1,lport=22
id -Gn vitals
sshd -T -C user=vitals-desktops,host=10.77.0.1,addr=10.77.0.1,laddr=10.77.0.1,lport=22
id -Gn vitals-desktops
";

    #[test]
    fn a_new_hub_gets_its_account_folders_and_lock_down() {
        let on = scratch("new");
        make_hub(&on).unwrap();
        assert_eq!(calls(&on), MADE, "in this order: sshd is asked before it is reloaded");
        assert_eq!(text(&on, "/tested"), SSHD_CONF_TEXT, "asked about the new text");
        for (path, want) in [
            ("/var/server-status", 0o750),
            ("/var/server-status/files", 0o750),
            ("/var/desktop-status", 0o750),
            ("/var/desktop-status/files", 0o750),
            ("/etc/stix", 0o755),
            ("/etc/stix/authorized_keys", 0o755),
            ("/etc/stix/authorized_keys/vitals", 0o644),
            ("/etc/stix/authorized_keys/vitals-desktops", 0o644),
            ("/etc/ssh/sshd_config.d/stix.conf", 0o644),
            ("/etc/default/stix", 0o644),
        ] {
            assert_eq!(mode(&on, path), want, "{path}");
        }
        assert_eq!(text(&on, "/etc/ssh/sshd_config.d/stix.conf"), SSHD_CONF_TEXT);
        assert_eq!(text(&on, "/etc/default/stix"), "STIX_ROLE=hub\n");
        assert_eq!(text(&on, "/etc/stix/authorized_keys/vitals"), "");

        // Once more: no account is made, and the keys and files stay. sshd is reloaded all the same,
        // in case the setup before was stopped just before it.
        let kept = [
            ("/etc/stix/authorized_keys/vitals", "a key\n"),
            ("/etc/stix/authorized_keys/vitals-desktops", "another key\n"),
            ("/var/server-status/files/web01.vitals", "a report\n"),
            ("/var/desktop-status/files/web01.vitals", "another report\n"),
        ];
        kept.iter().for_each(|(path, text)| fs::write(on.at(path), text).unwrap());
        make_hub(&on).unwrap();
        let again: String = MADE.split_inclusive('\n').filter(|l| !l.starts_with("useradd")).collect();
        assert_eq!(calls(&on), again);
        kept.iter().for_each(|(path, want)| assert_eq!(text(&on, path), *want));
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// A hub from before there were desktops gets what is missing, and keeps the rest.
    #[test]
    fn an_older_hub_gets_the_desktops_side() {
        let on = scratch("older");
        make_hub(&on).unwrap();
        fs::remove_dir_all(on.at(DESKTOPS.chroot)).unwrap();
        fs::remove_file(on.at(&DESKTOPS.keys())).unwrap();
        fs::remove_file(on.at("/var/users/vitals-desktops")).unwrap();
        let (servers, _) = SSHD_CONF_TEXT.split_once("Match User vitals-desktops").unwrap();
        fs::write(on.at(SSHD_CONF), servers).unwrap();
        fs::write(on.at(&SERVERS.keys()), "a key\n").unwrap();
        fs::write(on.at("/var/server-status/files/web01.vitals"), "a report\n").unwrap();
        calls(&on);

        make_hub(&on).unwrap();
        let without = "useradd -r -m -d /var/lib/vitals -s /usr/sbin/nologin vitals\n";
        assert_eq!(calls(&on), MADE.replace(without, ""));
        assert_eq!(text(&on, SSHD_CONF), SSHD_CONF_TEXT);
        assert_eq!(text(&on, &SERVERS.keys()), "a key\n");
        assert_eq!(text(&on, &DESKTOPS.keys()), "");
        assert_eq!(text(&on, "/var/server-status/files/web01.vitals"), "a report\n");
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// Stopped at any step, the next setup ends where one that was never stopped does.
    #[test]
    fn a_setup_that_was_stopped_is_finished_by_the_next() {
        let on = scratch("stopped");
        // The lines of MADE that make something: each first of its kind, and all that sshd is about.
        for step in [3, 5, 8, 10, 12, 13, 14] {
            for old in ["etc/stix", "var/server-status", "var/desktop-status", "var/users", "etc/default"] {
                let _ = fs::remove_dir_all(on.at("/").join(old));
            }
            let _ = fs::remove_file(on.at(SSHD_CONF));
            for dir in ["/var/users", "/etc/default"] {
                fs::create_dir_all(on.at(dir)).unwrap();
            }
            // The tool of that step fails, and setup with it.
            fs::write(on.at("/stop_at"), step.to_string()).unwrap();
            let _ = make_hub(&on);
            fs::remove_file(on.at("/stop_at")).unwrap();
            let there = fs::read_to_string(on.at(SSHD_CONF)).ok();
            assert!(there.is_none_or(|t| t == SSHD_CONF_TEXT), "step {step}: never half of it");
            calls(&on);
            make_hub(&on).unwrap();
            let calls = calls(&on);
            let (check, load) = (calls.find("sshd -t"), calls.find("systemctl"));
            assert!(check.is_some() && check < load, "step {step}: {calls}");
            assert_eq!(text(&on, SSHD_CONF), SSHD_CONF_TEXT, "step {step}");
            assert_eq!(text(&on, DEFAULT_FILE), "STIX_ROLE=hub\n", "step {step}");
            for account in [&SERVERS, &DESKTOPS] {
                assert!(on.at(account.files).is_dir() && on.at(&account.keys()).is_file(), "step {step}");
            }
        }
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// What sshd doesn't take is never loaded, and the lock-down from before is back.
    #[test]
    fn a_lock_down_that_sshd_refuses_is_undone() {
        let on = scratch("refused");
        let conf = on.at(SSHD_CONF);
        fs::write(on.at("/sshd_says_no"), "").unwrap();
        for old in [None, Some("Match User vitals\n")] {
            if let Some(old) = old {
                fs::write(&conf, old).unwrap();
            }
            let why = make_hub(&on).unwrap_err().to_string();
            assert!(why.contains("the previous state is restored: bad line"), "{why}");
            assert_eq!(fs::read_to_string(&conf).ok().as_deref(), old);
            let calls = calls(&on);
            assert!(calls.contains("sshd -t\n") && !calls.contains("systemctl"), "{calls}");
            assert!(!on.at("/etc/default/stix").exists(), "it isn't a hub yet");
        }
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// The admin's own lines can keep an account out, and stay as they are. Only without the servers'
    /// account does setup fail.
    #[test]
    fn a_hub_whose_ssh_settings_keep_an_account_out() {
        let on = scratch("shut");
        fs::write(on.at("/sshd_adds"), "allowusers admin\nallowusers vitals\n").unwrap();
        make_hub(&on).unwrap();
        assert_eq!(login_of(&on, &SERVERS, "thishub").unwrap(), Login::Works);
        let desktops = login_of(&on, &DESKTOPS, "thishub").unwrap();
        assert!(matches!(&desktops, Login::ShutOut(why) if why.contains("let vitals-desktops log in")), "{desktops:?}");
        fs::write(on.at("/sshd_adds"), "allowusers admin\n").unwrap();
        let why = make_hub(&on).unwrap_err().to_string();
        assert!(why.contains("do not let vitals log in (AllowUsers or a similar line)"), "{why}");
        // Everything is in place all the same, so the next setup finds only that line to ask about.
        assert_eq!(text(&on, DEFAULT_FILE), "STIX_ROLE=hub\n");
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// An older layout kept the files beside the present folder: they go, a link itself and not
    /// what it points to, but a folder that nobody expects stops it. A node is never made a hub.
    #[test]
    fn what_a_hub_finds_in_its_folder() {
        let on = scratch("found");
        fs::create_dir_all(on.at("/var/server-status")).unwrap();
        fs::write(on.at("/var/server-status/old.vitals"), "x").unwrap();
        fs::write(on.at("/kept"), "x").unwrap();
        std::os::unix::fs::symlink(on.at("/kept"), on.at("/var/server-status/link")).unwrap();
        make_hub(&on).unwrap();
        let left: Vec<_> = fs::read_dir(on.at(SERVERS.chroot)).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["files"]);
        assert!(on.at("/kept").exists());
        fs::create_dir(on.at("/var/server-status/mine")).unwrap();
        let why = make_hub(&on).unwrap_err().to_string();
        assert!(why.contains("unexpected folder") && on.at("/var/server-status/mine").exists(), "{why}");
        fs::remove_dir(on.at("/var/server-status/mine")).unwrap();
        // The desktops' folder had no older layout: nothing in it is removed.
        fs::write(on.at("/var/desktop-status/mine"), "x").unwrap();
        let why = make_hub(&on).unwrap_err().to_string();
        assert!(why.contains("unexpected file") && on.at("/var/desktop-status/mine").exists(), "{why}");

        calls(&on);
        fs::write(on.at(DEFAULT_FILE), "STIX_ROLE=node\nSTIX_HUB_HOST=10.77.0.1\n").unwrap();
        let why = make_hub(&on).unwrap_err().to_string();
        assert!(why.contains("a server reporting to 10.77.0.1"), "{why}");
        assert_eq!(calls(&on), "collect_vitals.sh --settings\n", "nothing was done");
        // Nor is a file that can't be read in one way written over.
        fs::write(on.at(DEFAULT_FILE), "export STIX_ROLE=node\n").unwrap();
        let why = make_hub(&on).unwrap_err().to_string();
        assert!(why.contains("'export STIX_ROLE=node'") && why.contains("nothing was changed"), "{why}");
        assert_eq!(calls(&on), "collect_vitals.sh --settings\n");
        assert_eq!(text(&on, DEFAULT_FILE), "export STIX_ROLE=node\n");
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// Both accounts have the lock-down that was tested against a real sshd, plus -P, and each is
    /// locked into a folder of its own.
    #[test]
    fn both_accounts_are_locked_down_alike() {
        let blocks: Vec<&str> = SSHD_CONF_TEXT.split("Match User ").skip(1).collect();
        assert_eq!(blocks.len(), 2);
        for (block, account) in blocks.iter().zip([&SERVERS, &DESKTOPS]) {
            let mut lines: Vec<&str> = block.lines().map(str::trim).collect();
            assert_eq!(lines.remove(0), account.user);
            assert_eq!(lines.remove(1), format!("ChrootDirectory {}", account.chroot));
            assert_eq!(
                lines,
                [
                    "AuthorizedKeysFile /etc/stix/authorized_keys/%u",
                    "ForceCommand internal-sftp -u 0027 -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename",
                    "PasswordAuthentication no",
                    "PermitTTY no",
                    "DisableForwarding yes",
                    "AllowTcpForwarding no",
                    "X11Forwarding no",
                ],
            );
            assert_eq!(account.keys(), format!("/etc/stix/authorized_keys/{}", account.user));
            assert_eq!(format!("{}{}", account.chroot, fetch::REMOTE_DIR), account.files);
        }
        // scp overwrites the old file, then cuts it to length with fsetstat. Blocking that
        // leaves the end of a longer old report behind.
        assert!(!SSHD_CONF_TEXT.contains(",fsetstat"), "fsetstat must stay allowed");
    }

    /// A symlink planted at the temp name must not be
    /// written through, and the key list ends up a plain 644 file.
    #[test]
    fn add_key_never_writes_through_a_planted_temp() {
        let dir = env::temp_dir().join(format!("stix-keys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("secret");
        fs::write(&target, "ROOT SECRET\n").unwrap();
        std::os::unix::fs::symlink(&target, dir.join(".vitals.stix-tmp")).unwrap();
        let auth = dir.join("vitals");
        let key = PublicKey::parse(KEY).unwrap();
        let label = Label::parse("sillyserver1").unwrap();
        assert!(!add_key_to(&auth, &key, &label).unwrap());
        assert_eq!(fs::read_to_string(&target).unwrap(), "ROOT SECRET\n");
        let meta = fs::symlink_metadata(&auth).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.permissions().mode() & 0o777, 0o644);
        assert!(fs::read_to_string(&auth).unwrap().contains("stix:sillyserver1"));
        assert!(add_key_to(&auth, &key, &label).unwrap(), "same label again replaces");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A second key, not the first with another comment.
    const KEY2: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8g";

    /// Adds `key` as `hub add-key` does.
    fn add(on: &Machine, key: &str, label: &str) -> std::result::Result<(), String> {
        let label = registration_label(label).map_err(|e| e.to_string())?;
        add_key(on, &PublicKey::parse(key).unwrap(), &label).map_err(|e| e.to_string())
    }

    /// The labels in the servers' list and in the desktops'.
    fn labels(on: &Machine) -> [Vec<String>; 2] {
        [&SERVERS, &DESKTOPS].map(|a| {
            let list = fs::read_to_string(on.at(&a.keys())).unwrap_or_default();
            list.lines().map(|l| l.rsplit("stix:").next().unwrap().to_string()).collect()
        })
    }

    #[test]
    fn a_key_goes_only_where_it_belongs() {
        let on = scratch("keys");
        assert!(add(&on, KEY, "node-web01").unwrap_err().contains("setup hub"), "no hub yet");
        make_hub(&on).unwrap();
        add(&on, KEY, "node-web01").unwrap();
        assert_eq!(labels(&on), [vec!["node-web01"], vec![]]);
        // The same key on the other side: only once it is gone from the first.
        let why = add(&on, KEY, "desktop-web01").unwrap_err();
        assert!(why.contains("`sudo stix hub forget web01 --server`"), "{why}");
        assert_eq!(labels(&on), [vec!["node-web01"], vec![]], "nothing was changed");
        forget(&on, "web01", None).unwrap();
        add(&on, KEY, "desktop-web01").unwrap();
        assert_eq!(labels(&on), [vec![], vec!["desktop-web01"]]);
        let why = add(&on, KEY, "node-web01").unwrap_err();
        assert!(why.contains("`sudo stix hub forget web01 --desktop`"), "{why}");
        // A client reads both, and again changes nothing.
        for _ in 0..2 {
            add(&on, KEY2, "client-laptop-ann").unwrap();
            assert_eq!(labels(&on), [vec!["client-laptop-ann"], vec!["desktop-web01", "client-laptop-ann"]]);
        }
        // A machine's key is no client's, nor a client's a machine's: each order, each side.
        for label in ["node-pc9", "desktop-pc9"] {
            let why = add(&on, KEY2, label).unwrap_err();
            assert!(why.contains("a client's already, as client-laptop-ann"), "{why}");
            let remove = "`sudo sed -i '/ stix:client-laptop-ann$/d' \
                          /etc/stix/authorized_keys/vitals /etc/stix/authorized_keys/vitals-desktops`";
            assert!(why.contains(remove), "{why}");
        }
        let why = add(&on, KEY, "client-pc1-ann").unwrap_err();
        assert!(why.contains("as desktop-web01") && why.contains("`sudo stix hub forget web01 --desktop`"), "{why}");
        assert_eq!(labels(&on), [vec!["client-laptop-ann"], vec!["desktop-web01", "client-laptop-ann"]]);
        forget(&on, "web01", None).unwrap();
        add(&on, KEY, "node-web01").unwrap();
        let why = add(&on, KEY, "client-pc1-ann").unwrap_err();
        assert!(why.contains("as node-web01") && why.contains("`sudo stix hub forget web01 --server`"), "{why}");
        assert_eq!(labels(&on), [vec!["client-laptop-ann", "node-web01"], vec!["client-laptop-ann"]]);
        // That command does what it says.
        for list in [&SERVERS, &DESKTOPS] {
            let file = on.at(&list.keys()).display().to_string();
            let sed = ["-i", "/ stix:client-laptop-ann$/d", &file];
            assert!(cmd::capture("sed", &sed, None, cmd::SHORT).unwrap().ok());
        }
        assert_eq!(labels(&on), [vec!["node-web01"], vec![]]);
        add(&on, KEY2, "desktop-pc9").unwrap();
        // Keys from before labels were checked, and one without any.
        fs::write(on.at(&DESKTOPS.keys()), "").unwrap();
        for (line, says) in
            [(format!("{KEY} stix:old1"), "hub forget old1 --server"), (KEY.to_string(), "take its line out")]
        {
            fs::write(on.at(&SERVERS.keys()), line + "\n").unwrap();
            let why = add(&on, KEY, "desktop-web01").unwrap_err();
            assert!(why.contains(says), "{why}");
        }
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// After an upgrade of the package, before `setup hub` ran again.
    #[test]
    fn an_older_hub_goes_on_without_desktops() {
        let on = scratch("without");
        make_hub(&on).unwrap();
        fs::remove_file(on.at(&DESKTOPS.keys())).unwrap();
        add(&on, KEY, "node-web01").unwrap();
        add(&on, KEY2, "client-laptop-ann").unwrap();
        assert_eq!(labels(&on)[0], ["node-web01", "client-laptop-ann"]);
        assert!(add(&on, KEY, "desktop-pc1").unwrap_err().contains("run `sudo stix setup hub` first"));
        assert!(!on.at(&DESKTOPS.keys()).exists());
        forget(&on, "web01", None).unwrap();
        assert_eq!(labels(&on)[0], ["client-laptop-ann"]);
        fs::remove_dir_all(&on.root).unwrap();
    }

    #[test]
    fn forget_removes_the_file_and_the_key() {
        let on = scratch("forget");
        make_hub(&on).unwrap();
        let file = |a: &Account, name: &str| on.at(a.files).join(format!("{name}.vitals"));
        let gone = |name: &str, account| forget(&on, name, account).map_err(|e| e.to_string());
        add(&on, KEY, "node-old1").unwrap();
        fs::write(file(&SERVERS, "old1"), "x").unwrap();
        gone("old1", None).unwrap();
        assert!(!file(&SERVERS, "old1").exists());
        assert_eq!(labels(&on)[0], [""; 0]);
        assert!(gone("old1", None).unwrap_err().contains("no server or desktop old1"), "safe to repeat");
        // A symlink in place of another server's file is unlinked, not followed.
        fs::write(on.at("/target"), "KEEP").unwrap();
        std::os::unix::fs::symlink(on.at("/target"), file(&SERVERS, "old2")).unwrap();
        gone("old2", None).unwrap();
        assert!(file(&SERVERS, "old2").symlink_metadata().is_err());
        assert_eq!(text(&on, "/target"), "KEEP");
        // A key added before labels were checked, without `node-`, is found too.
        fs::write(on.at(&SERVERS.keys()), format!("restrict {KEY} stix:old3\n")).unwrap();
        gone("old3", None).unwrap();
        assert_eq!(text(&on, &SERVERS.keys()), "");
        assert_eq!(mode(&on, &SERVERS.keys()), 0o644);
        assert!(gone("thishub", None).unwrap_err().contains("is this hub"));
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// A server and a desktop with one name: stix asks, and takes only the one that is meant.
    #[test]
    fn forget_asks_which_of_two() {
        let on = scratch("two");
        make_hub(&on).unwrap();
        let gone = |name: &str, account| forget(&on, name, account).map_err(|e| e.to_string());
        let both = [vec!["node-pc1".to_string()], vec!["desktop-pc1".to_string()]];
        add(&on, KEY, "node-pc1").unwrap();
        add(&on, KEY2, "desktop-pc1").unwrap();
        let why = gone("pc1", None).unwrap_err();
        assert!(why.contains("--server` or `--desktop`") && labels(&on) == both, "{why}");
        gone("pc1", Some(&DESKTOPS)).unwrap();
        assert_eq!(labels(&on), [both[0].clone(), vec![]]);
        let why = gone("pc1", Some(&DESKTOPS)).unwrap_err();
        assert!(why.contains("no desktop pc1"), "{why}");
        gone("pc1", None).unwrap();
        assert_eq!(labels(&on), [vec![], Vec::<String>::new()]);
        // Its name may be this hub's, and may start like a label.
        add(&on, KEY, "desktop-thishub").unwrap();
        assert!(gone("thishub", Some(&SERVERS)).unwrap_err().contains("is this hub"));
        gone("thishub", Some(&DESKTOPS)).unwrap();
        add(&on, KEY, "desktop-desktop-7").unwrap();
        gone("desktop-7", None).unwrap();
        add(&on, KEY, "desktop-pc2").unwrap();
        assert!(gone("desktop-pc2", None).unwrap_err().contains("the label of the key of pc2"));
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// A name that looks like a label is that machine's own, never the label of another one's key.
    #[test]
    fn forget_a_machine_whose_name_looks_like_a_label() {
        let on = scratch("looks");
        make_hub(&on).unwrap();
        let gone = |name: &str, account| forget(&on, name, account).map_err(|e| e.to_string());
        add(&on, KEY, "node-red").unwrap();
        add(&on, KEY2, "client-room-ann").unwrap();
        let before = labels(&on);
        let why = gone("node-red", Some(&SERVERS)).unwrap_err();
        assert!(why.contains("the label of the key of red"), "{why}");
        assert!(gone("client-room-ann", Some(&SERVERS)).is_err() && labels(&on) == before);
        gone("red", None).unwrap();
        add(&on, KEY, "desktop-client-room").unwrap();
        gone("client-room", Some(&DESKTOPS)).unwrap();
        add(&on, KEY, "node-node-red").unwrap();
        gone("node-red", Some(&SERVERS)).unwrap();
        assert_eq!(labels(&on), [vec!["client-room-ann"], vec!["client-room-ann"]]);
        fs::remove_dir_all(&on.root).unwrap();
    }

    #[test]
    fn forget_arguments() {
        let parse = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(ToString::to_string).collect();
            forget_args(&args).map(|(name, a)| (name.to_string(), a.map(|a| a.machine))).map_err(|e| e.kind())
        };
        assert_eq!(parse(&["web01"]), Ok(("web01".into(), None)));
        assert_eq!(parse(&["web01", "--server"]), Ok(("web01".into(), Some("server"))));
        assert_eq!(parse(&["--desktop", "pc1"]), Ok(("pc1".into(), Some("desktop"))));
        for bad in [&[][..], &["a", "b"], &["--desktop"], &["a", "--desktop", "--server"], &["a", "--force"]] {
            assert_eq!(parse(bad), Err(ErrorKind::Usage), "{bad:?}");
        }
        for bad in ["../x", "node-web01", "client-laptop-ann"] {
            assert_eq!(parse(&[bad]), Err(ErrorKind::BadInput), "{bad}");
        }
        // With the kind said, the name is taken as it is.
        assert_eq!(parse(&["node-red", "--server"]), Ok(("node-red".into(), Some("server"))));
        assert_eq!(parse(&["client-room", "--desktop"]), Ok(("client-room".into(), Some("desktop"))));
        assert_eq!(parse(&["../x", "--desktop"]), Err(ErrorKind::BadInput));
    }

    #[test]
    fn add_key_takes_only_setup_labels() {
        for ok in ["node-sillyserver1", "desktop-pc1", "client-sillyclient-ubuntu", "client-old"] {
            assert!(registration_label(ok).is_ok(), "{ok}");
        }
        for bad in ["sillyserver2", "node-", "desktop-", "client-", "nodes-x", "-node-x", "node x"] {
            assert!(registration_label(bad).is_err(), "{bad}");
        }
    }
}
