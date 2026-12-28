//! The signals that end stix from outside. Left alone they end it on the spot: the terminal stays
//! as the dashboard set it, without an echo of what one types, and the tools of a check go on.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use std::{fs, thread};

use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
use signal_hook::{flag, iterator, low_level};

use crate::cmd;
use crate::error::{Ctx, Result};

/// Ctrl-C and Ctrl-\ are keys in the dashboard, so these two only come from elsewhere (`kill`).
const ENDING: [i32; 4] = [SIGTERM, SIGHUP, SIGINT, SIGQUIT];
/// How long stix may take to end by itself. It can't where its terminal takes no more output.
const PATIENCE: Duration = Duration::from_secs(5);

/// Notes the first of the [`ENDING`] signals that comes.
pub(super) struct Signals(Arc<AtomicI32>);

impl Signals {
    /// The first signal stops the tools and is noted, for the dashboard to end. After that the next
    /// one ends stix at once, and so does [`PATIENCE`]. Not sooner, because one end can bring two
    /// signals: when a terminal's window closes, both the shell and the system send SIGHUP.
    ///
    /// A signal that this process was started to ignore (`nohup`) stays ignored.
    ///
    /// # Errors
    /// The system refusing it.
    pub(super) fn listen() -> Result<Self> {
        let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
        let ending: Vec<i32> = ENDING.into_iter().filter(|s| !ignored(&status, *s)).collect();
        let at_once = Arc::new(AtomicBool::new(false));
        for signal in &ending {
            flag::register_conditional_default(*signal, at_once.clone()).ctx(|| format!("signal {signal}"))?;
        }
        let mut signals = iterator::Signals::new(ending).ctx(|| "listening for signals".to_string())?;
        let came = Arc::new(AtomicI32::new(0));
        let note = came.clone();
        thread::spawn(move || {
            let Some(first) = signals.forever().next() else { return };
            note.store(first, Ordering::SeqCst);
            cmd::stop_all();
            at_once.store(true, Ordering::SeqCst);
            thread::sleep(PATIENCE);
            end_by(first);
        });
        Ok(Self(came))
    }

    /// The signal that came, if one did.
    pub(super) fn came(&self) -> Option<i32> {
        Some(self.0.load(Ordering::SeqCst)).filter(|signal| *signal != 0)
    }

    /// Ends stix the way the signal would have, so that whoever started it sees that. Does nothing
    /// when none came.
    pub(super) fn follow(&self) {
        if let Some(signal) = self.came() {
            end_by(signal);
        }
    }
}

fn end_by(signal: i32) {
    // It comes back only when it doesn't know the signal, and it knows all of `ENDING`.
    let _ = low_level::emulate_default_handler(signal);
}

/// Whether the process with this `/proc/PID/status` ignores `signal`. `SigIgn` is a hexadecimal
/// number, whose lowest bit stands for signal 1.
pub(super) fn ignored(status: &str, signal: i32) -> bool {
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
