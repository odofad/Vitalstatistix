//! The hub: `stix setup hub`. Its key lists are in `keys.rs`.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use super::account::{Account, DESKTOPS, SERVERS};
use super::login::{login_of, Login};
use super::node::{run_collector_once, say_list_faults, set_up_as, SetUpAs, WEB_LIST};
use super::{
    fingerprint_of, hostname_of, read_if_there, require, run_ok, say, write_atomic, Machine, RunBy, DEFAULT_FILE,
    NODE_DIR, SSHD_CONF,
};
use crate::cmd;
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::paused;

pub(super) const SSHD: &str = "/usr/sbin/sshd";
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
pub(super) fn make_hub(on: &Machine) -> Result<()> {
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
    say_list_faults(on, &WEB_LIST);
    let host = hostname_of(on)?;
    let own = format!("{}/{host}.vitals", SERVERS.files);
    if on.at(&own).exists() {
        say(&format!("the hub's own file {own} is written"));
    }
    let fp = local_fingerprint(on)?;
    let logins = [login_of(on, &SERVERS, &host), login_of(on, &DESKTOPS, &host)];
    let ready = logins.iter().all(|l| matches!(l, Login::Works | Login::Differs(_)));
    let ready = if ready { "Hub ready. " } else { "" };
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
    let mut wrong = Vec::new();
    for login in logins {
        match login {
            Login::Works => {}
            Login::Differs(why) | Login::Unknown(why) => say(&format!("\nWarning: {why}")),
            Login::Wrong(why) => wrong.push(why),
        }
    }
    // Everything is in place, but one side of the hub can't be used, or isn't safe to.
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(Error::new(ErrorKind::Command, wrong.join("\n")))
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
        let owner = fs::metadata(&chroot).ctx(|| format!("checking {}", account.chroot))?.uid();
        for entry in fs::read_dir(&chroot).ctx(|| format!("reading {}", account.chroot))? {
            let path = entry.ctx(|| format!("reading {}", account.chroot))?.path();
            let meta = fs::symlink_metadata(&path).ctx(|| format!("checking {}", path.display()))?;
            // The list of `stix hub pause`. One that isn't root's own is something planted, as above.
            let paused = *account == SERVERS && path == chroot.join(paused::FILE) && meta.is_file();
            if path == files && meta.is_dir() || paused && meta.uid() == owner {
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

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{real_collector, script};
    use super::*;
    use crate::fetch;
    use std::env;
    use std::os::unix::fs::PermissionsExt;

    /// Settings that were a server's and name no role any more, as the collector reads them.
    pub(in super::super) const NO_ROLE: [&str; 5] = [
        "\0STIX_ROLE=node\nSTIX_HUB_HOST=10.0.0.1\n",
        "readonly STIX_ROLE=node\nSTIX_HUB_HOST=10.0.0.1\n",
        "STIX_ROLE=node\nSTIX_HUB_HOST=10.0.0.1\nSTIX_ROLE=\n",
        "STIX_HUB_HOST=10.0.0.1\n",
        "",
    ];

    /// A folder that stands for a hub. Its tools are stand-ins, which note how they were called in
    /// `calls`. `install` makes the folders with their mode; their owner is only noted.
    pub(in super::super) fn scratch(name: &str) -> Machine {
        let root = env::temp_dir().join(format!("stix-hub-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in ["bin", "etc/default", "etc/ssh/sshd_config.d", "var/lib", "var/users"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let on = Machine { root: root.display().to_string() };
        let collector = format!(
            r#"case "$1" in
--settings) {} ;;
'') printf 'ips=10.0.0.1 10.0.0.2\nend=1\n' > "$R/var/server-status/files/thishub.vitals" ;;
esac"#,
            real_collector(&on)
        );
        // What the real one answers with the lock-down; `sshd_adds` holds the admin's lines.
        let sshd = r#"if [ "$1" = -T ]; then
  # The real one, with these settings.
  [ ! -e "$R/real" ] || exec /usr/sbin/sshd -T -f "$R/real" -C "$3"
  who="${3#user=}"; who="${who%%,*}"
  { awk -v who="$who" '$1 == "Match" { on = $3 == who; next } on { $1 = $1; print }' "$R/etc/ssh/sshd_config.d/stix.conf"
    printf '%s\n' 'Port 22' 'ListenAddress 0.0.0.0:22' 'MaxAuthTries 6' 'MaxSessions 10' 'PubkeyAuthentication yes' \
      'GatewayPorts no' 'AllowStreamLocalForwarding yes' 'RefuseConnection no' 'PubkeyAcceptedAlgorithms ssh-ed25519' \
      'AuthenticationMethods any' 'Subsystem sftp /usr/lib/openssh/sftp-server'
    [ ! -e "$R/sshd_adds" ] || cat "$R/sshd_adds"
  } | if [ -e "$R/capitals" ]; then cat; else awk '{ $1 = tolower($1); print }'; fi # as OpenSSH 10.5, or 10.2
  [ ! -e "$R/sshd_hangs" ] || sleep 60
  [ ! -e "$R/sshd_fails" ] || . "$R/sshd_fails"; exit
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

    pub(in super::super) fn text(on: &Machine, path: &str) -> String {
        fs::read_to_string(on.at(path)).unwrap()
    }

    pub(in super::super) fn mode(on: &Machine, path: &str) -> u32 {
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
sshd -T -C user=vitals,host=10.0.0.1,addr=10.0.0.1,laddr=10.0.0.1,lport=22
id -Gn vitals
sshd -T -C user=vitals-desktops,host=10.0.0.1,addr=10.0.0.1,laddr=10.0.0.1,lport=22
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
            ("/var/server-status/paused", "web03 1798350000\n"),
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

    /// The admin's own lines can keep an account out, and stay as they are. Without either of the two
    /// setup fails, with all in place.
    #[test]
    fn a_hub_whose_ssh_settings_keep_an_account_out() {
        kept_out(&scratch("shut"));
        // In the words of OpenSSH 10.5.
        let on = scratch("shut-10.5");
        fs::write(on.at("/capitals"), "").unwrap();
        make_hub(&on).unwrap();
        kept_out(&on);
    }

    fn kept_out(on: &Machine) {
        for (allowed, out, fine) in [("vitals", &DESKTOPS, &SERVERS), ("vitals-desktops", &SERVERS, &DESKTOPS)] {
            fs::write(on.at("/sshd_adds"), format!("AllowUsers admin\nAllowUsers {allowed}\n")).unwrap();
            let why = make_hub(on).unwrap_err().to_string();
            let want = format!("the hub's ssh settings do not let {} log in (AllowUsers or a similar line)", out.user);
            assert!(why.starts_with(&want) && !why.contains('\n'), "{why}");
            assert_eq!(login_of(on, fine, "thishub"), Login::Works);
            assert_eq!(text(on, DEFAULT_FILE), "STIX_ROLE=hub\n");
        }
        fs::write(on.at("/sshd_adds"), "AllowUsers admin\n").unwrap();
        let why = make_hub(on).unwrap_err().to_string();
        assert!(
            why.contains("let vitals log in") && why.contains("\nthe hub's ssh settings do not let vitals-desktops")
        );
        // sshd listens on two ports: asked for each, and on one of them all is well.
        fs::write(on.at("/sshd_adds"), "ListenAddress 0.0.0.0:2222\n").unwrap();
        calls(on);
        make_hub(on).unwrap();
        let asked: Vec<String> = calls(on).lines().filter(|l| l.contains("sshd -T")).map(str::to_string).collect();
        assert_eq!(asked.len(), 4, "{asked:?}");
        assert!(asked[1].ends_with("user=vitals,host=10.0.0.1,addr=10.0.0.1,laddr=10.0.0.1,lport=2222"));
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// An sshd that gives no answer in time is no reason to fail: the rest is set up and said.
    #[test]
    fn a_hub_whose_sshd_does_not_answer() {
        let on = scratch("hangs");
        fs::write(on.at("/sshd_hangs"), "").unwrap();
        make_hub(&on).unwrap();
        assert!(matches!(login_of(&on, &SERVERS, "thishub"), Login::Unknown(w) if w.contains("did not say whether")));
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// One that ends with an error on the settings does so for each connection too, so the hub isn't ready.
    #[test]
    fn a_hub_whose_sshd_fails_on_the_settings() {
        let on = scratch("fails");
        for (does, says) in [("kill -SEGV $$", "signal: 11"), ("echo 'no such thing' >&2; exit 255", "no such thing")] {
            fs::write(on.at("/sshd_fails"), does).unwrap();
            let why = make_hub(&on).unwrap_err().to_string();
            for user in ["vitals", "vitals-desktops"] {
                assert!(why.contains(&format!("ssh settings for {user}, so it can't log in (")), "{why}");
            }
            assert!(why.contains(says) && why.contains("`Subsystem` line under a Match line"), "{why}");
        }
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// What the real sshd makes of a line that comes before stix's own. `tests/sshd_test.sh` shows, with
    /// the same lines, what a key can do then.
    #[test]
    fn a_hub_that_another_ssh_setting_opens() {
        let on = scratch("open");
        let key = on.at("/host_key").display().to_string();
        let made = cmd::capture("ssh-keygen", &["-q", "-t", "ed25519", "-N", "", "-f", &key], None, cmd::SHORT);
        if !made.is_ok_and(|r| r.ok()) {
            eprintln!("skipped: no ssh-keygen that works here");
            return;
        }
        fs::write(on.at("/real"), format!("HostKey {key}\n")).unwrap();
        // None is here, or it refuses to work in a sandbox that calls itself root (a package build).
        if !cmd::capture(SSHD, &["-t", "-f", on.at("/real").to_str().unwrap()], None, cmd::SHORT).is_ok_and(|r| r.ok())
        {
            eprintln!("skipped: no {SSHD} that works here");
            return;
        }
        let with = |before: &str| {
            let sftp = if before.starts_with("Subsystem") { "" } else { "Subsystem sftp internal-sftp\n" };
            fs::write(on.at("/real"), format!("HostKey {key}\n{sftp}{before}{SSHD_CONF_TEXT}")).unwrap();
            make_hub(&on).map_err(|e| e.to_string())
        };
        assert_eq!(with(""), Ok(()));
        assert_eq!(with("Subsystem sftp /usr/lib/openssh/sftp-server -l INFO\n"), Ok(()));
        let why = with("Subsystem other internal-sftp\n").unwrap_err();
        for user in ["vitals", "vitals-desktops"] {
            assert!(why.contains(&format!("without one {user} can't copy files; add `Subsystem sftp ")), "{why}");
        }
        assert_eq!(with("PermitTunnel yes\n"), Ok(()), "for others: stix's block turns it off");
        let tcp = "    DisableForwarding no\n    AllowTcpForwarding yes\n";
        for account in [&SERVERS, &DESKTOPS] {
            let why = with(&format!("Match User {}\n{tcp}", account.user)).unwrap_err();
            let want =
                format!("let {} forward connections (DisableForwarding is no, AllowTcpForwarding is yes", account.user);
            assert!(why.contains(&want) && !why.contains('\n'), "{why}");
        }
        // Forwarding stays off, and a terminal is of no use to them.
        assert_eq!(with("Match User vitals\n    AllowTcpForwarding yes\n    PermitTTY yes\n"), Ok(()));
        assert!(matches!(login_of(&on, &SERVERS, "thishub"), Login::Differs(_)));
        for (line, want) in [
            ("ForceCommand none", "ForceCommand is none"),
            ("PermitTunnel yes", "PermitTunnel is yes"),
            ("MaxSessions 0", "MaxSessions is 0"),
            ("RefuseConnection yes", "RefuseConnection is yes"),
            ("PubkeyAcceptedAlgorithms ecdsa-sha2-nistp256", "without ssh-ed25519"),
        ] {
            let why = with(&format!("Match User vitals\n    {line}\n")).unwrap_err();
            assert!(why.contains(want), "{why}");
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
        // No list of paused servers, whatever it is called.
        std::os::unix::fs::symlink(on.at("/kept"), on.at("/var/server-status/paused")).unwrap();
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
        fs::remove_file(on.at("/var/desktop-status/mine")).unwrap();

        calls(&on);
        fs::write(on.at(DEFAULT_FILE), "STIX_ROLE=node\nSTIX_HUB_HOST=10.0.0.1\n").unwrap();
        let why = make_hub(&on).unwrap_err().to_string();
        assert!(why.contains("a server reporting to 10.0.0.1"), "{why}");
        assert_eq!(calls(&on), "collect_vitals.sh --settings\n", "nothing was done");
        // Nor is a file written over that was meant to give a role. Of two roles the last one counts.
        for (text_there, says) in [
            ("export STIX_ROLE=node\n", "'export STIX_ROLE=node' gives no role"),
            ("STIX_ROLE=node\r\n", "Windows line ends"),
            ("STIX_ROLE=hub\nSTIX_ROLE=node\nSTIX_HUB_HOST=10.0.0.1\n", "a server reporting to 10.0.0.1"),
        ] {
            fs::write(on.at(DEFAULT_FILE), text_there).unwrap();
            let why = make_hub(&on).unwrap_err().to_string();
            assert!(why.contains(says), "{why}");
            assert_eq!(calls(&on), "collect_vitals.sh --settings\n");
            assert_eq!(text(&on, DEFAULT_FILE), text_there);
        }
        // With a server's key here, a file without a role is a damaged one.
        fs::create_dir_all(on.at(NODE_DIR)).unwrap();
        fs::write(on.at("/etc/stix/node_key"), "").unwrap();
        for text_there in NO_ROLE {
            fs::write(on.at(DEFAULT_FILE), text_there).unwrap();
            let why = make_hub(&on).unwrap_err().to_string();
            assert!(why.contains("names no role") && why.ends_with("; nothing was changed"), "{why}");
            assert_eq!(calls(&on), "collect_vitals.sh --settings\n");
            assert_eq!(text(&on, DEFAULT_FILE), text_there);
        }
        // Removed, as setup says, it can be made anew.
        fs::remove_file(on.at(DEFAULT_FILE)).unwrap();
        make_hub(&on).unwrap();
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
                    "PermitTunnel no",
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
}
