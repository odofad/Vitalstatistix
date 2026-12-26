//! Running external tools (rulebook §10).
//!
//! Tools run from an argument list, never through a shell, with `LC_ALL=C` and a
//! time limit. Captured tools run in their own process group, and the whole group
//! is killed when the limit passes. Interactive tools (`ssh` asking for a
//! password) must stay in the terminal's foreground group to read the keyboard,
//! so on timeout only the tool itself is killed.

use std::io::{IsTerminal, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{Error, ErrorKind, Result};

/// Limit for quick local tools (`ssh-keygen`, `id`, `systemctl`).
pub const SHORT: Duration = Duration::from_secs(30);
/// Limit for network tools without a person waiting on them (`ssh-keyscan`, `scp`).
pub const NETWORK: Duration = Duration::from_secs(90);
/// Limit for tools a person is typing into (`ssh` with password prompts).
pub const INTERACTIVE: Duration = Duration::from_secs(300);

const POLL: Duration = Duration::from_millis(50);

/// A finished tool: its exit status and captured output.
#[derive(Debug)]
pub struct Ran {
    /// How the tool exited.
    pub status: ExitStatus,
    /// Standard output, lossily decoded.
    pub stdout: String,
    /// Standard error, lossily decoded.
    pub stderr: String,
    /// Standard output was longer than [`CAPTURE_MAX`], so its start is missing.
    pub stdout_cut: bool,
}

impl Ran {
    /// True when the tool exited with status 0.
    pub fn ok(&self) -> bool {
        self.status.success()
    }

    /// Standard error folded to one line, for error messages.
    pub fn stderr_line(&self) -> String {
        one_line(&self.stderr)
    }
}

/// Runs `prog` with `args`, capturing output, feeding `stdin` if given.
///
/// # Errors
/// [`ErrorKind::Command`] if the tool cannot start, [`ErrorKind::Timeout`] if it
/// runs past `limit` (its process group is then killed).
pub fn capture(prog: &str, args: &[&str], stdin: Option<&str>, limit: Duration) -> Result<Ran> {
    let mut child = Command::new(prog)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| spawn_error(prog, &e))?;

    let feeder = stdin.map(|text| {
        let mut pipe = child.stdin.take();
        let text = text.to_string();
        thread::spawn(move || {
            if let Some(p) = pipe.as_mut() {
                // A tool that exits without reading its input is not an error here.
                let _ = p.write_all(text.as_bytes());
            }
        })
    });
    let out = reader(child.stdout.take());
    let err = reader(child.stderr.take());

    let status = wait_with_limit(&mut child, limit, true).map_err(|()| timeout_error(prog, limit))?;
    if let Some(f) = feeder {
        let _ = f.join();
    }
    let ((stdout, stdout_cut), (stderr, _)) = (join_reader(out), join_reader(err));
    Ok(Ran { status, stdout, stderr, stdout_cut })
}

/// Runs `prog` with `args` attached to the terminal, for password prompts.
///
/// When stdin is not a terminal (stix run from a script), the tool gets an empty
/// stdin instead of ours, so it cannot swallow the rest of the script. `ssh` and
/// `sudo` read passwords from the terminal itself, so prompts still work when
/// there is one (phase 3 report, P3-07).
///
/// # Errors
/// [`ErrorKind::Command`] if the tool cannot start, [`ErrorKind::Timeout`] if it
/// runs past `limit` (the tool is then killed).
pub fn interactive(prog: &str, args: &[&str], limit: Duration) -> Result<ExitStatus> {
    let mut command = Command::new(prog);
    command.args(args).env("LC_ALL", "C");
    if !stdin_is_terminal() {
        command.stdin(Stdio::null());
    }
    let mut child = command.spawn().map_err(|e| spawn_error(prog, &e))?;
    wait_with_limit(&mut child, limit, false).map_err(|()| timeout_error(prog, limit))
}

/// True when this process's standard input is a terminal.
pub fn stdin_is_terminal() -> bool {
    std::io::stdin().is_terminal()
}

/// Joins text into one line: blank lines dropped, control characters removed,
/// lines separated by "; ", at most 300 characters (the end is kept, after "...").
pub fn one_line(text: &str) -> String {
    let joined = text
        .lines()
        .map(|l| l.chars().filter(|c| !crate::vitals::hidden(*c)).collect::<String>())
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
        .collect::<Vec<_>>()
        .join("; ");
    // Keep the end: ssh puts its verdict last, after any long warning banner.
    let n = joined.chars().count();
    if n <= ONE_LINE_MAX {
        joined
    } else {
        let tail: String = joined.chars().skip(n - (ONE_LINE_MAX - 3)).collect();
        format!("...{tail}")
    }
}

/// Longest error line [`one_line`] gives.
const ONE_LINE_MAX: usize = 300;

/// Most bytes kept from one output stream: the last [`CAPTURE_MAX`], so a tool that floods
/// its output can't fill memory before its time limit (audit A-M17). The pipe is still
/// read to the end, so the tool never blocks on it.
const CAPTURE_MAX: usize = 1024 * 1024;

fn reader<R: Read + Send + 'static>(pipe: Option<R>) -> thread::JoinHandle<(Vec<u8>, bool)> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        let mut cut = false;
        if let Some(mut p) = pipe {
            let mut chunk = [0u8; 8192];
            loop {
                match p.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.len() > 2 * CAPTURE_MAX {
                            buf.drain(..buf.len() - CAPTURE_MAX);
                            cut = true;
                        }
                    }
                }
            }
            if buf.len() > CAPTURE_MAX {
                buf.drain(..buf.len() - CAPTURE_MAX);
                cut = true;
            }
        }
        (buf, cut)
    })
}

/// The stream's text, and whether its start was dropped.
fn join_reader(h: thread::JoinHandle<(Vec<u8>, bool)>) -> (String, bool) {
    let (bytes, cut) = h.join().unwrap_or_default();
    (String::from_utf8_lossy(&bytes).into_owned(), cut)
}

/// Waits for `child`; past `limit` kills it (its whole group when `group`).
/// Returns `Err(())` on timeout.
fn wait_with_limit(child: &mut Child, limit: Duration, group: bool) -> std::result::Result<ExitStatus, ()> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if start.elapsed() < limit => thread::sleep(POLL),
            _ => break,
        }
    }
    if group {
        // The child leads its own process group, so -PID names the group.
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(())
}

fn spawn_error(prog: &str, e: &std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::NotFound {
        Error::new(ErrorKind::Command, format!("{prog} is not installed"))
    } else {
        Error::new(ErrorKind::Command, format!("cannot run {prog}: {e}"))
    }
}

fn timeout_error(prog: &str, limit: Duration) -> Error {
    Error::new(ErrorKind::Timeout, format!("{prog} did not finish within {} s", limit.as_secs()))
}

/// Writes to standard output. A closed pipe (`stix status | head -1`) ends the output
/// quietly instead of panicking, as `println!` would; a full disk is an error.
///
/// # Errors
/// Any write failure other than a closed pipe.
pub fn out(text: &str) -> std::io::Result<()> {
    let mut o = std::io::stdout().lock();
    match o.write_all(text.as_bytes()).and_then(|()| o.flush()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        r => r,
    }
}

/// One line to standard error; a failure to write it is ignored (there is nowhere else to say so).
pub fn err_line(text: &str) {
    let _ = writeln!(std::io::stderr().lock(), "{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_collects_output_and_status() {
        let r = capture("sh", &["-c", "echo out; echo err >&2; exit 3"], None, SHORT).unwrap();
        assert_eq!(r.stdout, "out\n");
        assert_eq!(r.stderr, "err\n");
        assert_eq!(r.status.code(), Some(3));
        assert!(!r.ok());
    }

    #[test]
    fn out_to_a_closed_pipe_is_not_an_error() {
        // `stix about | head -0`: the reader is gone. Run in a child, so this test's own
        // stdout stays open; the child exits 0 instead of panicking (exit 101).
        let exe = std::env::current_exe().unwrap();
        let r = capture(
            "sh",
            &["-c", &format!("{} --exact cmd::tests::print_lots --nocapture | head -c 1 >/dev/null", exe.display())],
            None,
            Duration::from_secs(60),
        )
        .unwrap();
        assert!(!r.stderr.contains("panicked"), "{}", r.stderr);
    }

    #[test]
    fn print_lots() {
        for _ in 0..10_000 {
            out("a line of output that the reader will never see\n").unwrap();
        }
    }

    #[test]
    fn capture_keeps_only_the_tail_of_a_flood() {
        let r = capture("sh", &["-c", "head -c 3000000 /dev/zero; echo END"], None, SHORT).unwrap();
        assert_eq!(r.stdout.len(), CAPTURE_MAX);
        assert!(r.stdout.ends_with("END\n") && r.stdout_cut);
        assert!(!capture("echo", &["short"], None, SHORT).unwrap().stdout_cut);
    }

    #[test]
    fn capture_feeds_stdin() {
        let r = capture("cat", &[], Some("hello\n"), SHORT).unwrap();
        assert_eq!(r.stdout, "hello\n");
    }

    #[test]
    fn capture_times_out_and_kills_the_group() {
        let start = Instant::now();
        let e = capture("sh", &["-c", "sleep 30 & sleep 30"], None, Duration::from_millis(300)).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Timeout);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn missing_tool_is_a_command_error() {
        let e = capture("stix-no-such-tool", &[], None, SHORT).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Command);
        assert!(e.to_string().contains("not installed"));
    }

    #[test]
    fn interactive_leaves_piped_stdin_alone() {
        // Only meaningful when stdin is a pipe or file, as for a scripted run.
        if stdin_is_terminal() {
            return;
        }
        // Exit 0 means the tool saw end-of-input: it was not handed our stdin.
        let status = interactive("sh", &["-c", "if read -r _; then exit 1; fi"], SHORT).unwrap();
        assert!(status.success());
    }

    #[test]
    fn one_line_joins_and_cleans() {
        assert_eq!(
            one_line("scp: Connection closed\n\nHost key verification failed.\r\n"),
            "scp: Connection closed; Host key verification failed."
        );
        assert_eq!(one_line(&"x".repeat(400)).chars().count(), 300);
        let banner = format!("{}\nHost key verification failed.\nscp: Connection closed\n", "@ WARNING @\n".repeat(40));
        assert!(one_line(&banner).ends_with("Host key verification failed.; scp: Connection closed"));
        assert!(one_line(&banner).starts_with("..."));
    }
}
