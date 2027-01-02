//! Running external tools (rulebook §10).
//!
//! Tools run from an argument list, never through a shell, with `LC_ALL=C` and a
//! time limit. Captured tools run in their own process group, and the whole group
//! is killed when the limit passes. What a tool leaves behind with its output still open
//! doesn't hold stix up either. Interactive tools (`ssh` asking for a
//! password) must stay in the terminal's foreground group to read the keyboard,
//! so on timeout only the tool itself is killed.

use std::fs::{File, OpenOptions};
use std::io::{IsTerminal, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::private;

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
    RUNNING.capture(prog, args, stdin, limit)
}

/// Stops every tool that [`capture`] runs, and lets it start no more; for the end of stix, whose
/// tools would go on without it. Each such `capture` fails, so that nobody takes what came until
/// then for an answer. Waits for them, for [`GRACE`] at most.
pub fn stop_all() {
    RUNNING.stop();
}

/// The tools of this process.
static RUNNING: Tools = Tools(Mutex::new(Running { stopped: false, groups: Vec::new() }));

/// What [`capture`] runs now.
struct Tools(Mutex<Running>);

struct Running {
    /// No tool may start any more.
    stopped: bool,
    /// The process groups, each with the id of the tool that leads it.
    groups: Vec<u32>,
}

impl Tools {
    /// Nothing that holds the lock can panic halfway through a change.
    fn now(&self) -> MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stop(&self) {
        let mut now = self.now();
        now.stopped = true;
        now.groups.iter().for_each(|id| kill_group(*id));
        drop(now);
        let start = Instant::now();
        while !self.now().groups.is_empty() && start.elapsed() < GRACE {
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// See [`capture`].
    fn capture(&self, prog: &str, args: &[&str], stdin: Option<&str>, limit: Duration) -> Result<Ran> {
        let stopped = || Error::new(ErrorKind::Command, format!("{prog} was stopped, because stix ends"));
        let mut now = self.now();
        if now.stopped {
            return Err(stopped());
        }
        let child = start(prog, args, stdin.is_some())?;
        let id = child.id();
        now.groups.push(id);
        drop(now);
        let ran = watch(child, prog, stdin, limit);
        let mut now = self.now();
        now.groups.retain(|g| *g != id);
        if now.stopped {
            return Err(stopped());
        }
        ran
    }
}

/// Starts `prog` in a process group of its own, with its outputs to be read.
fn start(prog: &str, args: &[&str], with_stdin: bool) -> Result<Child> {
    let mut command = Command::new(prog);
    if prog == "sftp" {
        // The times in its listings are read (`crate::listing`), and have no zone.
        command.env("TZ", "UTC0");
    }
    command
        .args(args)
        .env("LC_ALL", "C")
        // The collector's other settings file, for its tests. `stix setup` writes the real one, and must
        // ask about that one.
        .env_remove("STIX_CONFIG")
        .stdin(if with_stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| spawn_error(prog, &e))
}

/// Feeds `child` and takes in what it says, until it has ended or `limit` has passed.
fn watch(mut child: Child, prog: &str, stdin: Option<&str>, limit: Duration) -> Result<Ran> {
    if let Some((mut pipe, text)) = child.stdin.take().zip(stdin.map(str::to_string)) {
        // It ends when the tool has read it all, or when nobody can read it any more. A tool that
        // exits without reading its input is not an error here.
        thread::spawn(move || pipe.write_all(text.as_bytes()));
    }
    let done = collect(&mut child, limit);
    if !matches!(done, Ok(Some(_))) {
        kill_group(child.id());
        let _ = child.kill();
        // Not without a limit: one that waits for a dead disk doesn't end, killed or not.
        let _ = ends_within(&mut child, GRACE);
    }
    let done = done.ctx(|| format!("reading what {prog} says"))?;
    let (status, mut out, mut err) = done.ok_or_else(|| timeout_error(prog, limit))?;
    let (stdout, stderr) = (out.text(), err.text());
    Ok(Ran { status, stdout, stderr, stdout_cut: out.cut })
}

/// Reads both outputs of `child` until it has ended and they are closed. Something that it
/// started can live on and keep them open: that gets [`GRACE`], within `limit`, and is then
/// stopped if it is still in the tool's process group. `None` when `limit` passes first.
///
/// All that the tool itself wrote is there also then: it is in the pipe before the tool ends, and
/// one [`Output::take_in`] after that takes in more than a pipe holds.
fn collect(child: &mut Child, limit: Duration) -> std::io::Result<Option<(ExitStatus, Output, Output)>> {
    let start = Instant::now();
    let mut out = Output::of(child.stdout.take())?;
    let mut err = Output::of(child.stderr.take())?;
    let mut ended = None;
    loop {
        if ended.is_none() {
            ended = child.try_wait()?.map(|status| (status, limit.min(start.elapsed() + GRACE)));
        }
        let more = out.take_in() | err.take_in();
        match ended {
            Some((status, _)) if out.pipe.is_none() && err.pipe.is_none() => return Ok(Some((status, out, err))),
            Some((status, until)) if start.elapsed() >= until => {
                kill_group(child.id());
                return Ok(Some((status, out, err)));
            }
            None if start.elapsed() >= limit => return Ok(None),
            _ if !more => thread::sleep(POLL),
            _ => {}
        }
    }
}

/// How long an output may stay open once the tool has ended.
pub const GRACE: Duration = Duration::from_secs(1);

/// One output of a tool, and what it has said there so far.
#[derive(Default)]
struct Output {
    /// `None` once it is closed.
    pipe: Option<File>,
    bytes: Vec<u8>,
    /// Its start was dropped, see [`CAPTURE_MAX`].
    cut: bool,
}

impl Output {
    /// Opens the pipe a second time, so that reading it doesn't wait: the standard library can't
    /// change that for one that is open.
    fn of(pipe: Option<impl AsRawFd>) -> std::io::Result<Self> {
        let again = |p: &_| {
            let path = format!("/proc/self/fd/{}", AsRawFd::as_raw_fd(p));
            OpenOptions::new().read(true).custom_flags(private::O_NONBLOCK).open(path)
        };
        Ok(Self { pipe: pipe.as_ref().map(again).transpose()?, ..Self::default() })
    }

    /// Takes in what is there now, 1 MB at most. Whether there was anything.
    fn take_in(&mut self) -> bool {
        let mut chunk = [0u8; 8192];
        let before = self.pipe.is_some();
        let mut any = false;
        for _ in 0..128 {
            let Some(pipe) = &mut self.pipe else { break };
            match pipe.read(&mut chunk) {
                Ok(n) if n > 0 => {
                    any = true;
                    self.bytes.extend_from_slice(&chunk[..n]);
                    if self.bytes.len() > 2 * CAPTURE_MAX {
                        self.keep_the_end();
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Ok(_) | Err(_) => self.pipe = None,
            }
        }
        any || before != self.pipe.is_some()
    }

    fn text(&mut self) -> String {
        self.keep_the_end();
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    fn keep_the_end(&mut self) {
        if let Some(over) = self.bytes.len().checked_sub(CAPTURE_MAX).filter(|over| *over > 0) {
            self.bytes.drain(..over);
            self.cut = true;
        }
    }
}

/// Runs `prog` with `args` attached to the terminal, for password prompts.
///
/// When stdin is not a terminal (stix run from a script), the tool gets an empty
/// stdin instead of ours, so it cannot swallow the rest of the script. `ssh` and
/// `sudo` read passwords from the terminal itself, so prompts still work when
/// there is one.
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
    wait_with_limit(&mut child, limit).map_err(|()| timeout_error(prog, limit))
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
/// its output can't fill memory before its time limit. The pipe is still
/// read to the end, so the tool never blocks on it.
const CAPTURE_MAX: usize = 1024 * 1024;

/// Kills what is left of the process group that the tool with this process id leads.
fn kill_group(id: u32) {
    // -PID names the group. The number is not given to another process while the group exists.
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{id}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Waits for `child`; past `limit` kills it. Returns `Err(())` on timeout.
fn wait_with_limit(child: &mut Child, limit: Duration) -> std::result::Result<ExitStatus, ()> {
    ends_within(child, limit).ok_or_else(|| {
        let _ = child.kill();
        let _ = ends_within(child, GRACE);
    })
}

/// How `child` ended; `None` when it is still there after `limit`.
fn ends_within(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if start.elapsed() < limit => thread::sleep(POLL),
            _ => return None,
        }
    }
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

    /// In a child, which has it set: a test can't change its own environment safely.
    #[test]
    fn a_tool_never_gets_the_other_settings_file() {
        if std::env::var_os("STIX_CONFIG").is_none() {
            let name = "cmd::tests::a_tool_never_gets_the_other_settings_file";
            let mut child = Command::new(std::env::current_exe().unwrap());
            let out = child.args(["--exact", name]).env("STIX_CONFIG", "/other").output().unwrap();
            assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"), "{out:?}");
            return;
        }
        let r = capture("sh", &["-c", "echo \"${STIX_CONFIG-unset}\""], None, SHORT).unwrap();
        assert_eq!(r.stdout, "unset\n");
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
        assert!(start.elapsed() < Duration::from_secs(15));
    }

    /// The tool ends, but something it started lives on and has one of its outputs open. That
    /// must not keep stix reading for as long as it lives.
    #[test]
    fn an_output_that_stays_open_holds_nothing_up() {
        for kept in ["2>/dev/null", ">/dev/null"] {
            let start = Instant::now();
            let tool = format!("echo out; echo err >&2; setsid sleep 20 {kept} & exit 3");
            let r = capture("sh", &["-c", &tool], None, SHORT).unwrap();
            assert!(start.elapsed() < Duration::from_secs(15), "{kept}: {:?}", start.elapsed());
            assert_eq!((r.stdout.as_str(), r.stderr.as_str(), r.status.code()), ("out\n", "err\n", Some(3)), "{kept}");
        }
    }

    /// The same, and it writes without end.
    #[test]
    fn a_flood_after_the_end_holds_nothing_up() {
        let start = Instant::now();
        let r = capture("sh", &["-c", "echo out; setsid timeout 20 yes 2>/dev/null &"], None, SHORT).unwrap();
        assert!(start.elapsed() < Duration::from_secs(15) && r.ok(), "{:?}", start.elapsed());
        assert!(r.stdout.starts_with("out\n") || r.stdout_cut);
    }

    /// All that the tool wrote before it ended counts, however much that is.
    #[test]
    fn nothing_the_tool_wrote_is_lost() {
        let tool = "head -c 900000 /dev/zero | tr '\\0' x; echo END; setsid sleep 20 2>/dev/null &";
        let r = capture("sh", &["-c", tool], None, SHORT).unwrap();
        assert!(r.stdout.len() == 900_004 && r.stdout.ends_with("xEND\n") && !r.stdout_cut, "{}", r.stdout.len());
    }

    #[test]
    fn a_child_left_behind_is_stopped() {
        let r = capture("sh", &["-c", "sleep 20 & echo $!"], None, SHORT).unwrap();
        let stat = || std::fs::read_to_string(format!("/proc/{}/stat", r.stdout.trim())).unwrap_or_default();
        let gone = || stat().is_empty() || stat().contains(") Z ");
        // It is killed by then, which takes effect a moment later.
        for _ in 0..100 {
            if gone() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("{}", stat());
    }

    /// Stix ends while a tool works, whose child lives on without it.
    #[test]
    fn at_the_end_every_tool_is_stopped() {
        let tools = std::sync::Arc::new(Tools(Mutex::new(Running { stopped: false, groups: Vec::new() })));
        let marker = std::env::temp_dir().join(format!("stix-stop-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let script = format!("echo part; (while echo x >> {}; do sleep 0.05; done) & wait", marker.display());
        let works = {
            let tools = tools.clone();
            thread::spawn(move || tools.capture("sh", &["-c", &script], None, SHORT))
        };
        while !marker.exists() {
            thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        tools.stop();
        assert!(start.elapsed() < GRACE, "it was there to be stopped");
        let written = || std::fs::metadata(&marker).unwrap().len();
        let then = written();
        assert_eq!(works.join().unwrap().unwrap_err().to_string(), "sh was stopped, because stix ends");
        assert_eq!(
            tools.capture("true", &[], None, SHORT).unwrap_err().to_string(),
            "true was stopped, because stix ends"
        );
        thread::sleep(Duration::from_millis(300));
        assert_eq!(written(), then, "its child too");
        std::fs::remove_file(&marker).unwrap();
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
