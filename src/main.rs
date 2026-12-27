//! stix: simple, exception-only server monitor.
//!
//! This file only reads the command line and dispatches: `stix` alone opens the
//! dashboard, and `stix status` gives the same answer as text.

mod about;
mod check;
mod clock;
mod cmd;
mod config;
mod error;
mod fetch;
mod future;
mod listing;
mod private;
mod problemlog;
mod pull;
mod setup;
mod since;
mod smart;
mod sshkey;
mod status;
mod tui;
mod vitals;
mod waits;

use std::process::ExitCode;

use error::{Error, ErrorKind, Result};

const USAGE: &str = "\
usage:
  stix                                   the dashboard (at least 120x36; F1 for help)
  stix status                            fetch from the hub and print current problems
                                         (exit 0 none, 1 problems, 3 could not check)
  sudo stix setup hub                    set up this machine as the hub
  sudo stix setup node   [options]       set up this server to report to the hub
  stix setup client      [options]       set up this user to read the hub
  sudo stix hub add-key '<key>' <label>  on the hub: allow one node or client key
  sudo stix hub forget <name>            on the hub: remove a retired server's file and key
  stix about                             version, licence and third-party software
  stix --version | --help

options for setup node / setup client:
  --hub ADDR            the hub's address (asked for if missing)
  --admin USER          an admin user on the hub who can sudo (asked for if missing)
  --fingerprint SHA256:...  the hub host key `setup hub` printed (skips the prompt)
  --no-ssh              don't register over SSH; print the hub command instead
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["status"] {
        return match status() {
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
        [] => {
            let done = tui::run();
            // A check or a ping may still be at work.
            cmd::stop_all();
            done
        }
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
        ["setup", "client", ..] => setup::join(setup::Role::Client, &setup::parse_join_opts(&args[2..])?),
        ["hub", "add-key", ..] => setup::hub_add_key(&args[2..]),
        ["hub", "forget", ..] => setup::hub_forget(&args[2..]),
        ["setup", ..] => Err(Error::new(ErrorKind::Usage, "setup needs a role: setup hub, setup node or setup client")),
        ["hub", ..] => Err(Error::new(ErrorKind::Usage, "hub needs a command: hub add-key or hub forget")),
        _ => Err(Error::new(ErrorKind::Usage, format!("unknown command: {}", args.join(" ")))),
    }
}

/// `stix status`: fetch, judge, record changes in the problem log, print.
/// Exit 0 with no problems, 1 with problems (an unreachable hub is one).
fn status() -> Result<ExitCode> {
    let paths = check::paths_from_env()?;
    let cfg = fetch::load_config(&paths)?;
    let check::Check { fetched, problems, .. } = check::run(&cfg, &paths)?;
    cmd::out(&status::report(&problems, fetched.listed.map(|names| names.len())))?;
    Ok(if problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) })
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
            (&["nonsense"][..], "unknown command: nonsense"),
        ] {
            let e = run(&args(a)).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::Usage, "{a:?}");
            assert!(e.to_string().contains(want), "{a:?}: {e}");
        }
    }

    #[test]
    fn help_anywhere_shows_the_usage() {
        for a in [&["--help"][..], &["setup", "--help"][..], &["hub", "forget", "-h"][..]] {
            assert!(run(&args(a)).is_ok(), "{a:?}");
        }
    }
}
