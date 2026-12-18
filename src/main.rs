//! stix: simple, exception-only server monitor.
//!
//! This file only reads the command line and dispatches. The dashboard arrives
//! in phase 5; until then `stix` with no arguments says so.

mod cmd;
mod error;
mod setup;
mod sshkey;

use std::process::ExitCode;

use error::{Error, ErrorKind, Result};

const USAGE: &str = "\
usage:
  stix                                   the dashboard (not built yet; phase 5)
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
