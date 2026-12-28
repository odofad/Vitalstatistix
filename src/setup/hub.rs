//! The hub: `stix setup hub`, `stix hub add-key` and `stix hub forget`.

use std::fs;
use std::io;
use std::path::Path;

use super::node::{node_of, run_collector_once, say_web_list_faults};
use super::{
    fingerprint_of, hostname_of, read_if_there, require, run_ok, say, short_hostname, usage, write_atomic, Machine,
    RunBy, DEFAULT_FILE, NODE_DIR, SSHD_CONF, VITALS_USER,
};
use crate::cmd;
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::fetch;
use crate::sshkey::{self, Label, PublicKey};

/// The `vitals` account's chroot: root-owned, so the account sees nothing else.
const CHROOT: &str = "/var/server-status";
/// The vitals files on the hub's own disk, and as the `vitals` account sees them.
const HUB_DIR: &str = "/var/server-status/files";
#[cfg(test)]
const REMOTE_DIR: &str = fetch::REMOTE_DIR;
const VITALS_HOME: &str = "/var/lib/vitals";
/// Root-owned key list for `vitals` (audit S1/S2: the account must not own it).
const KEYS_DIR: &str = "/etc/stix/authorized_keys";
const SSHD: &str = "/usr/sbin/sshd";
const HOST_KEY_PUB: &str = "/etc/ssh/ssh_host_ed25519_key.pub";

/// The sshd block that limits `vitals` to SFTP (docs/PLAN.md, "Hub").
pub const SSHD_CONF_TEXT: &str = "\
# Written by `stix setup hub`. The vitals account may only move files over SFTP,
# inside /var/server-status, with a key list it cannot change. It can't make folders
# or links, rename, delete, or change permissions or times by name either (-P).
# fsetstat stays allowed: scp uses it to cut a file to its new length.
Match User vitals
    AuthorizedKeysFile /etc/stix/authorized_keys/%u
    ChrootDirectory /var/server-status
    ForceCommand internal-sftp -u 0027 -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename
    PasswordAuthentication no
    PermitTTY no
    DisableForwarding yes
    AllowTcpForwarding no
    X11Forwarding no
";

/// `sudo stix setup hub`: the vitals account, its folder, the sshd block, the role.
///
/// # Errors
/// Any failed step, with the tool's own message.
pub fn setup_hub() -> Result<()> {
    require(RunBy::Root, "setup hub")?;
    make_hub(&Machine::this())
}

/// The work of [`setup_hub`].
fn make_hub(on: &Machine) -> Result<()> {
    let default_file = on.at(DEFAULT_FILE);
    if let Some(hub) = node_of(&default_file)? {
        // A node turned hub stops reporting to the real hub (audit A-M4).
        return Err(Error::new(
            ErrorKind::BadInput,
            format!(
                "this machine is a node reporting to {hub}; setup hub would stop that. \
                 To make it the hub instead, remove {DEFAULT_FILE} first"
            ),
        ));
    }
    // Set up before? Then a missing key list is a lost one, not a first run.
    let was_hub = on.at(SSHD_CONF).exists();
    ensure_vitals_user(on)?;
    prepare_chroot(on)?;
    let (node_dir, keys_dir) = (on.at(NODE_DIR), on.at(KEYS_DIR));
    make_folder(on, "root", "root", "755", &[&node_dir, &keys_dir])?;
    let keys = keys_dir.join(VITALS_USER);
    let lost_keys = !keys.exists() && was_hub;
    if !keys.exists() {
        write_atomic(&keys, "", 0o644)?;
    }
    if on.at(VITALS_HOME).join(".ssh/authorized_keys").exists() {
        say(&format!(
            "note: keys in {VITALS_HOME}/.ssh are no longer used; register each machine again \
             (sudo stix hub add-key) so its key is in {}",
            keys.display()
        ));
    }
    say(&format!("vitals account and {HUB_DIR} ready"));
    install_sshd_conf(on)?;
    write_atomic(&default_file, "STIX_ROLE=hub\n", 0o644)?;
    say(&format!("{DEFAULT_FILE}: STIX_ROLE=hub"));
    run_collector_once(on)?;
    say_web_list_faults(on);
    let host = hostname_of(on)?;
    if on.at(HUB_DIR).join(format!("{host}.vitals")).exists() {
        say(&format!("the hub's own file {HUB_DIR}/{host}.vitals is written"));
    }
    let fp = local_fingerprint(on)?;
    say("");
    say(&format!("Hub ready. Host key fingerprint: {fp}"));
    say("Nodes and clients will show this fingerprint and ask you to confirm it.");
    if lost_keys {
        say(&format!("The key list {} was missing, so a new, empty one was made.", keys.display()));
        say("No machine can reach the hub until it registers again. Run on EVERY server and client:");
    } else {
        say("Next:");
    }
    say("on each server:  sudo stix setup node --hub <this hub's address>");
    say("on each client:  stix setup client --hub <this hub's address>");
    Ok(())
}

/// `CHROOT` root-owned (sshd requires it), the data in `HUB_DIR` owned by `vitals`.
/// An older layout kept the files in `CHROOT` itself, owned by `vitals`; once
/// `CHROOT` is root's, nothing the account planted there can be swapped any
/// more, so its old entries are unlinked (never followed).
fn prepare_chroot(on: &Machine) -> Result<()> {
    let (chroot, files) = (on.at(CHROOT), on.at(HUB_DIR));
    make_folder(on, "root", VITALS_USER, "750", &[&chroot])?;
    for entry in fs::read_dir(&chroot).ctx(|| format!("reading {CHROOT}"))? {
        let path = entry.ctx(|| format!("reading {CHROOT}"))?.path();
        let meta = fs::symlink_metadata(&path).ctx(|| format!("checking {}", path.display()))?;
        if path == files && meta.is_dir() {
            continue;
        }
        if meta.is_dir() {
            return Err(Error::new(
                ErrorKind::Command,
                format!("unexpected folder {}; remove it first", path.display()),
            ));
        }
        fs::remove_file(&path).ctx(|| format!("removing {}", path.display()))?;
    }
    make_folder(on, VITALS_USER, VITALS_USER, "750", &[&files])
}

/// Makes these folders, or gives those that are there this owner, group and mode.
fn make_folder(on: &Machine, owner: &str, group: &str, mode: &str, folders: &[&Path]) -> Result<()> {
    let folders: Vec<String> = folders.iter().map(|f| f.display().to_string()).collect();
    let mut args = vec!["-d", "-o", owner, "-g", group, "-m", mode];
    args.extend(folders.iter().map(String::as_str));
    run_ok(&on.tool("install"), &args)
}

fn ensure_vitals_user(on: &Machine) -> Result<()> {
    if cmd::capture(&on.tool("id"), &["-u", VITALS_USER], None, cmd::SHORT)?.ok() {
        return Ok(());
    }
    run_ok(&on.tool("useradd"), &["-r", "-m", "-d", VITALS_HOME, "-s", "/usr/sbin/nologin", VITALS_USER])?;
    say("created the vitals user");
    Ok(())
}

/// Writes `stix.conf`; if `sshd -t` rejects the result, puts the old file back.
fn install_sshd_conf(on: &Machine) -> Result<()> {
    let conf = &on.at(SSHD_CONF);
    let old = read_if_there(conf)?;
    if old.as_deref() == Some(SSHD_CONF_TEXT) {
        say(&format!("{SSHD_CONF} already in place"));
        return Ok(());
    }
    write_atomic(conf, SSHD_CONF_TEXT, 0o644)?;
    let test = cmd::capture(&on.tool(SSHD), &["-t"], None, cmd::SHORT)?;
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
    run_ok(&on.tool("systemctl"), &["try-reload-or-restart", "ssh"])?;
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
    let auth = Path::new(KEYS_DIR).join(VITALS_USER);
    if !auth.is_file() {
        return Err(Error::new(ErrorKind::Command, "no vitals key list here; run `sudo stix setup hub` first"));
    }
    let replaced = add_key_to(&auth, &key, &label)?;
    say(&format!("{} the key for {label}", if replaced { "Replaced" } else { "Added" }));
    Ok(())
}

/// A label `hub add-key` accepts: `node-<host>` or `client-<host>-<user>`, as setup
/// prints them. `hub forget NAME` finds a server's key by `node-NAME`, so a bare label
/// would hide a key from it.
///
/// # Errors
/// [`ErrorKind::BadInput`] for any other label.
fn registration_label(s: &str) -> Result<Label> {
    let label = Label::parse(s)?;
    let rest = label.as_str().strip_prefix("node-").or_else(|| label.as_str().strip_prefix("client-"));
    if rest.is_none_or(str::is_empty) {
        return Err(Error::new(
            ErrorKind::BadInput,
            format!("the label must be node-<hostname> or client-<hostname>-<user>, as setup prints it, not {label}"),
        ));
    }
    Ok(label)
}

/// `sudo stix hub forget <name>`: a retired server's file and its node key go, so
/// it drops off every client at their next check and can't report again.
///
/// # Errors
/// [`ErrorKind::Usage`] or [`ErrorKind::BadInput`] for the argument, or a failing file step.
pub fn hub_forget(args: &[String]) -> Result<()> {
    let [name] = args else {
        return Err(usage("hub forget needs exactly one argument: the server's name as the Servers pane shows it"));
    };
    require(RunBy::Root, "hub forget")?;
    if !fetch::safe_name(name) {
        return Err(Error::new(ErrorKind::BadInput, format!("bad server name {name:?}")));
    }
    if name.starts_with("node-") || name.starts_with("client-") {
        // A label, not a server name: `forget client-x` would revoke a client (audit A-M7).
        return Err(Error::new(
            ErrorKind::BadInput,
            format!("give the server's name as the Servers pane shows it, not a key label ({name})"),
        ));
    }
    let auth = Path::new(KEYS_DIR).join(VITALS_USER);
    if !auth.is_file() {
        return Err(Error::new(ErrorKind::Command, "no vitals key list here; run this on the hub"));
    }
    if short_hostname()? == *name {
        return Err(Error::new(ErrorKind::BadInput, format!("{name} is this hub; it can't be forgotten")));
    }
    let (file_gone, removed) = forget_in(Path::new(HUB_DIR), &auth, name)?;
    match (file_gone, removed) {
        (false, None) => Err(Error::new(
            ErrorKind::BadInput,
            format!("no file and no key node-{name} on this hub; check the name as the Servers pane shows it"),
        )),
        (true, None) => {
            // After a rename, setup already moved the key to the new name (audit A-M7).
            say(&format!("removed {HUB_DIR}/{name}.vitals"));
            say(&format!(
                "no key node-{name} is left: if {name} was renamed, its key moved with it and nothing more \
                 is needed; if it still runs as {name}, it reports again (find its key in {})",
                auth.display()
            ));
            say("Clients drop it at their next check.");
            Ok(())
        }
        (_, Some(label)) => {
            if file_gone {
                say(&format!("removed {HUB_DIR}/{name}.vitals"));
            }
            say(&format!("removed the key {label}: {name} can't report again"));
            say("Clients drop it at their next check.");
            Ok(())
        }
    }
}

/// The work of [`hub_forget`] in `dir` and the key list `auth`: returns whether the
/// file and the key were there. The file is unlinked, never followed.
fn forget_in(dir: &Path, auth: &Path, name: &str) -> Result<(bool, Option<String>)> {
    let file = dir.join(format!("{name}.vitals"));
    let file_gone = match fs::remove_file(&file) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(Error::from(e)).ctx(|| format!("removing {}", file.display())),
    };
    let existing = fs::read_to_string(auth).ctx(|| format!("reading {}", auth.display()))?;
    // `node-NAME` as setup writes it; a bare `NAME` from before add-key checked labels.
    let node = format!("node-{name}");
    let (content, by_node) = sshkey::remove_label(&existing, &node);
    let (content, by_bare) = sshkey::remove_label(&content, name);
    let removed = if by_node {
        Some(node)
    } else if by_bare {
        Some(name.to_string())
    } else {
        None
    };
    if removed.is_some() {
        write_atomic(auth, &content, 0o644)?;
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
        for (tool, does) in [
            ("id", r#"[ -e "$R/var/users/$2" ]"#),
            ("useradd", r#"for name; do :; done; : > "$R/var/users/$name""#),
            ("install", r#"shift 5; mode="$2"; shift 2; mkdir -p "$@" && chmod "$mode" "$@""#),
            // What it would read, as it is then.
            (
                "sshd",
                r#"cp "$R/etc/ssh/sshd_config.d/stix.conf" "$R/tested"; [ ! -e "$R/sshd_says_no" ] || { echo "bad line" >&2; exit 255; }"#,
            ),
            ("systemctl", ""),
            ("hostname", "echo thishub"),
            ("ssh-keygen", "echo '256 SHA256:abc root@thishub (ED25519)'"),
            ("collect_vitals.sh", r#"[ $# -gt 0 ] || echo end=1 > "$R/var/server-status/files/thishub.vitals""#),
        ] {
            let note = format!(r#"echo "{tool} $*" | sed "s|$R||g" >> "$R/calls""#);
            let path = root.join("bin").join(tool);
            // Written by another process: while this one has it open, a tool that another test starts
            // could inherit that, and then it can't be run ("Text file busy").
            let text = format!("#!/bin/sh\nR='{}'\n{note}\n{does}\n", on.root);
            let write = ["-c", r#"cat > "$0" && chmod 755 "$0""#, path.to_str().unwrap()];
            assert!(cmd::capture("sh", &write, Some(&text), cmd::SHORT).unwrap().ok());
        }
        on
    }

    /// The calls since the last time, one line each.
    fn calls(on: &Machine) -> String {
        let calls = fs::read_to_string(on.at("/calls")).unwrap_or_default();
        let _ = fs::remove_file(on.at("/calls"));
        calls
    }

    fn text(on: &Machine, path: &str) -> String {
        fs::read_to_string(on.at(path)).unwrap()
    }

    fn mode(on: &Machine, path: &str) -> u32 {
        fs::symlink_metadata(on.at(path)).unwrap().permissions().mode() & 0o7777
    }

    const MADE: &str = "\
id -u vitals
useradd -r -m -d /var/lib/vitals -s /usr/sbin/nologin vitals
install -d -o root -g vitals -m 750 /var/server-status
install -d -o vitals -g vitals -m 750 /var/server-status/files
install -d -o root -g root -m 755 /etc/stix /etc/stix/authorized_keys
sshd -t
systemctl try-reload-or-restart ssh
collect_vitals.sh 
collect_vitals.sh --check-web-list
hostname -s
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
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
            ("/etc/stix", 0o755),
            ("/etc/stix/authorized_keys", 0o755),
            ("/etc/stix/authorized_keys/vitals", 0o644),
            ("/etc/ssh/sshd_config.d/stix.conf", 0o644),
            ("/etc/default/stix", 0o644),
        ] {
            assert_eq!(mode(&on, path), want, "{path}");
        }
        assert_eq!(text(&on, "/etc/ssh/sshd_config.d/stix.conf"), SSHD_CONF_TEXT);
        assert_eq!(text(&on, "/etc/default/stix"), "STIX_ROLE=hub\n");
        assert_eq!(text(&on, "/etc/stix/authorized_keys/vitals"), "");

        // Once more: no account is made, sshd is left alone, and the keys and files stay.
        fs::write(on.at("/etc/stix/authorized_keys/vitals"), "a key\n").unwrap();
        fs::write(on.at("/var/server-status/files/web01.vitals"), "a report\n").unwrap();
        make_hub(&on).unwrap();
        let again: String = MADE
            .split_inclusive('\n')
            .filter(|l| !["useradd", "sshd", "systemctl"].iter().any(|t| l.starts_with(t)))
            .collect();
        assert_eq!(calls(&on), again);
        assert_eq!(text(&on, "/etc/stix/authorized_keys/vitals"), "a key\n");
        assert_eq!(text(&on, "/var/server-status/files/web01.vitals"), "a report\n");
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
        let left: Vec<_> = fs::read_dir(on.at(CHROOT)).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["files"]);
        assert!(on.at("/kept").exists());
        fs::create_dir(on.at("/var/server-status/mine")).unwrap();
        let why = make_hub(&on).unwrap_err().to_string();
        assert!(why.contains("unexpected folder") && on.at("/var/server-status/mine").exists(), "{why}");

        calls(&on);
        fs::write(on.at(DEFAULT_FILE), "STIX_ROLE=node\nSTIX_HUB_HOST=10.77.0.1\n").unwrap();
        let why = make_hub(&on).unwrap_err().to_string();
        assert!(why.contains("a node reporting to 10.77.0.1"), "{why}");
        assert_eq!(calls(&on), "", "nothing was done");
        fs::remove_dir_all(&on.root).unwrap();
    }

    #[test]
    fn sshd_block_matches_the_tested_one() {
        // The lock-down that was tested against a real sshd, plus -P.
        for line in [
            "Match User vitals",
            "    ForceCommand internal-sftp -u 0027 -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename",
            "    PasswordAuthentication no",
            "    PermitTTY no",
            "    AllowTcpForwarding no",
            "    X11Forwarding no",
        ] {
            assert!(SSHD_CONF_TEXT.lines().any(|l| l == line), "missing {line:?}");
        }
    }

    /// Regression for audit S1: a symlink planted at the temp name must not be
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

    #[test]
    fn sshd_block_confines_vitals() {
        for line in [
            "AuthorizedKeysFile /etc/stix/authorized_keys/%u",
            "ChrootDirectory /var/server-status",
            "ForceCommand internal-sftp -u 0027 -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename",
            "DisableForwarding yes",
        ] {
            assert!(SSHD_CONF_TEXT.contains(line), "{line}");
        }
        assert_eq!(format!("{KEYS_DIR}/{VITALS_USER}"), "/etc/stix/authorized_keys/vitals");
        // scp overwrites the old file, then cuts it to length with fsetstat. Blocking that
        // leaves the end of a longer old report behind.
        let force = SSHD_CONF_TEXT.lines().find(|l| l.contains("ForceCommand")).unwrap();
        let denied = force.split("-P ").nth(1).unwrap();
        assert!(!denied.split(',').any(|op| op == "fsetstat"), "fsetstat must stay allowed");
        assert_eq!(format!("{CHROOT}{REMOTE_DIR}"), HUB_DIR);
    }

    #[test]
    fn forget_removes_the_file_and_the_node_key() {
        let dir = env::temp_dir().join(format!("stix-forget-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let auth = dir.join("vitals");
        let key = PublicKey::parse(KEY).unwrap();
        add_key_to(&auth, &key, &Label::parse("node-old1").unwrap()).unwrap();
        fs::write(dir.join("old1.vitals"), "x").unwrap();
        // A symlink in place of another server's file is unlinked, not followed.
        let target = dir.join("target");
        fs::write(&target, "KEEP").unwrap();
        std::os::unix::fs::symlink(&target, dir.join("old2.vitals")).unwrap();
        assert_eq!(forget_in(&dir, &auth, "old1").unwrap(), (true, Some("node-old1".to_string())));
        assert!(!dir.join("old1.vitals").exists());
        assert!(!fs::read_to_string(&auth).unwrap().contains("node-old1"));
        assert_eq!(forget_in(&dir, &auth, "old1").unwrap(), (false, None), "safe to repeat");
        assert_eq!(forget_in(&dir, &auth, "old2").unwrap(), (true, None));
        // A key added before labels were checked, without `node-`, is found too.
        add_key_to(&auth, &key, &Label::parse("old3").unwrap()).unwrap();
        assert_eq!(forget_in(&dir, &auth, "old3").unwrap(), (false, Some("old3".to_string())), "says which label went");
        assert_eq!(fs::read_to_string(&target).unwrap(), "KEEP");
        assert_eq!(fs::metadata(&auth).unwrap().permissions().mode() & 0o777, 0o644);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn add_key_takes_only_setup_labels() {
        for ok in ["node-sillyserver1", "client-sillyclient-ubuntu", "client-old"] {
            assert!(registration_label(ok).is_ok(), "{ok}");
        }
        for bad in ["sillyserver2", "node-", "client-", "nodes-x", "-node-x", "node x"] {
            assert!(registration_label(bad).is_err(), "{bad}");
        }
    }
}
