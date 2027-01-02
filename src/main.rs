//! stix: simple, exception-only server monitor.
//!
//! This file only reads the command line and dispatches: `stix` alone opens the
//! dashboard, and `stix status` gives the same answer as text.

mod about;
mod check;
mod clock;
mod cmd;
mod config;
mod desktops;
mod error;
mod fetch;
mod future;
mod listing;
mod paused;
#[cfg(test)]
mod paused_tests;
mod private;
mod problemlog;
mod pull;
mod setup;
mod side;
mod signals;
mod since;
mod smart;
mod sshkey;
mod status;
mod tui;
mod vitals;
mod waits;
mod web;

use std::process::ExitCode;

use error::{Error, ErrorKind, Result};
use side::Side;

const USAGE: &str = "\
usage:
  stix                                   the dashboard (at least 120x36; F1 for help)
  stix status                            fetch from the hub and print current problems
                                         (exit 0 none, 1 problems, 3 could not check)
  stix status --desktops                 the same for the desktops
  stix web [NAME]                        fetch from the hub and list the web pages that the
                                         servers and desktops report, or that one of them does
                                         (exit 0; 1 none of that name, or hub not reached;
                                         3 could not check)
  sudo stix setup hub                    set up this machine as the hub
  sudo stix setup node   [options]       set up this server to report to the hub
  sudo stix setup desktop [options]      set up this desktop to report to the hub
  stix setup client      [options]       set up this user to read the hub
  sudo stix hub add-key '<key>' <label>  on the hub: allow one machine's or client's key
  sudo stix hub forget <name>            on the hub: remove the file and key of a retired server
                                         or desktop (--server or --desktop when both have
                                         the name)
  sudo stix hub pause <name>             on the hub: a server is switched off on purpose, until
                                         it reports again; set it first, then shut it down
  sudo stix hub resume <name>            on the hub: end that now
  sudo stix hub paused                   on the hub: the servers that are paused
  stix about                             version, licence and third-party software
  stix --version | --help

options for setup node / setup desktop / setup client:
  --hub ADDR            the hub's address (asked for if missing)
  --admin USER          an admin user on the hub who can sudo (asked for if missing)
  --fingerprint SHA256:...  the hub host key `setup hub` printed (skips the prompt)
  --no-ssh              don't register over SSH; print the hub command instead
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let checked = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["status"] => Some(status(Side::Servers)),
        ["status", "--desktops"] => Some(status(Side::Desktops)),
        ["web"] => Some(web(None)),
        ["web", server] if !server.starts_with('-') => Some(web(Some(server))),
        _ => None,
    };
    if let Some(done) = checked {
        return match done {
            Ok(code) => code,
            Err(e) => {
                cmd::err_line(&format!("stix: could not check: {e}"));
                ExitCode::from(3)
            }
        };
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == ErrorKind::Usage => {
            cmd::err_line(&format!("stix: {e}\n\n{USAGE}"));
            ExitCode::from(2)
        }
        Err(e) => {
            cmd::err_line(&format!("stix: {e}"));
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    // `--help` anywhere (`stix setup --help`, `stix hub forget -h`) shows the usage.
    if words.iter().any(|w| matches!(*w, "--help" | "-h")) {
        cmd::out(USAGE)?;
        return Ok(());
    }
    match words.as_slice() {
        [] => tui::run(),
        ["--help" | "-h" | "help"] => {
            cmd::out(USAGE)?;
            Ok(())
        }
        ["--version" | "-V"] => {
            cmd::out(&format!("stix {}\n", about::version()))?;
            Ok(())
        }
        ["about"] => {
            cmd::out(&about::full().into_iter().map(|l| l + "\n").collect::<String>())?;
            Ok(())
        }
        ["setup", "hub"] => setup::setup_hub(),
        ["setup", "node", ..] => setup::join(setup::Role::Node, &setup::parse_join_opts(&args[2..])?),
        ["setup", "desktop", ..] => setup::join(setup::Role::Desktop, &setup::parse_join_opts(&args[2..])?),
        ["setup", "client", ..] => setup::join(setup::Role::Client, &setup::parse_join_opts(&args[2..])?),
        ["hub", "add-key", ..] => setup::hub_add_key(&args[2..]),
        ["hub", "forget", ..] => setup::hub_forget(&args[2..]),
        ["hub", "pause", ..] => setup::hub_pause(&args[2..]),
        ["hub", "resume", ..] => setup::hub_resume(&args[2..]),
        ["hub", "paused"] => setup::hub_paused(),
        ["web", ..] => Err(Error::new(ErrorKind::Usage, "web takes one name, of a server or a desktop, or nothing")),
        ["setup", ..] => Err(Error::new(
            ErrorKind::Usage,
            "setup needs a role: setup hub, setup node, setup desktop or setup client",
        )),
        ["hub", ..] => {
            Err(Error::new(ErrorKind::Usage, "hub needs a command: add-key, forget, pause, resume or paused"))
        }
        _ => Err(Error::new(ErrorKind::Usage, format!("unknown command: {}", args.join(" ")))),
    }
}

/// `stix status`: fetch, judge, record changes in the problem log, print. Exit 0 with no problems, 1
/// with problems (an unreachable hub is one). It is about the servers, and says so before the desktops
/// are asked: nothing there holds it up or changes it. With `--desktops` it is about those.
fn status(side: Side) -> Result<ExitCode> {
    let (clean, log_error) = stoppable(|cfg, paths| {
        if side == Side::Desktops && cfg.desktops.is_none() {
            let why = format!(
                "{} has no desktop_user= line, so this client reads no desktops; ",
                private::shown(&paths.config)
            );
            return Err(Error::new(ErrorKind::BadInput, why + "`stix setup client` adds it once the hub has desktops"));
        }
        let (check, rest) = check::run(cfg, paths)?;
        let (local, now) = (clock::Local { offset: clock::local_offset() }, clock::epoch(check.at));
        if side == Side::Servers {
            let counted = check.fetched.listed.map(|names| status::count(names.len(), "server"));
            let off = check.paused.iter().filter(|(_, p)| p.off).map(|(name, p)| (name.as_str(), p.since));
            let paused = status::paused_line(&off.collect::<Vec<_>>(), local);
            cmd::out(&(status::report(&check.problems, counted.as_deref(), local, now) + &paused))?;
            // Without a log the desktops' part has nothing to do here.
            if check.log_error.is_none() {
                let _ = rest.desktops();
            }
            return Ok((check.problems.is_empty(), check.log_error));
        }
        let Some(found) = rest.desktops().transpose()? else { return Ok((true, None)) };
        cmd::out(&found.report(local))?;
        Ok((found.problems.is_empty(), found.log_error))
    })?;
    // What was found is said by then: this is about the log alone.
    if let Some(e) = log_error {
        cmd::err_line(&format!("stix: {e}"));
        return Ok(ExitCode::from(3));
    }
    Ok(if clean { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

/// `stix web`: the web pages that the servers and the desktops report, or one of them. No check: nothing
/// is judged or recorded, and no problem changes the exit code. Exit 1 when there is none of that name,
/// and when the hub gave nothing of a side: then its part of the list is from the last reports.
fn web(only: Option<&str>) -> Result<ExitCode> {
    let (found, desktops) =
        stoppable(|cfg, paths| Ok((fetch::reports(cfg, paths, &fetch::LIMITS)?, cfg.desktops.is_some())))?;
    if let Some(e) = &found.hub_error {
        cmd::err_line(&format!("stix: hub {}; the web pages are those of the last reports", e.detail()));
    } else if let Some(why) = &found.desktops_error {
        cmd::err_line(&format!(
            "stix: desktops could not be read: {}; their web pages are those of the last reports",
            why.trim_end_matches('.')
        ));
    }
    if let Some(name) = only.filter(|name| !found.reports.iter().any(|r| r.name == *name)) {
        cmd::err_line(&nothing_from(name, desktops));
        return Ok(ExitCode::from(1));
    }
    cmd::out(&web::report(&found.reports, only, clock::Local { offset: clock::local_offset() }))?;
    let whole = found.hub_error.is_none() && found.desktops_error.is_none();
    Ok(if whole { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

/// What `stix web NAME` says when there is no such machine, on a client that reads desktops too or not.
fn nothing_from(name: &str, desktops: bool) -> String {
    let machine = if desktops { "machine" } else { "server" };
    format!("stix: no readable report from a {machine} named {}", cmd::one_line(name))
}

/// The work of a command that copies from the hub. A signal ends it as ever, but stops its copying
/// first.
fn stoppable<T>(work: impl FnOnce(&fetch::Config, &fetch::Paths) -> Result<T>) -> Result<T> {
    let paths = check::paths_from_env()?;
    let cfg = fetch::load_config(&paths)?;
    // Without it the work is as good, only an end from outside isn't.
    let signals = signals::Signals::stop_the_tools().ok();
    let done = work(&cfg, &paths);
    signals.iter().for_each(signals::Signals::follow);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn incomplete_commands_name_what_is_missing() {
        for (a, want) in [
            (&["setup"][..], "setup needs a role"),
            (&["setup", "nodes"][..], "setup needs a role"),
            (&["hub"][..], "hub needs a command"),
            (&["web", "a", "b"][..], "one name"),
            (&["web", "-x"][..], "one name"),
            (&["nonsense"][..], "unknown command: nonsense"),
        ] {
            let e = run(&args(a)).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::Usage, "{a:?}");
            assert!(e.to_string().contains(want), "{a:?}: {e}");
        }
    }

    #[test]
    fn web_speaks_of_machines_only_where_desktops_are_read() {
        assert_eq!(nothing_from("nosuch", false), "stix: no readable report from a server named nosuch");
        assert_eq!(nothing_from("nosuch", true), "stix: no readable report from a machine named nosuch");
    }

    /// Not a test of its own: `stix status`, for the one below.
    #[test]
    fn status_itself() {
        if std::env::var_os(ROLE).is_some() {
            let says = match status(Side::Servers) {
                Ok(code) => format!("{code:?}"),
                Err(e) => e.to_string(),
            };
            std::fs::write(check::paths_from_env().unwrap().config.with_file_name("said"), says).unwrap();
        }
    }

    const ROLE: &str = "STIX_STATUS_TEST";

    /// The list first, and then what is wrong with the log, by its own name.
    #[test]
    fn status_without_a_log_says_what_it_found() {
        let home = std::env::temp_dir().join(format!("stix-status-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (conf, log) = (home.join(".config/stix"), home.join(".local/state/stix/problems.log"));
        std::fs::create_dir_all(&conf).unwrap();
        std::fs::create_dir_all(&log).unwrap();
        std::fs::write(conf.join("config"), "hub=10.0.0.1\nuser=vitals\n").unwrap();
        std::fs::write(home.join("sftp"), "#!/bin/sh\necho 'no route' >&2; exit 255\n").unwrap();
        assert!(std::process::Command::new("chmod").arg("755").arg(home.join("sftp")).status().unwrap().success());
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::status_itself", "--nocapture"])
            .env("PATH", format!("{}:{}", home.display(), std::env::var("PATH").unwrap()))
            .envs([("HOME", home.as_os_str()), (ROLE, "1".as_ref())])
            .env_remove("XDG_CACHE_HOME")
            .env_remove("XDG_STATE_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .output()
            .unwrap();
        let (out, err) = (String::from_utf8(ran.stdout).unwrap(), String::from_utf8(ran.stderr).unwrap());
        assert!(out.contains("HUB  10.0.0.1  unreachable: "), "{out}");
        assert!(err.contains("stix: could not read the problem log: "), "{err}");
        assert!(!err.contains("could not check"), "{err}");
        let said = std::fs::read_to_string(conf.join("said")).unwrap();
        assert_eq!(said, format!("{:?}", ExitCode::from(3)));
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Its copying stops with it, whichever signal it is, and it ends by that signal, without a word
    /// about the copying. Left alone, sftp would go on for up to 90 seconds.
    #[test]
    fn a_signal_ends_status_and_its_copying() {
        use std::os::unix::process::ExitStatusExt;
        use std::process::{Command, Stdio};
        use std::time::Duration;
        let ignores = std::fs::read_to_string("/proc/self/status").unwrap();
        let sit = |(name, number): (&str, i32)| {
            let home = std::env::temp_dir().join(format!("stix-status-{name}-{}", std::process::id()));
            let conf = home.join(".config/stix");
            std::fs::create_dir_all(&conf).unwrap();
            std::fs::write(conf.join("config"), "hub=10.0.0.1\nuser=vitals\n").unwrap();
            // It starts one more, as sftp starts ssh.
            let sftp = "#!/bin/sh\nsleep 60 &\necho $$ $! > \"$HOME/new\"; mv \"$HOME/new\" \"$HOME/ids\"; wait\n";
            std::fs::write(home.join("sftp"), sftp).unwrap();
            assert!(Command::new("chmod").arg("755").arg(home.join("sftp")).status().unwrap().success());
            // Without a core file for QUIT.
            let mut stix = Command::new("sh")
                .args(["-c", "ulimit -c 0; exec \"$0\" \"$@\""])
                .arg(std::env::current_exe().unwrap())
                .args(["--exact", "tests::status_itself", "--nocapture"])
                .env("PATH", format!("{}:{}", home.display(), std::env::var("PATH").unwrap()))
                .envs([("HOME", home.as_os_str()), (ROLE, "1".as_ref())])
                .env_remove("XDG_CACHE_HOME")
                .env_remove("XDG_STATE_HOME")
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let mut tries = 0;
            let ids = loop {
                if let Ok(ids) = std::fs::read_to_string(home.join("ids")) {
                    break ids;
                }
                tries += 1;
                assert!(tries < 3000, "{name}: no copying");
                std::thread::sleep(Duration::from_millis(20));
            };
            if !signals::ignored(&ignores, number) {
                let id = stix.id().to_string();
                assert!(Command::new("kill").args([&format!("-{name}"), &id]).status().unwrap().success());
                assert_eq!(stix.wait().unwrap().signal(), Some(number), "{name}");
                let left =
                    |id: &&str| std::fs::read_to_string(format!("/proc/{id}/stat")).is_ok_and(|s| !s.contains(") Z "));
                assert_eq!(ids.split_whitespace().find(left), None, "{name}: the copying goes on");
                assert!(!conf.join("said").exists(), "{name}: it said something");
                let mut err = String::new();
                std::io::Read::read_to_string(&mut stix.stderr.take().unwrap(), &mut err).unwrap();
                assert_eq!(err, "", "{name}");
            }
            let _ = stix.kill();
            let _ = stix.wait();
            std::fs::remove_dir_all(&home).unwrap();
        };
        std::thread::scope(|s| {
            for one in [("TERM", 15), ("HUP", 1), ("INT", 2), ("QUIT", 3)] {
                s.spawn(move || sit(one));
            }
        });
    }

    #[test]
    fn help_anywhere_shows_the_usage() {
        for a in [&["--help"][..], &["setup", "--help"][..], &["hub", "forget", "-h"][..]] {
            assert!(run(&args(a)).is_ok(), "{a:?}");
        }
    }
}
