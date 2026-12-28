//! `stix setup node` and `stix setup client`: the steps that both take to join a hub.

use std::fs;
use std::path::{Path, PathBuf};

use super::client::{client_config, has_own_lines, old_config, render_client_config, test_pull};
use super::node::{is_hub, not_installed, prove_delivery, render_node_default, say_web_list_faults, COLLECTOR};
use super::{
    ask, confirm, current_user, ensure_dir, fingerprint_of, home, require, run_ok, say, short_hostname, usage,
    validate_fingerprint, validate_host, validate_user, write_atomic, Machine, RunBy, DEFAULT_FILE, NODE_DIR,
    SSHD_CONF,
};
use crate::cmd;
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::private::shown;
use crate::smart;
use crate::sshkey::{Label, PublicKey};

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

/// `sudo stix setup node` / `stix setup client`: trust the hub, make a key,
/// register it, write the config, prove it works.
///
/// # Errors
/// Any failed step; a failed registration also prints the command to run on the hub.
pub fn join(role: Role, opts: &JoinOpts) -> Result<()> {
    let who = match role {
        Role::Node => RunBy::Root,
        Role::Client => RunBy::User,
    };
    require(who, &format!("setup {}", role.as_str()))?;
    if role == Role::Node && !Path::new(COLLECTOR).exists() {
        return Err(not_installed());
    }
    if role == Role::Node && is_hub(Path::new(DEFAULT_FILE), Path::new(SSHD_CONF)) {
        // Turning the hub into a node would lock every machine out.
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
        say_web_list_faults(&Machine::this());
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
        // finish. Which advice depends on who refused: ssh itself (255) or the command on the hub.
        say("");
        let refused = if status.code() == Some(255) { RefusedBy::Login } else { RefusedBy::HubCommand };
        for line in registration_failure(refused, &admin) {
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
    let terminal = if cmd::stdin_is_terminal() { Terminal::Ours } else { Terminal::None };
    let args = registration_args(known_hosts, &target, hub_cmd, terminal);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    cmd::interactive("ssh", &args, cmd::INTERACTIVE)
}

/// What stopped a registration.
#[derive(Clone, Copy)]
enum RefusedBy {
    Login,
    HubCommand,
}

/// What to say when registering failed. ssh exits 255 when it could not log in at all;
/// any other failure is the command on the hub (sudo, or `hub add-key`), which has
/// already printed its own reason.
fn registration_failure(refused: RefusedBy, admin: &str) -> Vec<String> {
    match refused {
        RefusedBy::Login => vec![
            format!("Could not log in to the hub as {admin} (a hub that accepts only SSH keys does this)."),
            "Everything else is set up. To finish, run this one line on the hub as an admin:".to_string(),
        ],
        RefusedBy::HubCommand => vec![
            "The hub was reached, but adding the key there failed; its reason is on the lines above.".to_string(),
            "If it says to run `sudo stix setup hub`, do that on the hub first, then run this setup again.".to_string(),
            "Otherwise everything else is set up. To finish, run this one line on the hub as an admin:".to_string(),
        ],
    }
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

/// Whether stix itself runs in a terminal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Terminal {
    Ours,
    None,
}

/// The `ssh` arguments for registering a key. `-t` (a terminal on the hub, so
/// `sudo` can prompt) only when we have a terminal ourselves; without one, `ssh`
/// would warn and `sudo` could not prompt anyway.
pub fn registration_args(known_hosts: &Path, target: &str, hub_cmd: &str, terminal: Terminal) -> Vec<String> {
    let mut args = Vec::new();
    if terminal == Terminal::Ours {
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

/// The `ssh-ed25519` lines of `ssh-keyscan` output, newline-terminated.
pub fn keyscan_lines(out: &str) -> String {
    out.lines()
        .filter(|l| !l.starts_with('#'))
        .filter(|l| l.split_whitespace().nth(1) == Some("ssh-ed25519"))
        .map(|l| format!("{l}\n"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::FP;
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_string()).collect()
    }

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
    fn join_opts_errors() {
        assert_eq!(parse_join_opts(&s(&["--hub"])).unwrap_err().kind(), ErrorKind::Usage);
        assert_eq!(parse_join_opts(&s(&["--bogus"])).unwrap_err().kind(), ErrorKind::Usage);
        assert_eq!(parse_join_opts(&s(&["--no-ssh=1"])).unwrap_err().kind(), ErrorKind::Usage);
        assert_eq!(parse_join_opts(&s(&["--hub", "-oProxyCommand=x"])).unwrap_err().kind(), ErrorKind::BadInput);
        assert_eq!(parse_join_opts(&s(&["--admin", "Root"])).unwrap_err().kind(), ErrorKind::BadInput);
    }

    #[test]
    fn renders_config_files() {
        assert_eq!(render_node_default("10.77.0.1"), "STIX_ROLE=node\nSTIX_HUB_HOST=10.77.0.1\n");
        assert_eq!(render_client_config("", "10.77.0.1"), "hub=10.77.0.1\nuser=vitals\n");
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
        let with = registration_args(kh, "ubuntu@10.77.0.1", cmd, Terminal::Ours);
        let without = registration_args(kh, "ubuntu@10.77.0.1", cmd, Terminal::None);
        assert_eq!(with.first().map(String::as_str), Some("-t"));
        assert!(!without.iter().any(|a| a == "-t"));
        assert_eq!(&with[1..], &without[..]);
        assert_eq!(without.last().map(String::as_str), Some(cmd));
        assert!(without.contains(&"UserKnownHostsFile=\"/etc/stix/known_hosts\"".to_string()));
        assert!(without.contains(&"GlobalKnownHostsFile=/dev/null".to_string()));
    }

    #[test]
    fn registration_failure_says_who_refused() {
        // ssh could not log in: the key-only hint, then the line to run.
        let login = registration_failure(RefusedBy::Login, "wd").join("\n");
        assert!(login.contains("Could not log in to the hub as wd") && !login.contains("setup hub"));
        // The hub's own command failed: point at its message, and at setup hub first.
        let hub = registration_failure(RefusedBy::HubCommand, "wd").join("\n");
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
    fn no_ssh_says_why() {
        // Port 22 on 127.0.0.1 is closed in the test sandbox, or answers: either way a reason.
        let why = why_no_ssh("127.0.0.1", "");
        assert!(why.starts_with("can't connect to port 22: ") || why.starts_with("port 22 answers"), "{why}");
        assert!(why_no_ssh("no-such-host.invalid", "").starts_with("can't resolve"));
    }
}
