//! The signals that end stix from outside. Left alone they end it on the spot: the tools of a check
//! go on, and the terminal stays as the dashboard set it, without an echo of what one types.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

use ratatui::crossterm::cursor::Show;
use ratatui::crossterm::terminal::{disable_raw_mode, LeaveAlternateScreen};
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
use signal_hook::{iterator, low_level};

use crate::cmd;
use crate::error::{Ctx, Result};

/// Ctrl-C and Ctrl-\ are keys in the dashboard: there the last two only come from elsewhere (`kill`).
const ENDING: [i32; 4] = [SIGTERM, SIGHUP, SIGINT, SIGQUIT];
/// How long stix may take to end by itself. It can't where its terminal takes no more output.
const PATIENCE: Duration = Duration::from_secs(5);
/// For this long after the first signal another one doesn't count, because one end can bring two:
/// when a terminal's window closes, both the shell and the system send SIGHUP. The dashboard needs
/// about half of it to end by itself.
const SAME_END: Duration = Duration::from_secs(1);
/// How long a stix that is stuck tries to put the old screen back.
const LAST_TRY: Duration = Duration::from_millis(500);

/// Notes the first of the [`ENDING`] signals that comes.
pub struct Signals(Arc<AtomicI32>);

impl Signals {
    /// For the dashboard. The first signal stops the tools and is noted, for the dashboard to end.
    /// Should that not work, the next one after [`SAME_END`] ends stix at once, and so does
    /// [`PATIENCE`].
    ///
    /// # Errors
    /// The system refusing it.
    pub fn listen() -> Result<Self> {
        Self::on_the_first(|first, mut signals| {
            let from = Instant::now();
            cmd::stop_all();
            let mut last = first;
            while from.elapsed() < PATIENCE {
                let next = signals.pending().next();
                if let Some(next) = next.filter(|_| from.elapsed() >= SAME_END) {
                    last = next;
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            give_the_terminal_back();
            end_by(last);
        })
    }

    /// For a command that copies: a signal stops its tools and then ends it, as it does without
    /// this. A tool that was stopped is an error in the command, so it calls [`Signals::follow`]
    /// before it says anything about that.
    ///
    /// # Errors
    /// The system refusing it.
    pub fn stop_the_tools() -> Result<Self> {
        Self::on_the_first(|first, _| {
            cmd::stop_all();
            end_by(first);
        })
    }

    /// Notes the first signal and then does `then`, in a thread of its own. A signal that this
    /// process was started to ignore (`nohup`) stays ignored.
    fn on_the_first(then: impl FnOnce(i32, iterator::Signals) + Send + 'static) -> Result<Self> {
        let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
        let ending: Vec<i32> = ENDING.into_iter().filter(|s| !ignored(&status, *s)).collect();
        let mut signals = iterator::Signals::new(ending).ctx(|| "listening for signals".to_string())?;
        let came = Arc::new(AtomicI32::new(0));
        let note = came.clone();
        thread::spawn(move || {
            let Some(first) = signals.forever().next() else { return };
            note.store(first, Ordering::SeqCst);
            then(first, signals);
        });
        Ok(Self(came))
    }

    /// The signal that came, if one did.
    pub fn came(&self) -> Option<i32> {
        Some(self.0.load(Ordering::SeqCst)).filter(|signal| *signal != 0)
    }

    /// Ends stix the way the signal would have, so that whoever started it sees that. Does nothing
    /// when none came.
    pub fn follow(&self) {
        if let Some(signal) = self.came() {
            end_by(signal);
        }
    }
}

/// For a stix that is stuck. The terminal's settings go first: they don't pass through its output,
/// which may be what holds stix up. The rest does, so it gets [`LAST_TRY`] and no more.
fn give_the_terminal_back() {
    let (tried, done) = mpsc::channel();
    thread::spawn(move || {
        let _ = disable_raw_mode();
        let _ = ratatui::crossterm::execute!(io::stdout(), LeaveAlternateScreen, Show);
        let _ = tried.send(());
    });
    let _ = done.recv_timeout(LAST_TRY);
}

fn end_by(signal: i32) {
    // It comes back only when it doesn't know the signal, and it knows all of `ENDING`.
    let _ = low_level::emulate_default_handler(signal);
}

/// Whether the process with this `/proc/PID/status` ignores `signal`. `SigIgn` is a hexadecimal
/// number, whose lowest bit stands for signal 1.
pub fn ignored(status: &str, signal: i32) -> bool {
    let mask = status.lines().find_map(|l| l.strip_prefix("SigIgn:"));
    let mask = mask.and_then(|m| u64::from_str_radix(m.trim(), 16).ok()).unwrap_or(0);
    mask >> (signal - 1) & 1 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ignored_signals_are_read_from_proc() {
        let status = "Name:\tstix\nSigBlk:\t0000000000004007\nSigIgn:\t0000000000001001\nSigCgt:\t0000000000004006\n";
        assert_eq!(ENDING.map(|s| ignored(status, s)), [false, true, false, false], "only SIGHUP");
        assert_eq!(ENDING.map(|s| ignored("", s)), [false; 4]);
    }
}
