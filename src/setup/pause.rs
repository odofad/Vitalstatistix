//! `stix hub pause`, `resume` and `paused`: the hub's list of servers that are switched off on purpose
//! (`crate::paused`).

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::account::{DESKTOPS, SERVERS};
use super::keys::is_known;
use super::{clear_temp, hostname_of, read_if_there, require, say, usage, write_atomic_for, Machine, RunBy};
use crate::clock::{self, Local};
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::fetch::{self, MAX_SERVERS};
use crate::paused::{self, List};
use crate::status::{count, OFFLINE_OVER};

/// Held while the list is read and written anew. Only root gets into its folder.
const LOCK: &str = "/run/stix/paused.lock";
const LOCK_HANGS: Duration = Duration::from_secs(20);

/// `sudo stix hub pause <name>`: until it reports again, clients show this server as paused and not as
/// OFFLINE or MISSING.
///
/// # Errors
/// [`ErrorKind::Usage`] or [`ErrorKind::BadInput`] for the name, or a failing file step.
pub fn hub_pause(args: &[String]) -> Result<()> {
    let name = one_name("pause", args)?;
    require(RunBy::Root, "hub pause")?;
    pause(&Machine::this(), name, clock::epoch(SystemTime::now()))
}

/// `sudo stix hub resume <name>`: ends a pause.
///
/// # Errors
/// As [`hub_pause`]; also when the server isn't paused.
pub fn hub_resume(args: &[String]) -> Result<()> {
    let name = one_name("resume", args)?;
    require(RunBy::Root, "hub resume")?;
    resume(&Machine::this(), name)
}

/// `sudo stix hub paused`: the servers that are paused.
///
/// # Errors
/// The list can't be read or written.
pub fn hub_paused() -> Result<()> {
    require(RunBy::Root, "hub paused")?;
    let (now, local) = (clock::epoch(SystemTime::now()), Local { offset: clock::local_offset() });
    shown(&Machine::this(), local, now)?.iter().for_each(|line| say(line));
    Ok(())
}

fn one_name<'a>(command: &str, args: &'a [String]) -> Result<&'a str> {
    let [name] = args else {
        return Err(usage(format!("hub {command} needs exactly one name: the server's, as stix shows it")));
    };
    if fetch::safe_name(name) {
        Ok(name)
    } else {
        Err(Error::new(ErrorKind::BadInput, format!("bad name {name:?}")))
    }
}

/// The work of [`hub_pause`].
fn pause(on: &Machine, name: &str, now: i64) -> Result<()> {
    let bad = |why: String| Err(Error::new(ErrorKind::BadInput, why));
    is_hub(on)?;
    if hostname_of(on)? == name {
        return bad(format!("{name} is this hub; it can't be paused"));
    }
    let known = is_known(on, &SERVERS, name)?;
    if !known && is_known(on, &DESKTOPS, name)? {
        return bad(format!(
            "{name} is a desktop; one that is switched off is no problem, so there is nothing to pause"
        ));
    }
    let last = last_report(on, name)?;
    if last.is_some_and(|last| paused::ended(now, last)) {
        return bad(format!(
            "the last report of {name} is dated ahead of this hub's clock, so the pause would end at once; \
             check the hub's clock with `date`, or wait for the next report"
        ));
    }
    change(on, |list| {
        if list.len() >= MAX_SERVERS && !list.contains_key(name) {
            return bad(format!("{MAX_SERVERS} servers are paused already, and the list takes no more"));
        }
        list.insert(name.to_string(), now);
        Ok(())
    })?;
    say(&format!("{name} is paused; clients show it so from their next check"));
    if !known {
        say(&format!("Warning: this hub has no report and no key of {name}. Is that its name, as stix shows it?"));
    }
    let silent = i64::try_from(OFFLINE_OVER.as_secs()).unwrap_or(i64::MAX);
    if last.is_some_and(|last| now - last <= silent) {
        say(&format!("Shut {name} down within the hour, or pause it again: a report after that ends the pause."));
    } else {
        say("The pause ends with its next report after this hour.");
    }
    Ok(())
}

/// The work of [`hub_resume`].
fn resume(on: &Machine, name: &str) -> Result<()> {
    is_hub(on)?;
    if unpause(on, name)? {
        say(&format!("{name} is not paused any more; clients judge it as usual from their next check"));
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::BadInput,
            format!("{name} is not paused; `sudo stix hub paused` lists those that are"),
        ))
    }
}

/// Takes `name` off the list; returns whether it was paused.
pub(super) fn unpause(on: &Machine, name: &str) -> Result<bool> {
    change(on, |list| Ok(list.remove(name).is_some()))
}

/// Whether a server of that name is paused.
pub(super) fn is_paused(on: &Machine, name: &str) -> Result<bool> {
    Ok(paused::parse(&read_if_there(&list_of(on))?.unwrap_or_default()).0.contains_key(name))
}

fn list_of(on: &Machine) -> PathBuf {
    on.at(SERVERS.chroot).join(paused::FILE)
}

fn busy(process: Option<u32>) -> Error {
    let process = process.map(|id| format!(" (process {id})")).unwrap_or_default();
    let msg =
        format!("another `stix hub` command is running{process}; nothing was changed, try again when it has ended");
    Error::new(ErrorKind::Timeout, msg)
}

/// What [`hub_paused`] says.
fn shown(on: &Machine, local: Local, now: i64) -> Result<Vec<String>> {
    is_hub(on)?;
    let list = change(on, |list| Ok(list.clone()))?;
    if list.is_empty() {
        return Ok(vec!["No server is paused.".to_string()]);
    }
    let width = list.keys().map(String::len).max().unwrap_or(0);
    let line = |(name, since): (&String, &i64)| {
        let what = if paused::ahead(*since, now) {
            format!("dated ahead of this hub's clock, so it doesn't count; `sudo stix hub pause {name}` sets it again")
        } else {
            format!("paused since {}", local.day_time(*since))
        };
        format!("{name:width$}  {what}")
    };
    Ok(list.iter().map(line).collect())
}

fn is_hub(on: &Machine) -> Result<()> {
    if on.at(&SERVERS.keys()).is_file() {
        Ok(())
    } else {
        Err(Error::new(ErrorKind::Command, "no vitals key list here; run this on the hub"))
    }
}

/// When the last report of this server arrived, in epoch seconds.
fn last_report(on: &Machine, name: &str) -> Result<Option<i64>> {
    let file = on.at(SERVERS.files).join(format!("{name}.vitals"));
    match fs::symlink_metadata(&file) {
        Ok(about) => Ok(Some(about.mtime())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::from(e)).ctx(|| format!("checking {}", file.display())),
    }
}

/// Changes the list, as the only one at it, and writes it if something in it is another. What is over goes:
/// the pauses that a report has ended, and lines that are none.
fn change<T>(on: &Machine, how: impl FnOnce(&mut List) -> Result<T>) -> Result<T> {
    change_within(LOCK_HANGS, on, how)
}

fn change_within<T>(longest: Duration, on: &Machine, how: impl FnOnce(&mut List) -> Result<T>) -> Result<T> {
    let _lock = fetch::lock_or(&on.at(LOCK), longest, &|_| (), &busy)?;
    let (chroot, file) = (on.at(SERVERS.chroot), list_of(on));
    clear_temp(&file)?;
    let before = read_if_there(&file)?.unwrap_or_default();
    let (mut list, wrong) = paused::parse(&before);
    for (name, since) in list.clone() {
        if last_report(on, &name)?.is_some_and(|last| paused::ended(since, last)) {
            list.remove(&name);
        }
    }
    let done = how(&mut list)?;
    let after = paused::text(&list);
    if after != before {
        let group = fs::metadata(&chroot).ctx(|| format!("checking {}", SERVERS.chroot))?.gid();
        write_atomic_for(&file, &after, 0o640, Some(group))?;
        if wrong > 0 {
            say(&format!("note: took {} that stix can't read out of {}", count(wrong, "line"), file.display()));
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::super::hub::make_hub;
    use super::super::hub::tests::{mode, scratch, text};
    use super::*;
    use std::thread;

    const LIST: &str = "/var/server-status/paused";
    const NOW: i64 = 1_798_350_000;
    const UTC: Local = Local { offset: 0 };

    fn hub(name: &str) -> Machine {
        let on = scratch(name);
        fs::create_dir_all(on.at("/run")).unwrap();
        make_hub(&on).unwrap();
        on
    }

    /// The last report of a server, which arrived then.
    fn report(on: &Machine, name: &str, at: i64) {
        let file = fs::File::create(on.at(SERVERS.files).join(format!("{name}.vitals"))).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(at).unwrap())).unwrap();
    }

    fn why<T>(done: Result<T>) -> String {
        done.err().unwrap().to_string()
    }

    #[test]
    fn a_pause_is_set_shown_and_ended() {
        let on = hub("pause");
        assert_eq!(shown(&on, UTC, NOW).unwrap(), ["No server is paused."]);
        assert!(!on.at(LIST).exists(), "nothing to write");
        report(&on, "web03", NOW - 60);
        pause(&on, "web03", NOW).unwrap();
        pause(&on, "nosuch", NOW + 60).unwrap();
        assert_eq!(text(&on, LIST), "nosuch 1798350060\nweb03 1798350000\n");
        assert_eq!(mode(&on, LIST), 0o640);
        let group = |path: &str| fs::metadata(on.at(path)).unwrap().gid();
        assert_eq!(group(LIST), group("/var/server-status"), "the account can read it");
        let lines = ["nosuch  paused since 27 Dec 2026 05:41", "web03   paused since 27 Dec 2026 05:40"];
        assert_eq!(shown(&on, UTC, NOW).unwrap(), lines);
        // Once more: it counts from then.
        pause(&on, "web03", NOW + 1800).unwrap();
        assert!(text(&on, LIST).contains("web03 1798351800\n"));
        // Reports while it is shut down don't end it, and a later one does.
        report(&on, "web03", NOW + 1800 + 3600);
        assert_eq!(shown(&on, UTC, NOW).unwrap().len(), 2);
        report(&on, "web03", NOW + 1801 + 3600);
        assert_eq!(shown(&on, UTC, NOW).unwrap().len(), 1);
        assert_eq!(text(&on, LIST), "nosuch 1798350060\n");
        assert!(why(resume(&on, "web03")).contains("web03 is not paused"));
        resume(&on, "nosuch").unwrap();
        assert_eq!(text(&on, LIST), "");
        fs::remove_dir_all(&on.root).unwrap();
    }

    #[test]
    fn what_can_not_be_paused() {
        let on = hub("not-paused");
        assert!(why(pause(&on, "thishub", NOW)).contains("is this hub"));
        fs::write(on.at(DESKTOPS.files).join("pc1.vitals"), "x").unwrap();
        assert!(why(pause(&on, "pc1", NOW)).contains("pc1 is a desktop"));
        report(&on, "ahead", NOW + 3601);
        assert!(why(pause(&on, "ahead", NOW)).contains("dated ahead of this hub's clock"));
        assert!(!on.at(LIST).exists());
        // A server can have a desktop's name.
        report(&on, "pc1", NOW);
        pause(&on, "pc1", NOW).unwrap();
        let full: String = (0..MAX_SERVERS).map(|n| format!("s{n} 1\n")).collect();
        fs::write(on.at(LIST), &full).unwrap();
        assert!(why(pause(&on, "web03", NOW)).contains("500 servers are paused already"));
        pause(&on, "s7", NOW).unwrap();
        for args in [&[][..], &["a", "b"][..]] {
            let args: Vec<String> = args.iter().map(ToString::to_string).collect();
            assert_eq!(one_name("pause", &args).unwrap_err().kind(), ErrorKind::Usage);
        }
        for name in ["a b", "../x", ".x", "--all", "a\nb"] {
            assert_eq!(one_name("pause", &[name.to_string()]).unwrap_err().kind(), ErrorKind::BadInput, "{name:?}");
        }
        fs::remove_file(on.at(&SERVERS.keys())).unwrap();
        assert!(why(pause(&on, "web03", NOW)).contains("run this on the hub"));
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// Lines that are none go with the next change; one dated ahead stays and is said.
    #[test]
    fn a_list_with_wrong_lines() {
        let on = hub("wrong-lines");
        fs::write(on.at(LIST), format!("nonsense\nlater {}\nweb03 {NOW}\n", NOW + 86400)).unwrap();
        let lines = shown(&on, UTC, NOW).unwrap();
        assert!(lines[0].starts_with("later  dated ahead of this hub's clock"), "{lines:?}");
        assert_eq!(text(&on, LIST), format!("later {}\nweb03 {NOW}\n", NOW + 86400));
        // Something that is no file is not followed or written over.
        fs::remove_file(on.at(LIST)).unwrap();
        fs::create_dir(on.at(LIST)).unwrap();
        fs::write(on.at(LIST).join("kept"), "x").unwrap();
        assert!(why(pause(&on, "web03", NOW)).contains("is a folder"));
        fs::remove_dir_all(&on.root).unwrap();
    }

    /// A command that was killed, or found the disk full, leaves a part of the new list beside the old one.
    #[test]
    fn what_a_stopped_command_left_goes() {
        let on = hub("left-over");
        let left = on.at("/var/server-status/.paused.stix-tmp");
        fs::write(on.at(LIST), format!("web03 {NOW}\n")).unwrap();
        fs::write(&left, "web").unwrap();
        assert_eq!(shown(&on, UTC, NOW).unwrap().len(), 1, "one that writes nothing itself");
        assert!(!left.exists());
        fs::write(&left, "web").unwrap();
        assert!(why(resume(&on, "nosuch")).contains("is not paused"));
        assert!(!left.exists() && text(&on, LIST) == format!("web03 {NOW}\n"));
        fs::remove_dir_all(&on.root).unwrap();
    }

    #[test]
    fn a_held_lock_says_who_has_it() {
        let on = hub("held");
        let held = fetch::lock_file(&on.at(LOCK), LOCK_HANGS, &|_| ()).unwrap();
        let said = why(change_within(Duration::from_millis(200), &on, |list| Ok(list.len())));
        let who = format!("another `stix hub` command is running (process {})", std::process::id());
        assert!(said.starts_with(&who) && !said.contains("check"), "{said}");
        drop(held);
        fs::remove_dir_all(&on.root).unwrap();
    }

    #[test]
    fn two_at_once_lose_nothing() {
        let on = hub("at-once");
        thread::scope(|s| {
            for n in 0..8 {
                let on = &on;
                s.spawn(move || change(on, |list| Ok(list.insert(format!("s{n}"), NOW))).unwrap());
            }
        });
        assert_eq!(text(&on, LIST).lines().count(), 8);
        fs::remove_dir_all(&on.root).unwrap();
    }
}
