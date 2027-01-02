//! The setup commands: `stix setup hub|node|desktop|client`, `stix hub add-key` and `stix hub forget`.
//!
//! Each machine is set up where it stands (docs/PLAN.md, "Setup commands").
//! Every step is safe to repeat. Passwords are only typed into `ssh` and `sudo`
//! prompts; stix never reads, stores or passes one (rulebook §16).

use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::unix::fs::{fchown, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::cmd;
use crate::config::{self, quoted};
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::private::{self, shown};

mod account;
mod client;
mod hub;
mod join;
mod keys;
mod login;
mod node;
mod pause;

pub use hub::setup_hub;
pub use join::{join, parse_join_opts, Role};
pub use keys::{hub_add_key, hub_forget};
pub use pause::{hub_pause, hub_paused, hub_resume};

const DEFAULT_FILE: &str = "/etc/default/stix";
const SSHD_CONF: &str = "/etc/ssh/sshd_config.d/stix.conf";
const NODE_DIR: &str = "/etc/stix";

/// Where setup works: on this machine, or, in the tests, in a folder that stands for it.
struct Machine {
    /// In front of every path; empty for this machine.
    root: String,
}

impl Machine {
    fn this() -> Self {
        Self { root: String::new() }
    }

    fn at(&self, path: &str) -> PathBuf {
        PathBuf::from(format!("{}{path}", self.root))
    }

    /// A tool to run, by its name or its path. In a folder that stands for a machine that is a
    /// stand-in from its `bin`, never the tool itself.
    fn tool(&self, tool: &str) -> String {
        if self.root.is_empty() {
            return tool.to_string();
        }
        format!("{}/bin/{}", self.root, tool.rsplit('/').next().unwrap_or(tool))
    }
}

// --- validation ---------------------------------------------------------------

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

// --- pure helpers (unit-tested) ----------------------------------------------

/// The longest address, in bytes.
const HOST_MAX: usize = 253;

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

/// Who has to run a command.
#[derive(Clone, Copy)]
enum RunBy {
    Root,
    /// The user it is for, never root.
    User,
}

fn require(who: RunBy, what: &str) -> Result<()> {
    let is_root = euid()? == 0;
    match (who, is_root) {
        (RunBy::Root, false) => Err(Error::new(ErrorKind::Privilege, format!("{what} needs root; run it with sudo"))),
        (RunBy::User, true) => {
            Err(Error::new(ErrorKind::Privilege, format!("{what} runs as your normal user, not root")))
        }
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
    hostname_of(&Machine::this())
}

fn hostname_of(on: &Machine) -> Result<String> {
    let r = cmd::capture(&on.tool("hostname"), &["-s"], None, cmd::SHORT)?;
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

/// Removes what a write of `path` that was stopped, or found the disk full, left behind. Gives its name.
fn clear_temp(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.stix-tmp"));
    match fs::remove_file(&tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(Error::from(e)).ctx(|| format!("removing {}", shown(&tmp)))
        }
        _ => Ok(tmp),
    }
}

/// Creates the temp file that is to become `path`, in the same folder.
fn temp_beside(path: &Path, mode: u32) -> Result<(fs::File, PathBuf)> {
    let tmp = clear_temp(path)?;
    let mut how = fs::OpenOptions::new();
    let f = how.write(true).create_new(true).mode(mode).open(&tmp).ctx(|| format!("creating {}", shown(&tmp)))?;
    Ok((f, tmp))
}

/// Writes `content` to `path` with `mode`, through a temp file beside it and a rename. The temp name is unlinked
/// first and then created new, so a file or symlink planted there is never
/// written through.
fn write_atomic(path: &Path, content: &str, mode: u32) -> Result<()> {
    write_atomic_for(path, content, mode, None)
}

/// [`write_atomic`], with this group from the start when one is given.
fn write_atomic_for(path: &Path, content: &str, mode: u32, group: Option<u32>) -> Result<()> {
    if path.is_dir() {
        // A folder where the file belongs. An empty one is removed, which is
        // all `remove_dir` can do; anything in it is someone's data and stays.
        fs::remove_dir(path).map_err(|e| full_folder(path, &e.to_string()))?;
        say(&format!("note: {} was an empty folder; replaced it with the file", shown(path)));
    }
    let (mut f, tmp) = temp_beside(path, mode)?;
    f.write_all(content.as_bytes()).ctx(|| format!("writing {}", shown(&tmp)))?;
    if group.is_some() {
        fchown(&f, None, group).ctx(|| format!("chgrp {}", shown(&tmp)))?;
    }
    // On disk before the rename, so a power cut can't leave an empty key list.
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

    /// Writes a shell script and makes it one to run. By another process: while this one has it open, a
    /// tool that another test starts could inherit that, and then it can't be run ("Text file busy").
    pub(super) fn script(path: &str, does: &str) {
        let write = ["-c", r#"cat > "$0" && chmod 755 "$0""#, path];
        let text = format!("#!/bin/sh\n{does}\n");
        assert!(cmd::capture("sh", &write, Some(&text), cmd::SHORT).unwrap().ok());
    }

    /// Hands a question to the collector itself, about the machine that `on` stands for.
    pub(super) fn real_collector(on: &Machine) -> String {
        let collector = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/collect_vitals.sh");
        format!("export STIX_CONFIG='{}'\nexec bash '{collector}' \"$@\"", on.at(DEFAULT_FILE).display())
    }

    pub const FP: &str = "SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM";

    #[test]
    fn hosts_users_fingerprints() {
        for ok in ["10.0.0.1", "hub.lan", "fd00::1", "hub-01"] {
            assert!(validate_host(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-x", "a b", "a;b", "a/b", "$(x)", "user@hub", ":::", "a..b", ".hub", "hub-", "fd00::1:/x"] {
            assert!(validate_host(bad).is_err(), "{bad}");
        }
        assert_eq!(scp_host("fd00::1"), "[fd00::1]");
        assert_eq!(scp_host("10.0.0.1"), "10.0.0.1");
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
        // by name, and no temp file is left either way.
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
}
