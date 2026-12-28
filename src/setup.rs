//! The setup commands: `stix setup hub|node|client`, `stix hub add-key` and `stix hub forget`.
//!
//! Each machine is set up where it stands (docs/PLAN.md, "Setup commands").
//! Every step is safe to repeat. Passwords are only typed into `ssh` and `sudo`
//! prompts; stix never reads, stores or passes one (rulebook §16).

use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::cmd;
use crate::config::{self, quoted, Found, Purpose};
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::fetch::{self, ConfigLine};
use crate::private::{self, shown};
use crate::smart;
use crate::sshkey::{self, Label, PublicKey};

/// Where the collector is installed (by the package, or `scripts/install-from-git.sh`).
pub const COLLECTOR: &str = "/usr/lib/stix/collect_vitals.sh";
/// A machine's own list of web pages (`WEB_LIST` in the collector).
const WEB_LIST: &str = "/etc/stix/web_addresses";
const DEFAULT_FILE: &str = "/etc/default/stix";
/// The `vitals` account's chroot: root-owned, so the account sees nothing else.
const CHROOT: &str = "/var/server-status";
/// The vitals files on the hub's own disk, and as the `vitals` account sees them.
const HUB_DIR: &str = "/var/server-status/files";
#[cfg(test)]
const REMOTE_DIR: &str = fetch::REMOTE_DIR;
const VITALS_USER: &str = "vitals";
const VITALS_HOME: &str = "/var/lib/vitals";
/// Root-owned key list for `vitals` (audit S1/S2: the account must not own it).
const KEYS_DIR: &str = "/etc/stix/authorized_keys";
const SSHD: &str = "/usr/sbin/sshd";
const SSHD_CONF: &str = "/etc/ssh/sshd_config.d/stix.conf";
const HOST_KEY_PUB: &str = "/etc/ssh/ssh_host_ed25519_key.pub";
const NODE_DIR: &str = "/etc/stix";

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

/// Which kind of machine is joining the hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A monitored server: root, key in `/etc/stix`, collector scheduled.
    Node,
    /// A machine that runs the dashboard: normal user, key in `~/.config/stix`.
    Client,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Role::Node => "node",
            Role::Client => "client",
        }
    }
}

/// Options for `setup node` and `setup client`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct JoinOpts {
    /// Hub address; asked for when missing.
    pub hub: Option<String>,
    /// Admin user on the hub; asked for when missing and needed.
    pub admin: Option<String>,
    /// Expected hub host-key fingerprint; skips the confirmation prompt.
    pub fingerprint: Option<String>,
    /// Skip registering over SSH; print the hub command instead.
    pub no_ssh: bool,
}

/// Files a joining machine keeps.
struct Paths {
    dir: PathBuf,
    key: PathBuf,
    known_hosts: PathBuf,
}

impl Paths {
    fn for_role(role: Role) -> Result<Self> {
        let dir = match role {
            Role::Node => PathBuf::from(NODE_DIR),
            Role::Client => home()?.join(".config/stix"),
        };
        let key = dir.join(match role {
            Role::Node => "node_key",
            Role::Client => "id_ed25519",
        });
        Ok(Self { known_hosts: dir.join("known_hosts"), key, dir })
    }
}

// --- option parsing and validation ------------------------------------------

/// Parses `--hub ADDR --admin USER --fingerprint FP --no-ssh` (also `--opt=value`).
///
/// # Errors
/// [`ErrorKind::Usage`] for unknown options or a missing value;
/// [`ErrorKind::BadInput`] for a value that fails validation.
pub fn parse_join_opts(args: &[String]) -> Result<JoinOpts> {
    let mut opts = JoinOpts::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (arg.as_str(), None),
        };
        if name == "--no-ssh" && inline.is_none() {
            opts.no_ssh = true;
            continue;
        }
        let mut value =
            || inline.clone().or_else(|| it.next().cloned()).ok_or_else(|| usage(format!("{name} needs a value")));
        match name {
            "--hub" => opts.hub = Some(validate_host(&value()?)?.to_string()),
            "--admin" => opts.admin = Some(validate_user(&value()?)?.to_string()),
            "--fingerprint" => opts.fingerprint = Some(validate_fingerprint(&value()?)?.to_string()),
            _ => return Err(usage(format!("unknown option {arg}"))),
        }
    }
    Ok(opts)
}

/// Accepts an IPv6 address, or a host name / IPv4 address: dot-separated
/// labels of `[A-Za-z0-9-]`, 1 to 63 long, not starting or ending with `-`.
///
/// # Errors
/// [`ErrorKind::BadInput`] otherwise.
pub fn validate_host(s: &str) -> Result<&str> {
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let ok = if s.contains(':') {
        s.parse::<std::net::Ipv6Addr>().is_ok()
    } else {
        s.len() <= HOST_MAX && s.split('.').all(label)
    };
    if ok {
        Ok(s)
    } else {
        Err(Error::new(ErrorKind::BadInput, format!("bad hub address {}", quoted(s))))
    }
}

/// `host` as scp wants it in `user@host:path`: an IPv6 address in brackets.
pub fn scp_host(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// Accepts a login name: starts with a lowercase letter or `_`, then `[a-z0-9_-]`.
///
/// # Errors
/// [`ErrorKind::BadInput`] otherwise.
pub fn validate_user(s: &str) -> Result<&str> {
    let mut chars = s.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_');
    let rest_ok = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'));
    if first_ok && rest_ok && s.len() <= 32 {
        Ok(s)
    } else {
        Err(Error::new(ErrorKind::BadInput, format!("bad user name {}", quoted(s))))
    }
}

/// Accepts an OpenSSH fingerprint: `SHA256:` followed by unpadded base64.
///
/// # Errors
/// [`ErrorKind::BadInput`] otherwise.
pub fn validate_fingerprint(s: &str) -> Result<&str> {
    let body = s.strip_prefix("SHA256:").unwrap_or("");
    if body.len() >= 40 && body.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/')) {
        Ok(s)
    } else {
        Err(Error::new(
            ErrorKind::BadInput,
            format!("bad fingerprint {s:?}: expected SHA256:... as ssh-keygen -l prints it"),
        ))
    }
}

// --- hub ----------------------------------------------------------------------

/// `sudo stix setup hub`: the vitals account, its folder, the sshd block, the role.
///
/// # Errors
/// Any failed step, with the tool's own message.
pub fn setup_hub() -> Result<()> {
    require_root(true, "setup hub")?;
    if let Some(hub) = node_of(Path::new(DEFAULT_FILE))? {
        // A node turned hub stops reporting to the real hub (audit A-M4).
        return Err(Error::new(
            ErrorKind::BadInput,
            format!(
                "this machine is a node reporting to {hub}; setup hub would stop that. \
                 To make it the hub instead, remove {DEFAULT_FILE} first"
            ),
        ));
    }
    // Set up before? Then a missing key list is a lost one, not a first run (MU-10).
    let was_hub = Path::new(SSHD_CONF).exists();
    ensure_vitals_user()?;
    prepare_chroot()?;
    run_ok("install", &["-d", "-o", "root", "-g", "root", "-m", "755", NODE_DIR, KEYS_DIR])?;
    let keys = Path::new(KEYS_DIR).join(VITALS_USER);
    let lost_keys = !keys.exists() && was_hub;
    if !keys.exists() {
        write_atomic(&keys, "", 0o644)?;
    }
    if Path::new(VITALS_HOME).join(".ssh/authorized_keys").exists() {
        say(&format!(
            "note: keys in {VITALS_HOME}/.ssh are no longer used; register each machine again \
             (sudo stix hub add-key) so its key is in {}",
            keys.display()
        ));
    }
    say(&format!("vitals account and {HUB_DIR} ready"));
    install_sshd_conf()?;
    write_atomic(Path::new(DEFAULT_FILE), "STIX_ROLE=hub\n", 0o644)?;
    say(&format!("{DEFAULT_FILE}: STIX_ROLE=hub"));
    run_collector_once()?;
    say_web_list_faults();
    let host = short_hostname()?;
    if Path::new(HUB_DIR).join(format!("{host}.vitals")).exists() {
        say(&format!("the hub's own file {HUB_DIR}/{host}.vitals is written"));
    }
    let fp = local_fingerprint()?;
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
fn prepare_chroot() -> Result<()> {
    run_ok("install", &["-d", "-o", "root", "-g", VITALS_USER, "-m", "750", CHROOT])?;
    let files = Path::new(HUB_DIR);
    for entry in fs::read_dir(CHROOT).ctx(|| format!("reading {CHROOT}"))? {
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
    run_ok("install", &["-d", "-o", VITALS_USER, "-g", VITALS_USER, "-m", "750", HUB_DIR])
}

fn ensure_vitals_user() -> Result<()> {
    if cmd::capture("id", &["-u", VITALS_USER], None, cmd::SHORT)?.ok() {
        return Ok(());
    }
    run_ok("useradd", &["-r", "-m", "-d", VITALS_HOME, "-s", "/usr/sbin/nologin", VITALS_USER])?;
    say("created the vitals user");
    Ok(())
}

/// Writes `stix.conf`; if `sshd -t` rejects the result, puts the old file back.
fn install_sshd_conf() -> Result<()> {
    let conf = Path::new(SSHD_CONF);
    let old = read_if_there(conf)?;
    if old.as_deref() == Some(SSHD_CONF_TEXT) {
        say(&format!("{SSHD_CONF} already in place"));
        return Ok(());
    }
    write_atomic(conf, SSHD_CONF_TEXT, 0o644)?;
    let test = cmd::capture(SSHD, &["-t"], None, cmd::SHORT)?;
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
    run_ok("systemctl", &["try-reload-or-restart", "ssh"])?;
    say(&format!("{SSHD_CONF} written, checked with sshd -t, sshd reloaded"));
    Ok(())
}

fn local_fingerprint() -> Result<String> {
    let r = cmd::capture("ssh-keygen", &["-lf", HOST_KEY_PUB], None, cmd::SHORT)?;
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
    require_root(true, "hub add-key")?;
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
/// would hide a key from it (PPA test of 0.1.1, bug 3).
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
    require_root(true, "hub forget")?;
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

// --- node and client ------------------------------------------------------------

/// `sudo stix setup node` / `stix setup client`: trust the hub, make a key,
/// register it, write the config, prove it works.
///
/// # Errors
/// Any failed step; a failed registration also prints the command to run on the hub.
pub fn join(role: Role, opts: &JoinOpts) -> Result<()> {
    require_root(role == Role::Node, &format!("setup {}", role.as_str()))?;
    if role == Role::Node && !Path::new(COLLECTOR).exists() {
        return Err(not_installed());
    }
    if role == Role::Node && is_hub(Path::new(DEFAULT_FILE), Path::new(SSHD_CONF)) {
        // Turning the hub into a node locked every machine out (PPA test of 0.1.1, bug 1).
        return Err(Error::new(
            ErrorKind::BadInput,
            "this machine is the hub, and the hub already reports on itself; \
             to watch from here, run `stix setup client` as your normal user",
        ));
    }
    if role == Role::Client {
        // Before anything is asked or changed.
        old_config(&client_config()?).ctx(|| "nothing was changed".to_string())?;
    }
    let hub = match &opts.hub {
        Some(h) => h.clone(),
        None => validate_host(&ask("Hub address (its WireGuard IP or name)")?)?.to_string(),
    };
    // A client's label names its user too, so two users on one machine don't replace
    // each other's key (audit A-M8).
    let label = match role {
        Role::Node => Label::parse(&format!("node-{}", short_hostname()?))?,
        Role::Client => Label::parse(&format!("client-{}-{}", short_hostname()?, current_user()?))?,
    };
    let paths = Paths::for_role(role)?;
    // A client's folder is private. /etc/stix stays 755: it also holds the hub's key
    // list on a hub, which sshd reads as `vitals`; the node key itself is 600.
    ensure_dir(&paths.dir, if role == Role::Node { 0o755 } else { 0o700 })?;
    let key = ensure_key(&paths.key, &label)?;
    trust_hub(&hub, &paths.known_hosts, opts.fingerprint.as_deref())?;
    write_role_config(role, &hub)?;
    if let Some(hint) = (role == Role::Node).then(smart::hint).flatten() {
        say(hint);
    }
    if role == Role::Node {
        say_web_list_faults();
    }
    let hub_cmd = format!("sudo stix hub add-key '{key}' {label}");
    if opts.no_ssh {
        say("Skipping registration (--no-ssh). To finish, run this one line on the hub:");
        say(&manual_step(&hub_cmd, role));
        return Ok(());
    }
    let admin = match &opts.admin {
        Some(a) => a.clone(),
        None => validate_user(&ask(&format!("Admin user on {hub} (one who can sudo)"))?)?.to_string(),
    };
    let status = register(&hub, &admin, &paths.known_hosts, &hub_cmd)?;
    if !status.success() {
        // Everything else is in place; only the key is missing on the hub, so say how to
        // finish (testbed PPA run, 19 Dec 2026). Which advice depends on who refused:
        // ssh itself (255) or the command on the hub (0.1.3 testbed run, MU-03).
        say("");
        for line in registration_failure(status.code() == Some(255), &admin) {
            say(line.as_str());
        }
        say(&manual_step(&hub_cmd, role));
        say("Next time, `--no-ssh` skips the login and prints this line straight away.");
        return Err(Error::new(ErrorKind::Command, format!("ssh {admin}@{hub} exited with {status}")));
    }
    match role {
        Role::Node => prove_delivery()?,
        Role::Client => test_pull()?,
    }
    say(&format!("{} {label} joined the hub at {hub}.", if role == Role::Node { "Node" } else { "Client" }));
    Ok(())
}

fn ensure_key(path: &Path, label: &Label) -> Result<PublicKey> {
    if !path.exists() {
        let comment = format!("stix:{label}");
        let p = path.to_string_lossy();
        run_ok("ssh-keygen", &["-q", "-t", "ed25519", "-N", "", "-C", &comment, "-f", &p])?;
        say(&format!("created key {}", shown(path)));
    }
    let pub_path = path.with_extension("pub");
    let line = fs::read_to_string(&pub_path).ctx(|| format!("reading {}", shown(&pub_path)))?;
    PublicKey::parse(&line).ctx(|| shown(&pub_path))
}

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

/// Why `ssh-keyscan` got nothing: a plain connection to port 22 says what the network
/// does (refused, timed out, no route), which `ssh-keyscan` keeps to itself.
fn why_no_ssh(hub: &str, keyscan_err: &str) -> String {
    use std::net::{TcpStream, ToSocketAddrs};
    let target = if hub.contains(':') { format!("[{hub}]:22") } else { format!("{hub}:22") };
    let addrs = match target.to_socket_addrs() {
        Ok(a) => a.collect::<Vec<_>>(),
        Err(e) => return format!("can't resolve {hub}: {e}"),
    };
    let Some(addr) = addrs.first() else { return format!("can't resolve {hub}") };
    match TcpStream::connect_timeout(addr, std::time::Duration::from_secs(5)) {
        Err(e) => format!("can't connect to port 22: {e}"),
        Ok(_) if keyscan_err.is_empty() => "port 22 answers, but sshd offered no ed25519 host key".into(),
        Ok(_) => format!("port 22 answers, but: {keyscan_err}"),
    }
}

/// Fetches the hub's ed25519 host key, has it confirmed, saves it as `known_hosts`.
fn trust_hub(hub: &str, known_hosts: &Path, expected: Option<&str>) -> Result<()> {
    let scan = cmd::capture("ssh-keyscan", &["-T", "10", "-t", "ed25519", hub], None, cmd::NETWORK)?;
    let lines = keyscan_lines(&scan.stdout);
    if lines.is_empty() {
        return Err(Error::new(
            ErrorKind::Command,
            format!("no ed25519 host key from {hub}: {}", why_no_ssh(hub, &scan.stderr_line())),
        ));
    }
    let fp_run = cmd::capture("ssh-keygen", &["-lf", "-"], Some(&lines), cmd::SHORT)?;
    let fp = fingerprint_of(&fp_run.stdout)
        .ok_or_else(|| Error::new(ErrorKind::Command, format!("cannot fingerprint {hub}'s host key")))?;
    match expected {
        Some(want) if want == fp => say(&format!("hub host key {fp} matches --fingerprint")),
        Some(want) => {
            return Err(Error::new(
                ErrorKind::BadInput,
                format!("{hub}'s host key is {fp}, not {want}; not trusting it"),
            ))
        }
        None => {
            say(&format!("The hub {hub} has host key {fp}"));
            confirm("Does this match the fingerprint `sudo stix setup hub` printed? Type yes to trust it")?;
        }
    }
    write_atomic(known_hosts, &lines, 0o644)?;
    say(&format!("saved the hub's host key to {}", shown(known_hosts)));
    Ok(())
}

pub(super) fn client_config() -> Result<PathBuf> {
    Ok(home()?.join(".config/stix/config"))
}

fn write_role_config(role: Role, hub: &str) -> Result<()> {
    match role {
        Role::Node => {
            write_atomic(Path::new(DEFAULT_FILE), &render_node_default(hub), 0o644)?;
            say(&format!("{DEFAULT_FILE}: STIX_ROLE=node, STIX_HUB_HOST={hub}"));
        }
        Role::Client => {
            // Looked at again: the questions in between may have taken a while.
            let (path, old) = old_config(&client_config()?)?;
            write_atomic(&path, &render_client_config(&old, hub), 0o600)?;
            say(&format!("{}: hub={hub}", shown(&path)));
            if has_own_lines(&old) {
                say("kept its comments and expect= lines");
            }
        }
    }
    Ok(())
}

/// Runs the hub's `add-key` over an interactive SSH session as the admin user.
fn register(hub: &str, admin: &str, known_hosts: &Path, hub_cmd: &str) -> Result<std::process::ExitStatus> {
    say(&format!("Registering the key on {hub} as {admin}; ssh and sudo may ask for {admin}'s password."));
    let target = format!("{admin}@{hub}");
    let args = registration_args(known_hosts, &target, hub_cmd, cmd::stdin_is_terminal());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    cmd::interactive("ssh", &args, cmd::INTERACTIVE)
}

/// What to say when registering failed. ssh exits 255 when it could not log in at all;
/// any other failure is the command on the hub (sudo, or `hub add-key`), which has
/// already printed its own reason.
fn registration_failure(login_failed: bool, admin: &str) -> Vec<String> {
    if login_failed {
        vec![
            format!("Could not log in to the hub as {admin} (a hub that accepts only SSH keys does this)."),
            "Everything else is set up. To finish, run this one line on the hub as an admin:".to_string(),
        ]
    } else {
        vec![
            "The hub was reached, but adding the key there failed; its reason is on the lines above.".to_string(),
            "If it says to run `sudo stix setup hub`, do that on the hub first, then run this setup again.".to_string(),
            "Otherwise everything else is set up. To finish, run this one line on the hub as an admin:".to_string(),
        ]
    }
}

/// Says which lines of this machine's own list of web pages are skipped, and why. No reason to stop:
/// that list is a directory, so a check that fails says nothing either.
pub(super) fn say_web_list_faults() {
    if let Ok(r) = cmd::capture(COLLECTOR, &["--check-web-list"], None, cmd::SHORT) {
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

/// One real check with the new config: the same fetch, lock and folders as `stix`
/// and `stix status` use (audit A-M10).
pub(super) fn test_pull() -> Result<()> {
    let paths = crate::check::paths_from_env()?;
    let cfg = fetch::load_config(&paths)?;
    // All files are written and the key is on the hub, so nothing is lost by ending here.
    let signals = crate::signals::Signals::stop_the_tools().ok();
    let checked = crate::check::run(&cfg, &paths);
    signals.iter().for_each(crate::signals::Signals::follow);
    let c = checked?;
    if let Some(e) = &c.fetched.hub_error {
        return Err(Error::new(ErrorKind::Command, format!("test fetch failed: {}", e.detail())));
    }
    let n = c.fetched.servers.len();
    if n == 0 {
        say("test fetch reached the hub; it has no vitals files yet");
    } else {
        say(&format!("test fetch worked: {n} server(s) on the hub; run `stix` to see them"));
    }
    Ok(())
}

/// The hub command on a line of its own (no indent, blank lines around, so it copies
/// cleanly even when the terminal wraps it), then how to check from here.
fn manual_step(hub_cmd: &str, role: Role) -> String {
    let check = match role {
        Role::Node => format!("Then check delivery here with: sudo {COLLECTOR}"),
        Role::Client => "Then run `stix status` here.".to_string(),
    };
    format!("\n{hub_cmd}\n\n{check}")
}

// --- pure helpers (unit-tested) ----------------------------------------------

/// The `ssh` arguments for registering a key. `-t` (a terminal on the hub, so
/// `sudo` can prompt) only when we have a terminal ourselves; without one, `ssh`
/// would warn and `sudo` could not prompt anyway.
pub fn registration_args(known_hosts: &Path, target: &str, hub_cmd: &str, tty: bool) -> Vec<String> {
    let mut args = Vec::new();
    if tty {
        args.push("-t".to_string());
    }
    args.extend([
        "-o".to_string(),
        format!("UserKnownHostsFile=\"{}\"", known_hosts.display()),
        "-o".to_string(),
        "GlobalKnownHostsFile=/dev/null".to_string(),
        "-o".to_string(),
        "StrictHostKeyChecking=yes".to_string(),
        target.to_string(),
        hub_cmd.to_string(),
    ]);
    args
}

/// `/etc/default/stix` for a node.
pub(super) fn render_node_default(hub: &str) -> String {
    format!("STIX_ROLE=node\nSTIX_HUB_HOST={hub}\n")
}

/// `~/.config/stix/config` for a client: `old`, which [`checked_config`] has seen, with the address
/// and the user in the lines that have them. Every other line stays as it is, where it is; what
/// isn't there yet goes to the end. Of two `hub=` lines the checks go by the last, so both get the
/// address: neither may say something that isn't so.
pub(super) fn render_client_config(old: &str, hub: &str) -> String {
    let own = [("hub=", hub), ("user=", VITALS_USER)];
    let mut new = String::new();
    for line in old.split_inclusive('\n') {
        let said = line.trim();
        match own.iter().find(|(key, _)| said.starts_with(key)) {
            Some((key, value)) => {
                let indent = line.len() - line.trim_start().len();
                let end = &line[indent + said.len()..];
                new += &format!("{}{key}{value}{end}", &line[..indent]);
            }
            None => new += line,
        }
    }
    for (key, value) in own {
        if !old.lines().any(|l| l.trim().starts_with(key)) {
            if !new.is_empty() && !new.ends_with('\n') {
                new.push('\n');
            }
            new += &format!("{key}{value}\n");
        }
    }
    new
}

/// What setup makes of the client's config at `config` before it does anything: the file to
/// write, and what it says now. Behind a link that is the user's own file, and the link stays.
///
/// # Errors
/// [`config::look`] refuses it, the folder behind a link can't be written, or [`checked_config`]
/// refuses the text.
pub(super) fn old_config(config: &Path) -> Result<(PathBuf, String)> {
    let Found::File(path, text) = config::look(config, Purpose::Write)? else {
        return Ok((config.to_path_buf(), String::new()));
    };
    let text = checked_config(text).ctx(|| shown(config))?;
    if path != config {
        // A link. Setup sees to its own folder, not to this one: find out now, not after the key is made.
        let (_, tmp) = temp_beside(&path, 0o600).map_err(|e| {
            let what = format!("{} is a link to {path:?}, which can't be replaced", shown(config));
            Error::new(e.kind(), format!("{what} ({e}); make its folder writable, or remove the link"))
        })?;
        fs::remove_file(&tmp).ctx(|| format!("removing {}", shown(&tmp)))?;
    }
    Ok((path, text))
}

/// The longest address, in bytes.
const HOST_MAX: usize = 253;

/// The text of a client's config, once setup knows that it can keep every line of it.
///
/// # Errors
/// There is a line that stix doesn't know or that is no good. Setup stops then: the checks would
/// refuse the config. So it does when there is no room for setup's own lines in the most that stix
/// reads.
fn checked_config(text: String) -> Result<String> {
    fetch::config_lines(&text, |_, _| Ok(()))?;
    if render_client_config(&text, &"x".repeat(HOST_MAX)).len() as u64 > private::TEXT_MAX {
        let why = "with setup's own lines it would be larger than 1 MB, which stix doesn't read; shorten its comments";
        return Err(Error::new(ErrorKind::BadInput, why));
    }
    Ok(text)
}

/// Whether a config has lines of the operator: comments, or servers to expect.
pub(super) fn has_own_lines(text: &str) -> bool {
    let mut own = false;
    let all = fetch::config_lines(text, |_, what| {
        own |= matches!(what, ConfigLine::Comment | ConfigLine::Expect(_));
        Ok(())
    });
    all.is_ok() && own
}

/// The text of a file that setup is about to replace; `None` when there is none, or a folder in
/// its place, which [`write_atomic`] deals with.
///
/// # Errors
/// It is there but can't be read, or is no file: that must never pass for an empty file.
fn read_if_there(path: &Path) -> Result<Option<String>> {
    match private::open_text(path) {
        Ok(Some(file)) => file.read().map(Some).map_err(|e| config::unreadable(path, &e)),
        Ok(None) => Err(private::refused(path)),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::IsADirectory) => Ok(None),
        Err(e) => Err(config::unreadable(path, &e)),
    }
}

/// The `ssh-ed25519` lines of `ssh-keyscan` output, newline-terminated.
pub fn keyscan_lines(out: &str) -> String {
    out.lines()
        .filter(|l| !l.starts_with('#'))
        .filter(|l| l.split_whitespace().nth(1) == Some("ssh-ed25519"))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// The `SHA256:…` field of `ssh-keygen -l` output.
pub fn fingerprint_of(out: &str) -> Option<String> {
    out.split_whitespace().find(|f| f.starts_with("SHA256:")).map(str::to_string)
}

/// The effective user id from `/proc/self/status` text.
pub fn euid_from_status(status: &str) -> Option<u32> {
    let line = status.lines().find(|l| l.starts_with("Uid:"))?;
    line.split_whitespace().nth(2)?.parse().ok()
}

// --- small effects ------------------------------------------------------------

/// The user this process acts as.
pub fn euid() -> Result<u32> {
    let status = fs::read_to_string("/proc/self/status").ctx(|| "reading /proc/self/status".to_string())?;
    euid_from_status(&status).ok_or_else(|| Error::new(ErrorKind::Io, "no Uid line in /proc/self/status"))
}

fn require_root(want_root: bool, what: &str) -> Result<()> {
    let is_root = euid()? == 0;
    match (want_root, is_root) {
        (true, false) => Err(Error::new(ErrorKind::Privilege, format!("{what} needs root; run it with sudo"))),
        (false, true) => Err(Error::new(ErrorKind::Privilege, format!("{what} runs as your normal user, not root"))),
        _ => Ok(()),
    }
}

/// The user running stix (`id -un`): checked, as a label part.
fn current_user() -> Result<String> {
    let r = cmd::capture("id", &["-un"], None, cmd::SHORT)?;
    Ok(validate_user(r.stdout.trim())?.to_string())
}

/// This machine's short hostname (`hostname -s`), as the collector names its file.
pub fn short_hostname() -> Result<String> {
    let r = cmd::capture("hostname", &["-s"], None, cmd::SHORT)?;
    let h = r.stdout.trim().to_string();
    if r.ok() && !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        Ok(h)
    } else {
        Err(Error::new(ErrorKind::Command, format!("unusable hostname {h:?}")))
    }
}

fn home() -> Result<PathBuf> {
    env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| Error::new(ErrorKind::Io, "HOME is not set"))
}

fn ensure_dir(path: &Path, mode: u32) -> Result<()> {
    fs::create_dir_all(path).ctx(|| format!("creating {}", path.display()))?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).ctx(|| format!("chmod {}", path.display()))
}

fn full_folder(path: &Path, why: &str) -> Error {
    let msg = format!("{} is a folder, not a file, and can't be replaced ({why}); move it away first", shown(path));
    Error::new(ErrorKind::BadInput, msg)
}

/// Creates the temp file that is to become `path`, in the same folder.
fn temp_beside(path: &Path, mode: u32) -> Result<(fs::File, PathBuf)> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.stix-tmp"));
    match fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(Error::from(e)).ctx(|| format!("removing {}", shown(&tmp))),
    }
    let mut how = fs::OpenOptions::new();
    let f = how.write(true).create_new(true).mode(mode).open(&tmp).ctx(|| format!("creating {}", shown(&tmp)))?;
    Ok((f, tmp))
}

/// Writes `content` to a temp file beside `path`, sets `mode`, renames it into place.
/// Writes `path` through a temp file and a rename. The temp name is unlinked
/// first and then created new, so a file or symlink planted there is never
/// written through (audit S1).
fn write_atomic(path: &Path, content: &str, mode: u32) -> Result<()> {
    if path.is_dir() {
        // A folder where the file belongs (MU-08, MU-09). An empty one is removed, which is
        // all `remove_dir` can do; anything in it is someone's data and stays.
        fs::remove_dir(path).map_err(|e| full_folder(path, &e.to_string()))?;
        say(&format!("note: {} was an empty folder; replaced it with the file", shown(path)));
    }
    let (mut f, tmp) = temp_beside(path, mode)?;
    f.write_all(content.as_bytes()).ctx(|| format!("writing {}", shown(&tmp)))?;
    // On disk before the rename, so a power cut can't leave an empty key list (audit A-S6).
    f.sync_all().ctx(|| format!("syncing {}", shown(&tmp)))?;
    drop(f);
    fs::set_permissions(&tmp, fs::Permissions::from_mode(mode)).ctx(|| format!("chmod {}", shown(&tmp)))?;
    if let Err(e) = fs::rename(&tmp, path) {
        // Leave nothing behind; the rename's own error is the one worth reporting.
        let _ = fs::remove_file(&tmp);
        return Err(Error::from(e)).ctx(|| format!("replacing {}", shown(path)));
    }
    if let Some(dir) = path.parent() {
        fs::File::open(dir).and_then(|d| d.sync_all()).ctx(|| format!("syncing {}", shown(dir)))?;
    }
    Ok(())
}

fn run_ok(prog: &str, args: &[&str]) -> Result<()> {
    let r = cmd::capture(prog, args, None, cmd::SHORT)?;
    if r.ok() {
        Ok(())
    } else {
        let args = args.join(" "); // One can be a path.
        Err(Error::new(ErrorKind::Command, format!("{prog} {} failed: {}", shown(Path::new(&args)), r.stderr_line())))
    }
}

pub(super) fn run_collector_once() -> Result<()> {
    if !Path::new(COLLECTOR).exists() {
        return Err(not_installed());
    }
    let r = cmd::capture(COLLECTOR, &[], None, cmd::NETWORK)?;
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

fn ask(prompt: &str) -> Result<String> {
    cmd::out(&format!("{prompt}: "))?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    let answer = line.trim().to_string();
    if answer.is_empty() {
        Err(Error::new(ErrorKind::Declined, "no answer given"))
    } else {
        Ok(answer)
    }
}

fn confirm(prompt: &str) -> Result<()> {
    match ask(prompt) {
        Ok(a) if a == "yes" => Ok(()),
        Ok(_) | Err(_) => Err(Error::new(ErrorKind::Declined, "host key not confirmed; nothing was trusted")),
    }
}

fn say(msg: &str) {
    let _ = cmd::out(&format!("{msg}\n"));
}

fn usage(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::Usage, msg)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_string()).collect()
    }

    pub const FP: &str = "SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM";
    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHVbXUiys61fp05wWaXvxugz4RjauynH/KfyoN0SgiwC test@host";

    #[test]
    fn join_opts_parse_both_forms() {
        let o =
            parse_join_opts(&s(&["--hub", "10.77.0.1", "--admin=ubuntu", "--fingerprint", FP, "--no-ssh"])).unwrap();
        assert_eq!(
            o,
            JoinOpts {
                hub: Some("10.77.0.1".into()),
                admin: Some("ubuntu".into()),
                fingerprint: Some(FP.into()),
                no_ssh: true
            }
        );
        assert_eq!(parse_join_opts(&[]).unwrap(), JoinOpts::default());
    }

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
    fn join_opts_errors() {
        assert_eq!(parse_join_opts(&s(&["--hub"])).unwrap_err().kind(), ErrorKind::Usage);
        assert_eq!(parse_join_opts(&s(&["--bogus"])).unwrap_err().kind(), ErrorKind::Usage);
        assert_eq!(parse_join_opts(&s(&["--no-ssh=1"])).unwrap_err().kind(), ErrorKind::Usage);
        assert_eq!(parse_join_opts(&s(&["--hub", "-oProxyCommand=x"])).unwrap_err().kind(), ErrorKind::BadInput);
        assert_eq!(parse_join_opts(&s(&["--admin", "Root"])).unwrap_err().kind(), ErrorKind::BadInput);
    }

    #[test]
    fn hosts_users_fingerprints() {
        for ok in ["10.77.0.1", "hub.lan", "fd00::1", "silly-hub"] {
            assert!(validate_host(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-x", "a b", "a;b", "a/b", "$(x)", "user@hub", ":::", "a..b", ".hub", "hub-", "fd00::1:/x"] {
            assert!(validate_host(bad).is_err(), "{bad}");
        }
        assert_eq!(scp_host("fd00::1"), "[fd00::1]");
        assert_eq!(scp_host("10.77.0.1"), "10.77.0.1");
        for ok in ["ubuntu", "_svc", "admin-2"] {
            assert!(validate_user(ok).is_ok(), "{ok}");
        }
        for bad in ["", "Ubuntu", "1admin", "a b", "a;b"] {
            assert!(validate_user(bad).is_err(), "{bad}");
        }
        assert!(validate_fingerprint(FP).is_ok());
        for bad in ["", "MD5:aa:bb", "SHA256:", "SHA256:short", "SHA256:has space in it xxxxxxxxxxxxxxxxxxxxxxxx"] {
            assert!(validate_fingerprint(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn renders_config_files() {
        assert_eq!(render_node_default("10.77.0.1"), "STIX_ROLE=node\nSTIX_HUB_HOST=10.77.0.1\n");
        assert_eq!(render_client_config("", "10.77.0.1"), "hub=10.77.0.1\nuser=vitals\n");
    }

    /// Only the address and the user change, where they stand.
    #[test]
    fn a_new_address_moves_no_line() {
        for (old, new) in [
            (
                "# the hub at home, not the one at work\nhub=10.77.0.9\nuser=x\n\n# web\nexpect=web02\n  expect=web01 \n#end",
                "# the hub at home, not the one at work\nhub=10.77.0.1\nuser=vitals\n\n# web\nexpect=web02\n  expect=web01 \n#end",
            ),
            ("expect=a\n\n\tuser=x\t\n#hub=old\n  hub=b  \n", "expect=a\n\n\tuser=vitals\t\n#hub=old\n  hub=10.77.0.1  \n"),
            // What isn't there goes to the end, on a line of its own.
            ("# mine\nexpect=a", "# mine\nexpect=a\nhub=10.77.0.1\nuser=vitals\n"),
            ("user=vitals\n# mine\n", "user=vitals\n# mine\nhub=10.77.0.1\n"),
            ("hub=b", "hub=10.77.0.1\nuser=vitals\n"),
            // Two of them: neither says something else than the other.
            ("hub=b\n# or\nhub=c\nuser=x\n", "hub=10.77.0.1\n# or\nhub=10.77.0.1\nuser=vitals\n"),
            ("hub=b\r\nuser=x\r\n#c\r\n", "hub=10.77.0.1\r\nuser=vitals\r\n#c\r\n"),
        ] {
            assert_eq!(render_client_config(old, "10.77.0.1"), new);
            assert_eq!(render_client_config(new, "10.77.0.1"), new, "again changes nothing");
            let read = fetch::parse_config(new).unwrap();
            assert_eq!((read.hub.as_str(), read.user.as_str()), ("10.77.0.1", VITALS_USER));
            assert_eq!(read.expect, fetch::parse_config(&(old.to_string() + "\nhub=a")).unwrap().expect);
        }
    }

    /// Setting up again keeps what the operator wrote, or changes nothing at all.
    #[test]
    fn setup_keeps_the_operators_lines() {
        let dir = std::env::temp_dir().join(format!("stix-keep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        // What the file says after setup, for the hub `new`.
        let kept_in = |path: &Path| old_config(path).map(|(_, old)| render_client_config(&old, "new"));
        let kept = |old: &[u8]| {
            fs::write(&path, old).unwrap();
            let kept = kept_in(&path).map_err(|e| e.to_string());
            assert_eq!(fs::read(&path).unwrap(), old, "only looked at");
            kept
        };
        const NEW: &str = "hub=new\nuser=vitals\n";
        assert_eq!(kept_in(&path).unwrap(), NEW, "no file yet");
        assert_eq!(kept(b"").unwrap(), NEW);
        let old = "# mine\nhub=10.77.0.9\nuser=x\n\n# the web servers\nexpect=web02\n  expect=web01.lan \n#end";
        let new = old.replace("10.77.0.9", "new").replace("user=x", "user=vitals");
        assert_eq!(kept(old.as_bytes()).unwrap(), new);
        for (text, own) in [(old, true), ("#", true), ("expect=a", true), (NEW, false), ("\n", false), ("", false)] {
            assert_eq!(has_own_lines(text), own, "{text:?}");
        }
        for (bad, says) in [
            ("hub=a\n\nexpect=../x\n", "line 3: \"../x\" after expect= is not a server name"),
            ("expect = web01\n", "line 1: "),
            ("hub=a\n\nExpect=web01\n", "line 3: unexpected line in config: \"Expect=web01\""),
            ("web01\n", "line 1: unexpected line in config: \"web01\""),
            ("#\nexpect=web01.vitals\n", "line 2: \"web01.vitals\" after expect=: leave out the ending .vitals"),
        ] {
            let why = kept(bad.as_bytes()).unwrap_err();
            assert!(why.contains(says) && why.contains(path.to_str().unwrap()), "{why}");
        }
        // Not readable is not empty.
        let why = kept(b"expect=web01\n# caf\xe9\n").unwrap_err();
        assert!(why.contains(path.to_str().unwrap()) && why.contains("by hand"), "{why}");
        fs::write(&path, "expect=web01\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&path).is_err() {
            // Not as root, who can read it anyway.
            let why = kept_in(&path).unwrap_err().to_string();
            assert!(why.contains(path.to_str().unwrap()) && why.contains("by hand"), "{why}");
        }
        // Setup writes a new hub address, so a bad old one is no reason to stop.
        fs::remove_file(&path).unwrap();
        assert_eq!(kept(b"hub=-x\nexpect=web01\n").unwrap(), "hub=new\nexpect=web01\nuser=vitals\n");
        // An empty folder in its place holds no lines; writing the file deals with it.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(kept_in(&path).unwrap(), NEW);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// What stands where the config belongs, and what setup makes of it before it does anything.
    #[test]
    fn setup_looks_at_what_the_config_is_first() {
        let dir = std::env::temp_dir().join(format!("stix-what-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("dotfiles")).unwrap();
        let path = dir.join("config");
        let check = |what: &str| {
            let p = path.clone();
            fetch::tests::soon(what, move || old_config(&p)).map_err(|e| e.to_string())
        };
        let refused = |what: &str, says: &str| {
            let why = check(what).unwrap_err();
            assert!(why.contains(says) && why.contains(path.to_str().unwrap()), "{what}: {why}");
            fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path)).unwrap();
        };
        assert_eq!(check("nothing").unwrap(), (path.clone(), String::new()));
        fs::create_dir(&path).unwrap();
        assert_eq!(check("an empty folder").unwrap(), (path.clone(), String::new()));
        fs::write(path.join("mine"), "").unwrap();
        refused("a folder with something in it", "is a folder, not a file");
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        refused("a pipe", "not a regular file");
        let link = |to: &Path| std::os::unix::fs::symlink(to, &path).unwrap();
        link(Path::new("/dev/zero"));
        refused("a link to a device", "not a regular file");
        link(&dir.join("dotfiles"));
        refused("a link to a folder", "not a regular file");
        // As large as stix reads, and without the line `user=` that setup writes.
        let full = |bytes: usize| format!("hub=a\n#{}\n", "x".repeat(bytes - 8));
        fs::write(&path, full(1024 * 1024)).unwrap();
        assert!(
            fetch::load_config(&fetch::Paths { config: path.clone(), ..fetch::Paths::under(&dir, None, None) }).is_ok()
        );
        refused("a full config", "larger than 1 MB, which stix doesn't read");
        fs::write(&path, full(1024 * 1024 - 300)).unwrap();
        let longest = format!("{0}.{0}.{0}.{1}", "a".repeat(63), "a".repeat(61));
        assert!(validate_host(&longest).is_ok() && validate_host(&(longest.clone() + "a")).is_err());
        assert_eq!(longest.len(), HOST_MAX);
        assert!(render_client_config(&check("one with room").unwrap().1, &longest).len() <= 1024 * 1024);
        // Every one of many such lines grows.
        fs::write(&path, "hub=a\n".repeat(5000)).unwrap();
        refused("many addresses", "larger than 1 MB, which stix doesn't read");
        fs::write(&path, "").unwrap();
        fs::remove_file(&path).unwrap();
        link(Path::new("gone\u{1b}[2J\u{202e}"));
        let shown = r#"is a link to "gone\u{1b}[2J\u{202e}", which isn't there; "#;
        refused("a link to nothing", &format!("{shown}remove the link or fix its target"));
        // The user's own file behind a link is the one that is written; the link stays.
        let real = dir.join("dotfiles/stix");
        fs::write(&real, "hub=a\nexpect=web01\n").unwrap();
        link(Path::new("dotfiles/stix"));
        let (target, old) = check("a link to one's own file").unwrap();
        assert_eq!(
            (target.canonicalize().unwrap(), old.as_str()),
            (real.canonicalize().unwrap(), "hub=a\nexpect=web01\n")
        );
        assert_eq!(fs::read_dir(dir.join("dotfiles")).unwrap().count(), 1, "no temp file is left");
        write_atomic(&target, "hub=b\n", 0o600).unwrap();
        assert!(path.is_symlink() && !real.is_symlink());
        assert_eq!(fs::read_to_string(&path).unwrap(), "hub=b\n");
        fs::remove_file(&path).unwrap();
        // In a folder that can't be written: setup says so now, not after it has made the key.
        fs::set_permissions(dir.join("dotfiles"), fs::Permissions::from_mode(0o500)).unwrap();
        if euid().unwrap() != 0 {
            link(Path::new("dotfiles/stix"));
            refused("a link into a read-only folder", "which can't be replaced (creating ");
        }
        fs::set_permissions(dir.join("dotfiles"), fs::Permissions::from_mode(0o700)).unwrap();
        // Root's, unless the tests run as root.
        link(Path::new("/etc/passwd"));
        if euid().unwrap() != 0 {
            let says = r#"is a link to "/etc/passwd", which belongs to root and is managed elsewhere; setup can't"#;
            refused("a link to root's file", says);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sshd_block_matches_the_tested_one() {
        // The lock-down tested on the testbed (phase 2, the security retest), plus -P.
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

    /// A home folder's name can hold anything; what setup says about it is one clean line.
    #[test]
    fn paths_are_shown_clean() {
        let dir = std::env::temp_dir().join(format!("stix-\u{1b}[31m\n{}", std::process::id()));
        let why = ensure_key(&dir.join("key"), &Label::parse("client-a").unwrap()).unwrap_err().to_string();
        assert!(why.contains("\\u{1b}[31m\\u{a}") && !why.contains(['\u{1b}', '\n']), "{why:?}");
    }

    #[test]
    fn keyscan_and_fingerprint_parsing() {
        let scan = "# 10.77.0.1:22 SSH-2.0-OpenSSH_10.0\n10.77.0.1 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA\n10.77.0.1 ssh-rsa AAAAB3\n";
        assert_eq!(keyscan_lines(scan), "10.77.0.1 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA\n");
        assert_eq!(keyscan_lines("# only a comment\n"), "");
        assert_eq!(fingerprint_of(&format!("256 {FP} 10.77.0.1 (ED25519)\n")), Some(FP.to_string()));
        assert_eq!(fingerprint_of("garbage"), None);
    }

    #[test]
    fn registration_uses_t_only_with_a_terminal() {
        let kh = Path::new("/etc/stix/known_hosts");
        let cmd = "sudo stix hub add-key 'ssh-ed25519 AAAA' node-a";
        let with = registration_args(kh, "ubuntu@10.77.0.1", cmd, true);
        let without = registration_args(kh, "ubuntu@10.77.0.1", cmd, false);
        assert_eq!(with.first().map(String::as_str), Some("-t"));
        assert!(!without.iter().any(|a| a == "-t"));
        assert_eq!(&with[1..], &without[..]);
        assert_eq!(without.last().map(String::as_str), Some(cmd));
        assert!(without.contains(&"UserKnownHostsFile=\"/etc/stix/known_hosts\"".to_string()));
        assert!(without.contains(&"GlobalKnownHostsFile=/dev/null".to_string()));
    }

    #[test]
    fn euid_parsing() {
        let status = "Name:\tstix\nUid:\t1000\t0\t0\t0\nGid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(euid_from_status(status), Some(0));
        assert_eq!(euid_from_status("Uid:\t1000\t1000\t1000\t1000\n"), Some(1000));
        assert_eq!(euid_from_status("nothing"), None);
    }

    #[test]
    fn write_atomic_sets_mode_and_content() {
        let dir = env::temp_dir().join(format!("stix-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        write_atomic(&path, "hub=x\n", 0o600).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "hub=x\n");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(!dir.join(".config.stix-tmp").exists());
        // A folder where the file belongs: an empty one is replaced, a full one is refused
        // by name, and no temp file is left either way (MU-08, MU-09).
        let as_dir = dir.join("default");
        fs::create_dir(&as_dir).unwrap();
        write_atomic(&as_dir, "STIX_ROLE=hub\n", 0o644).unwrap();
        assert_eq!(fs::read_to_string(&as_dir).unwrap(), "STIX_ROLE=hub\n");
        let full = dir.join("full");
        fs::create_dir(&full).unwrap();
        fs::write(full.join("kept"), "x").unwrap();
        let err = write_atomic(&full, "x", 0o644).unwrap_err().to_string();
        assert!(err.contains("full is a folder, not a file"), "{err}");
        assert!(full.join("kept").exists() && !dir.join(".full.stix-tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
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
        // leaves the end of a longer old report behind (the 0.1.3 testbed blocker).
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
    fn registration_failure_says_who_refused() {
        // ssh could not log in: the key-only hint, then the line to run.
        let login = registration_failure(true, "wd").join("\n");
        assert!(login.contains("Could not log in to the hub as wd") && !login.contains("setup hub"));
        // The hub's own command failed: point at its message, and at setup hub first.
        let hub = registration_failure(false, "wd").join("\n");
        assert!(!hub.contains("only SSH keys"), "{hub}");
        assert!(hub.find("sudo stix setup hub").unwrap() < hub.find("run this one line").unwrap());
    }

    #[test]
    fn manual_step_puts_the_command_alone() {
        let s = manual_step("sudo stix hub add-key 'ssh-ed25519 AAAA' node-x", Role::Node);
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines[1], "sudo stix hub add-key 'ssh-ed25519 AAAA' node-x", "no indent");
        assert_eq!((lines[0], lines[2]), ("", ""));
        assert!(lines[3].ends_with("collect_vitals.sh"));
        assert!(manual_step("x", Role::Client).ends_with("Then run `stix status` here."));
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

    #[test]
    fn no_ssh_says_why() {
        // Port 22 on 127.0.0.1 is closed in the test sandbox, or answers: either way a reason.
        let why = why_no_ssh("127.0.0.1", "");
        assert!(why.starts_with("can't connect to port 22: ") || why.starts_with("port 22 answers"), "{why}");
        assert!(why_no_ssh("no-such-host.invalid", "").starts_with("can't resolve"));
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
