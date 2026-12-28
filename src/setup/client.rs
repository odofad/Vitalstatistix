//! The client's config, which setup changes without losing a line, and the first check.

use std::fs;
use std::path::{Path, PathBuf};

use super::account::{DESKTOPS, SERVERS};
use super::{home, say, temp_beside, HOST_MAX};
use crate::config::{self, Found, Purpose};
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::fetch::{self, ConfigLine};
use crate::private::{self, shown};

pub(super) fn client_config() -> Result<PathBuf> {
    Ok(home()?.join(".config/stix/config"))
}

/// One real check with the new config: the same fetch, lock and folders as `stix`
/// and `stix status` use.
pub(super) fn test_pull() -> Result<()> {
    let paths = crate::check::paths_from_env()?;
    let cfg = fetch::load_config(&paths)?;
    // All files are written and the key is on the hub, so nothing is lost by ending here.
    let signals = crate::signals::Signals::stop_the_tools().ok();
    let checked = crate::check::run(&cfg, &paths);
    signals.iter().for_each(crate::signals::Signals::follow);
    // Setup asks the desktops' account by itself, so what comes after the servers isn't needed.
    let (c, _) = checked?;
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

/// What setup does with the `desktop_user=` line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Desktops {
    /// The hub let this client in there.
    Open,
    AsBefore,
}

/// `~/.config/stix/config` for a client: `old`, which [`checked_config`] has seen, with the address
/// and the user in the lines that have them. Every other line stays as it is, where it is; what
/// isn't there yet goes to the end. Of two `hub=` lines the checks go by the last, so both get the
/// address: neither may say something that isn't so.
pub(super) fn render_client_config(old: &str, hub: &str, desktops: Desktops) -> String {
    let mut own = vec![("hub=", hub), ("user=", SERVERS.user)];
    if desktops == Desktops::Open {
        own.push(("desktop_user=", DESKTOPS.user));
    }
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

/// The text of a client's config, once setup knows that it can keep every line of it.
///
/// # Errors
/// There is a line that stix doesn't know or that is no good. Setup stops then: the checks would
/// refuse the config. So it does when there is no room for setup's own lines in the most that stix
/// reads.
fn checked_config(text: String) -> Result<String> {
    fetch::config_lines(&text, |_, _| Ok(()))?;
    if render_client_config(&text, &"x".repeat(HOST_MAX), Desktops::Open).len() as u64 > private::TEXT_MAX {
        let why = "with setup's own lines it would be larger than 1 MB, which stix doesn't read; shorten its comments";
        return Err(Error::new(ErrorKind::BadInput, why));
    }
    Ok(text)
}

/// Whether a config has lines of the operator: comments, or servers to expect.
pub(super) fn has_own_lines(text: &str) -> bool {
    let mut own = false;
    let all = fetch::config_lines(text, |_, what| {
        own |= matches!(what, ConfigLine::Comment | ConfigLine::Expect(_) | ConfigLine::ExpectDesktop(_));
        Ok(())
    });
    all.is_ok() && own
}

#[cfg(test)]
mod tests {
    use super::super::{euid, validate_host, write_atomic};
    use super::*;
    use std::os::unix::fs::PermissionsExt;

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
            assert_eq!(render_client_config(old, "10.77.0.1", Desktops::AsBefore), new);
            assert_eq!(render_client_config(new, "10.77.0.1", Desktops::AsBefore), new, "again changes nothing");
            let read = fetch::parse_config(new).unwrap();
            assert_eq!((read.hub.as_str(), read.user.as_str()), ("10.77.0.1", SERVERS.user));
            assert_eq!(read.expect, fetch::parse_config(&(old.to_string() + "\nhub=a")).unwrap().expect);
        }
    }

    /// The line for the desktops comes only once the hub let this client in there, and then stays.
    #[test]
    fn the_desktops_line_comes_when_they_are_open() {
        let old = "# mine\nhub=a\nuser=vitals\nexpect=web01\nexpect_desktop=pc1\n";
        let new = render_client_config(old, "a", Desktops::Open);
        assert_eq!(new, format!("{old}desktop_user=vitals-desktops\n"));
        for again in [Desktops::Open, Desktops::AsBefore] {
            assert_eq!(render_client_config(&new, "a", again), new);
        }
        assert_eq!(render_client_config(old, "a", Desktops::AsBefore), old, "an older hub");
        assert!(fetch::parse_config(&new).is_ok());
    }

    /// Setting up again keeps what the operator wrote, or changes nothing at all.
    #[test]
    fn setup_keeps_the_operators_lines() {
        let dir = std::env::temp_dir().join(format!("stix-keep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        // What the file says after setup, for the hub `new`.
        let kept_in =
            |path: &Path| old_config(path).map(|(_, old)| render_client_config(&old, "new", Desktops::AsBefore));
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
        assert!(
            render_client_config(&check("one with room").unwrap().1, &longest, Desktops::Open).len() <= 1024 * 1024
        );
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
}
