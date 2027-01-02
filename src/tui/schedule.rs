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

/// The check after the one that started last.
pub struct Schedule {
    every: Duration,
    started: Instant,
    due: SystemTime,
    /// The last look at the clocks.
    seen: Now,
    /// The check came due while the computer slept.
    late: bool,
    /// This is the other try after such a check; there is no third.
    again: bool,
}

impl Schedule {
    /// A check starts `now`, and the next one `every` after it.
    pub fn after(now: Now, every: Duration) -> Self {
        Self { every, started: now.awake, due: now.clock + every, seen: now, late: false, again: false }
    }

    /// The check after a sleep didn't reach the hub: one more is due `soon` after `now`.
    pub fn once_more(now: Now, soon: Duration) -> Self {
        Self { again: true, ..Self::after(now, soon) }
    }

    /// Whether the check is due because the computer slept past its time, and has another try. To this
    /// a clock that was set ahead looks the same.
    pub fn is_late(&self) -> bool {
        self.late && !self.again
    }

    /// How long until the next check is due; zero once it is. It is never longer than what is left
    /// of `every` awake, and [`SLACK`], whatever became of the clock.
    pub fn left(&mut self, now: Now) -> Duration {
        let left = self.until_due(now);
        let passed = now.clock.duration_since(self.seen.clock).unwrap_or_default();
        let slept = passed > now.awake.saturating_duration_since(self.seen.awake) + SLACK;
        self.late |= slept && left.is_zero();
        self.seen = now;
        left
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
                let left = s.left(self.0);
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
        assert_eq!(s.left(c.0), EVERY);
        assert_eq!(c.checks(&mut s, 9 * MINUTE), 0);
        assert_eq!(s.left(c.0), MINUTE);
        assert_eq!(c.checks(&mut s, 51 * MINUTE), 6);
    }

    /// The computer slept past the time: the check is due when it wakes up, and not only after the rest of
    /// the ten minutes awake.
    #[test]
    fn after_a_sleep_a_check_that_was_missed_is_due() {
        let (mut c, mut s) = start();
        c.works(MINUTE);
        c.sleeps(8 * 60 * MINUTE);
        assert_eq!(s.left(c.0), Duration::ZERO);
        assert_eq!(c.checks(&mut s, 9 * MINUTE), 1, "one, however many were missed");
        let (mut c, mut s) = start();
        c.works(MINUTE);
        c.sleeps(4 * MINUTE);
        assert_eq!(s.left(c.0), 5 * MINUTE, "a short sleep counts as time too");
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
        assert_eq!(s.left(c.0), 6 * MINUTE);
        assert_eq!(c.checks(&mut s, 60 * MINUTE), 6);
        c.works(4 * MINUTE);
        c.0.clock += 2 * year;
        assert_eq!(s.left(c.0), Duration::ZERO, "it may have slept");
        assert_eq!(c.checks(&mut s, 60 * MINUTE), 6, "and then as always");
        c.0.clock -= Duration::from_secs(90);
        assert_eq!(c.checks(&mut s, 60 * MINUTE), 6);
    }

    /// A check that a sleep made late has one other try, a minute after it failed: neither another sleep nor
    /// a clock that is set takes it away, and it has no other try itself.
    #[test]
    fn one_other_try_after_a_sleep() {
        let (mut c, mut s) = start();
        c.works(10 * MINUTE);
        assert!(s.left(c.0).is_zero() && !s.is_late(), "on time");
        let (mut c, mut s) = start();
        c.works(MINUTE);
        c.sleeps(4 * MINUTE);
        s.left(c.0);
        c.works(5 * MINUTE);
        assert!(s.left(c.0).is_zero() && !s.is_late(), "on time, though it slept before");
        let (mut c, mut s) = start();
        c.sleeps(60 * MINUTE);
        assert!(s.left(c.0).is_zero() && s.is_late());
        c.works(MINUTE);
        assert!(s.left(c.0).is_zero() && s.is_late(), "until the check starts");

        const YEAR: i64 = 365 * 24 * 3600;
        // What goes on in that minute: seconds awake, and seconds that the clock alone goes on.
        let cases = [
            ("half of it", 30, 0, false),
            ("all of it", 60, 0, true),
            ("another sleep", 0, 8 * 3600, true),
            ("set back", 0, -YEAR, false),
            ("set ahead", 0, YEAR, true),
        ];
        for (what, awake, alone, due) in cases {
            let mut s = Schedule::once_more(c.0, MINUTE);
            assert_eq!(s.left(c.0), MINUTE);
            c.works(Duration::from_secs(awake));
            let by = Duration::from_secs(alone.unsigned_abs());
            c.0.clock = if alone < 0 { c.0.clock - by } else { c.0.clock + by };
            assert_eq!((s.left(c.0).is_zero(), s.is_late()), (due, false), "{what}");
            c.works(MINUTE);
            assert!(s.left(c.0).is_zero() && !s.is_late(), "{what}");
            let mut s = Schedule::after(c.0, EVERY);
            assert_eq!(c.checks(&mut s, 30 * MINUTE), 3, "{what}: and then as always");
        }
    }
}
