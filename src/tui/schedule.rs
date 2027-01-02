//! When the next check is due.
//!
//! This computer's clock says so, because it is the only one that goes on while the computer sleeps:
//! `Instant` stands still then. That one is asked too, for the clock can be set back.

use std::time::{Duration, Instant, SystemTime};

/// How far the two clocks may be apart before this computer's counts as set back.
const SLACK: Duration = Duration::from_secs(2);

/// Both clocks at one moment.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub clock: SystemTime,
    pub awake: Instant,
}

impl Now {
    pub fn read() -> Self {
        Self { clock: SystemTime::now(), awake: Instant::now() }
    }
}

/// What a look at the clocks found since the one before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    No,
    /// The computer slept. To this a clock that was set ahead looks the same.
    Slept,
    /// The clock was set back, and that undid what looked like a sleep.
    Undone,
}

/// How many seconds the clock went on alone from `a` to `b`, without the computer being awake.
fn alone(a: Now, b: Now) -> i64 {
    let secs = |d: Duration| i64::try_from(d.as_secs()).unwrap_or(i64::MAX / 4).min(i64::MAX / 4);
    let clock = b.clock.duration_since(a.clock).map_or_else(|back| -secs(back.duration()), secs);
    clock - secs(b.awake.saturating_duration_since(a.awake))
}

/// Whether the computer slept between the two, and didn't only look so for a while.
pub fn slept(from: Now, to: Now) -> bool {
    alone(from, to) > SLACK.as_secs().cast_signed()
}

/// The check after the one that started last.
pub struct Schedule {
    every: Duration,
    started: Instant,
    due: SystemTime,
    /// The last look at the clocks.
    seen: Now,
    /// For how long it slept, in seconds, and when it last woke up.
    asleep: i64,
    woke: Instant,
    /// This is the other try after a check that a sleep spoiled.
    again: bool,
}

impl Schedule {
    /// A check starts `now`, and the next one `every` after it.
    pub fn after(now: Now, every: Duration) -> Self {
        Self { every, started: now.awake, due: now.clock + every, seen: now, asleep: 0, woke: now.awake, again: false }
    }

    /// The check after a sleep didn't reach the hub: one more is due `soon` after `now`, or after the end
    /// of another sleep before that.
    pub fn once_more(now: Now, soon: Duration) -> Self {
        Self { again: true, ..Self::after(now, soon) }
    }

    /// Whether the computer woke up less than `window` before `now`, by the last look: a check that starts
    /// then has another try. The other try itself has none for that sleep.
    pub fn just_woke(&self, now: Now, window: Duration) -> bool {
        let slept = self.asleep > SLACK.as_secs().cast_signed();
        slept && !self.again && now.awake.saturating_duration_since(self.woke) <= window + SLACK
    }

    /// How long until the next check is due; zero once it is. It is never longer than what is left
    /// of `every` awake, and [`SLACK`], whatever became of the clock.
    pub fn left(&mut self, now: Now) -> (Duration, Jump) {
        let limit = SLACK.as_secs().cast_signed();
        let (jump, before) = (alone(self.seen, now), self.asleep);
        self.seen = now;
        let mut found = Jump::No;
        // Less than that is how the clocks differ when one of them is corrected.
        if jump.abs() > limit {
            self.asleep = self.asleep.saturating_add(jump);
            if jump > 0 {
                (self.woke, found) = (now.awake, Jump::Slept);
                if self.again {
                    *self = Self::once_more(now, self.every);
                }
            } else if before > limit && self.asleep <= limit {
                found = Jump::Undone;
            }
        }
        (self.until_due(now), found)
    }

    fn until_due(&mut self, now: Now) -> Duration {
        let awake = now.awake.saturating_duration_since(self.started);
        let longest = self.every.saturating_sub(awake);
        let left = self.due.duration_since(now.clock).unwrap_or_default();
        if left <= longest + SLACK {
            return left;
        }
        self.due = now.clock + longest;
        longest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);
    const EVERY: Duration = Duration::from_secs(600);

    /// This computer, with both its clocks.
    struct Computer(Now);

    impl Computer {
        fn works(&mut self, for_: Duration) {
            self.0.awake += for_;
            self.0.clock += for_;
        }

        fn sleeps(&mut self, for_: Duration) {
            self.0.clock += for_;
        }

        /// How often a check starts in this time, with a look at the clocks every second.
        fn checks(&mut self, s: &mut Schedule, for_: Duration) -> usize {
            let mut n = 0;
            for _ in 0..for_.as_secs() {
                self.works(Duration::from_secs(1));
                let left = s.left(self.0).0;
                assert!(left <= EVERY, "{left:?}");
                if left.is_zero() {
                    n += 1;
                    *s = Schedule::after(self.0, EVERY);
                }
            }
            n
        }
    }

    fn start() -> (Computer, Schedule) {
        let now = Now::read();
        (Computer(now), Schedule::after(now, EVERY))
    }

    #[test]
    fn a_check_every_ten_minutes() {
        let (mut c, mut s) = start();
        assert_eq!(s.left(c.0).0, EVERY);
        assert_eq!(c.checks(&mut s, 9 * MINUTE), 0);
        assert_eq!(s.left(c.0).0, MINUTE);
        assert_eq!(c.checks(&mut s, 51 * MINUTE), 6);
    }

    /// The computer slept past the time: the check is due when it wakes up, and not only after the rest of
    /// the ten minutes awake.
    #[test]
    fn after_a_sleep_a_check_that_was_missed_is_due() {
        let (mut c, mut s) = start();
        c.works(MINUTE);
        c.sleeps(8 * 60 * MINUTE);
        assert_eq!(s.left(c.0).0, Duration::ZERO);
        assert_eq!(c.checks(&mut s, 9 * MINUTE), 1, "one, however many were missed");
        let (mut c, mut s) = start();
        c.works(MINUTE);
        c.sleeps(4 * MINUTE);
        assert_eq!(s.left(c.0).0, 5 * MINUTE, "a short sleep counts as time too");
        // A computer that is never awake for ten minutes at a time.
        let mut n = 0;
        for _ in 0..12 {
            n += c.checks(&mut s, 2 * MINUTE);
            c.sleeps(28 * MINUTE);
        }
        assert_eq!(n, 11);
    }

    /// Set back by a year, or ahead by two: a check comes early at most, and they go on every ten minutes.
    #[test]
    fn a_clock_that_is_set_changes_little() {
        let year = 365 * 24 * 60 * MINUTE;
        let (mut c, mut s) = start();
        c.works(4 * MINUTE);
        c.0.clock -= year;
        assert_eq!(s.left(c.0).0, 6 * MINUTE);
        assert_eq!(c.checks(&mut s, 60 * MINUTE), 6);
        c.works(4 * MINUTE);
        c.0.clock += 2 * year;
        assert_eq!(s.left(c.0).0, Duration::ZERO, "it may have slept");
        assert_eq!(c.checks(&mut s, 60 * MINUTE), 6, "and then as always");
        c.0.clock -= Duration::from_secs(90);
        assert_eq!(c.checks(&mut s, 60 * MINUTE), 6);
    }

    /// A check has another try when the computer woke up just before it, or slept past its time.
    #[test]
    fn a_sleep_just_before_a_check_counts_for_it() {
        let (mut c, mut s) = start();
        c.works(10 * MINUTE);
        assert!(s.left(c.0) == (Duration::ZERO, Jump::No) && !s.just_woke(c.0, MINUTE), "no sleep");
        let (mut c, mut s) = start();
        c.sleeps(60 * MINUTE);
        assert_eq!(s.left(c.0), (Duration::ZERO, Jump::Slept));
        assert!(s.just_woke(c.0, MINUTE), "slept past its time");
        for (awake, counts) in [(30, true), (60, true), (200, false)] {
            let (mut c, mut s) = start();
            c.works(10 * MINUTE - Duration::from_secs(awake + 240));
            c.sleeps(4 * MINUTE);
            assert_eq!(s.left(c.0), (Duration::from_secs(awake), Jump::Slept));
            c.works(Duration::from_secs(awake));
            assert_eq!(s.left(c.0), (Duration::ZERO, Jump::No));
            assert_eq!(s.just_woke(c.0, MINUTE), counts, "{awake} s before it");
        }
    }

    /// Set ahead and back again: as if nothing had been. A small correction after a real sleep undoes nothing.
    #[test]
    fn a_clock_that_is_set_ahead_and_back_was_no_sleep() {
        let hour = 60 * MINUTE;
        let (mut c, mut s) = start();
        let before = c.0;
        c.0.clock += hour;
        assert_eq!(s.left(c.0).1, Jump::Slept);
        assert!(slept(before, c.0));
        c.works(MINUTE);
        c.0.clock -= hour;
        assert_eq!(s.left(c.0), (9 * MINUTE, Jump::Undone));
        assert!(!s.just_woke(c.0, MINUTE) && !slept(before, c.0));
        let (mut c, mut s) = start();
        c.sleeps(hour);
        s.left(c.0);
        c.0.clock -= Duration::from_secs(20);
        assert_eq!(s.left(c.0).1, Jump::No);
        assert!(s.just_woke(c.0, MINUTE));
    }

    /// The other try is due a minute after the check that failed. Another sleep starts that minute afresh, as the
    /// network is gone again. It has no other try for a sleep before it.
    #[test]
    fn one_other_try_after_a_sleep() {
        const YEAR: i64 = 365 * 24 * 3600;
        let half = Duration::from_secs(30);
        // What goes on after half of that minute: how long the clock goes on alone, and what is left then.
        let cases = [("nothing", 0, half), ("another sleep", 8 * 3600, MINUTE), ("set ahead", YEAR, MINUTE)];
        let set_back = [("set back", -YEAR, half)];
        for (what, alone, left) in cases.into_iter().chain(set_back) {
            let (mut c, _) = start();
            let mut s = Schedule::once_more(c.0, MINUTE);
            c.works(half);
            assert_eq!(s.left(c.0).0, half, "{what}");
            let by = Duration::from_secs(alone.unsigned_abs());
            c.0.clock = if alone < 0 { c.0.clock - by } else { c.0.clock + by };
            assert_eq!(s.left(c.0).0, left, "{what}");
            c.works(left);
            assert_eq!(s.left(c.0).0, Duration::ZERO, "{what}");
            assert!(!s.just_woke(c.0, MINUTE), "{what}: there is no third");
            let mut s = Schedule::after(c.0, EVERY);
            assert_eq!(c.checks(&mut s, 30 * MINUTE), 3, "{what}: and then as always");
        }
    }
}
