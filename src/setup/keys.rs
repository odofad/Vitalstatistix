//! The hub's key lists: `stix hub add-key` and `stix hub forget`.

use std::fs;
use std::io;
use std::path::Path;

use super::account::{Account, DESKTOPS, SERVERS};
use super::pause::{is_paused, unpause};
use super::{hostname_of, read_if_there, require, say, usage, write_atomic, Machine, RunBy};
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::fetch;
use crate::sshkey::{self, Label, PublicKey};

/// What the label of a client's key starts with.
const CLIENT: &str = "client-";
/// What a label can start with.
const KINDS: [&str; 3] = [SERVERS.label, DESKTOPS.label, CLIENT];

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
    // Somebody can have written that list by hand. Only a label that setup could have made is shown, or
    // put in a command.
    let label = Label::parse(label).ok();
    let first = label.as_ref().and_then(|label| match kind {
        // `hub forget` is for machines.
        None => Some(format!(
            "run `sudo sed -i '/[[:space:]]stix:{}[[:space:]]*$/d' {lists}`",
            label.as_str().replace('.', "\\.")
        )),
        Some(_) => {
            let name = label.as_str().strip_prefix(list.label).unwrap_or(label.as_str());
            let finds = fetch::safe_name(name) && labels_of(list, name).iter().any(|l| l == label.as_str());
            finds.then(|| format!("run `sudo stix hub forget {name} --{}`", list.machine))
        }
    });
    let first = first.unwrap_or_else(|| format!("take its line out of {lists} by hand"));
    let whose = kind.map_or("client", |a| a.machine);
    let named = label.map_or(String::new(), |label| format!(", as {label}"));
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
    // A pause can have been set for a name that has nothing else here.
    if has.is_empty() && account.is_none_or(|a| *a == SERVERS) && is_paused(on, name)? && unpause(on, name)? {
        say(&format!("{name} is not paused any more; this hub has no report and no key of it"));
        return Ok(());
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
    // First: a server that gets this name later must not begin as a paused one.
    if *account == SERVERS && unpause(on, name)? {
        say(&format!("{name} is not paused any more"));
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
pub(super) fn is_known(on: &Machine, account: &Account, name: &str) -> Result<bool> {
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
    use super::super::hub::make_hub;
    use super::super::hub::tests::{mode, scratch, text};
    use super::*;
    use crate::cmd;
    use std::env;
    use std::os::unix::fs::PermissionsExt;

    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHVbXUiys61fp05wWaXvxugz4RjauynH/KfyoN0SgiwC test@host";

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
        let label = Label::parse("node01.local").unwrap();
        assert!(!add_key_to(&auth, &key, &label).unwrap());
        assert_eq!(fs::read_to_string(&target).unwrap(), "ROOT SECRET\n");
        let meta = fs::symlink_metadata(&auth).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.permissions().mode() & 0o777, 0o644);
        assert!(fs::read_to_string(&auth).unwrap().contains("stix:node01.local"));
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
            let remove = "`sudo sed -i '/[[:space:]]stix:client-laptop-ann[[:space:]]*$/d' \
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
        // That command does what it says, also with what an editor left there.
        fs::write(on.at(&DESKTOPS.keys()), format!("{KEY2}\tstix:client-laptop-ann \t\n")).unwrap();
        for list in [&SERVERS, &DESKTOPS] {
            let file = on.at(&list.keys()).display().to_string();
            let sed = ["-i", "/[[:space:]]stix:client-laptop-ann[[:space:]]*$/d", &file];
            assert!(cmd::capture("sed", &sed, None, cmd::SHORT).unwrap().ok());
        }
        assert_eq!(labels(&on), [vec!["node-web01"], vec![]]);
        add(&on, KEY2, "desktop-pc9").unwrap();
        // Keys from before labels were checked, and one without any.
        fs::write(on.at(&DESKTOPS.keys()), "").unwrap();
        let by_hand = "take its line out of /etc/stix/authorized_keys/vitals by hand";
        for (label, says) in [
            (" stix:old1", "as old1 (in /etc/stix/authorized_keys/vitals)"),
            (" stix:old1", "`sudo stix hub forget old1 --server`"),
            ("", by_hand),
            // Written by hand: no part of these goes into a command, or on the screen.
            (" stix:client-a'b", by_hand),
            (" stix:client-\u{1b}[31mred", by_hand),
            (" stix:$(id)", by_hand),
            (" stix:-x", by_hand),
            // `hub forget` wouldn't find these.
            (" stix:node-", by_hand),
            (" stix:node-.x", by_hand),
            (" stix:desktop-web01", by_hand),
        ] {
            fs::write(on.at(&SERVERS.keys()), format!("{KEY}{label}\n")).unwrap();
            let why = add(&on, KEY, "desktop-web01").unwrap_err();
            assert!(why.contains(says) && !why.contains("a'b") && !why.contains(['$', '\u{1b}']), "{why}");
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
        let later = "old1 99999999999\nweb03 99999999999\n";
        fs::write(on.at("/var/server-status/paused"), later).unwrap();
        gone("old1", None).unwrap();
        assert_eq!(text(&on, "/var/server-status/paused"), "web03 99999999999\n");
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

    #[test]
    fn forget_ends_the_pause_of_a_name_with_nothing_else() {
        let on = scratch("paused-only");
        make_hub(&on).unwrap();
        let list = on.at("/var/server-status/paused");
        let set = || fs::write(&list, "web03 1798350000\nweb04 1798350000\n").unwrap();
        set();
        let gone = |account| forget(&on, "web03", account).map_err(|e| e.to_string());
        assert!(gone(Some(&DESKTOPS)).unwrap_err().contains("no desktop web03"));
        for account in [None, Some(&SERVERS)] {
            set();
            gone(account).unwrap();
            assert_eq!(fs::read_to_string(&list).unwrap(), "web04 1798350000\n");
            assert!(gone(account).unwrap_err().contains("web03 on this hub, no file and no key"));
        }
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
        for ok in ["node-node01.local", "desktop-pc1", "client-client01-ubuntu", "client-old"] {
            assert!(registration_label(ok).is_ok(), "{ok}");
        }
        for bad in ["node02.local", "node-", "desktop-", "client-", "nodes-x", "-node-x", "node x"] {
            assert!(registration_label(bad).is_err(), "{bad}");
        }
    }
}
