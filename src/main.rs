//! stix: simple, exception-only server monitor.
//!
//! This file only reads the command line and dispatches. The dashboard arrives
//! in phase 5; until then `stix` with no arguments says so, and `stix status`
//! gives the same answer as text.

mod cmd;
mod error;
mod fetch;
mod problemlog;
mod setup;
mod sshkey;
mod status;
mod vitals;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::SystemTime;

use error::{Error, ErrorKind, Result};

const USAGE: &str = "\
usage:
  stix                                   the dashboard (not built yet; phase 5)
  stix status                            fetch from the hub and print current problems
                                         (exit 0 none, 1 problems, 3 could not check)
  sudo stix setup hub                    set up this machine as the hub
  sudo stix setup node   [options]       set up this server to report to the hub
  stix setup client      [options]       set up this user to read the hub
  sudo stix hub add-key '<key>' <label>  on the hub: allow one node or client key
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
                eprintln!("stix: could not check: {e}");
                ExitCode::from(3)
            }
        };
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == ErrorKind::Usage => {
            eprintln!("stix: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("stix: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] => Err(Error::new(ErrorKind::Command, "the dashboard is not built yet (phase 5); see `stix --help`")),
        ["--help" | "-h" | "help"] => {
            print!("{USAGE}");
            Ok(())
        }
        ["--version" | "-V"] => {
            println!("stix {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["setup", "hub"] => setup::setup_hub(),
        ["setup", "node", ..] => setup::join(setup::Role::Node, &setup::parse_join_opts(&args[2..])?),
        ["setup", "client", ..] => setup::join(setup::Role::Client, &setup::parse_join_opts(&args[2..])?),
        ["hub", "add-key", ..] => setup::hub_add_key(&args[2..]),
        _ => Err(Error::new(ErrorKind::Usage, format!("unknown command: {}", args.join(" ")))),
    }
}

/// `stix status`: fetch, judge, record changes in the problem log, print.
/// Exit 0 with no problems, 1 with problems (an unreachable hub is one).
fn status() -> Result<ExitCode> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    let home = home.ok_or_else(|| Error::new(ErrorKind::Io, "HOME is not set"))?;
    let xdg = |var: &str| std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from);
    let paths = fetch::Paths::under(&home, xdg("XDG_STATE_HOME"), xdg("XDG_CACHE_HOME"));
    let cfg = fetch::load_config(&paths)?;
    let now = SystemTime::now();
    let fetched = fetch::refresh(&cfg, &paths, now)?;
    let views: Vec<status::ServerView<'_>> = fetched
        .servers
        .iter()
        .map(|c| status::ServerView {
            name: &c.name,
            vitals: c.vitals.as_ref(),
            age: c.age,
            unreadable: c.unreadable.as_deref(),
        })
        .collect();
    let hub = status::HubView { address: &cfg.hub, error: fetched.hub_error.as_deref() };
    let mut problems = status::judge(hub, &views);
    if fetched.hub_error.is_some() {
        problems = status::with_last_shown(problems, problemlog::last_shown(&paths.log));
    }
    problemlog::record(&paths.log, &problems, now)?;
    if problems.is_empty() {
        println!("no problems ({} servers)", fetched.servers.len());
        Ok(ExitCode::SUCCESS)
    } else {
        print!("{}", status::format_problems(&problems));
        Ok(ExitCode::from(1))
    }
}
