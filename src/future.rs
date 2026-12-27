//! Servers whose file is dated in the future: its age says nothing, so what counts is how long
//! this client has seen that same date. A server that still reports sends a new one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::clock;
use crate::fetch::{read_small, remove_if_there, safe_name, write_small, Cached};
use crate::status::{self, Future};

/// One `<file date> <first seen> <name>` line per such server, in epoch seconds, the second by
/// this client's clock.
const FUTURE: &str = ".future";

/// Sets [`Cached::future`]. `hub_now` is the time the servers' ages were measured against and
/// `now` this client's clock. A date counts from the first check that copied it, and goes on
/// counting when the clocks have caught up with it; only a file with another date ends that.
/// Only servers in `copied` get a new entry, and `None` (nothing was fetched) writes nothing.
/// A failure to read or write starts the time afresh and nothing else, so it is ignored.
pub fn note(
    cache: &Path,
    servers: &mut [Cached],
    copied: Option<&BTreeSet<String>>,
    hub_now: SystemTime,
    now: SystemTime,
) {
    let (old, now) = (read(cache), clock::epoch(now));
    let mut text = String::new();
    for s in servers {
        let dated = clock::epoch(hub_now.checked_sub(s.age).unwrap_or(hub_now) + s.ahead);
        let is_ahead = status::in_future(s.ahead);
        let known = old.get(&s.name).filter(|(date, first)| *date == dated && (0..=now).contains(first));
        let is_new = is_ahead && copied.is_some_and(|c| c.contains(&s.name));
        let first = known.map(|(_, first)| *first).or(is_new.then_some(now));
        if let Some(first) = first {
            text += &format!("{dated} {first} {}\n", s.name);
        }
        let first = first.or(is_ahead.then_some(now));
        s.future = first.map(|first| Future { ahead: s.ahead.max(secs(dated - first)), seen_for: secs(now - first) });
    }
    if copied.is_some() {
        let path = cache.join(FUTURE);
        let _ = if text.is_empty() { remove_if_there(&path) } else { write_small(&path, &text) };
    }
}

/// `s` seconds, or none when negative.
fn secs(s: i64) -> Duration {
    Duration::from_secs(u64::try_from(s).unwrap_or(0))
}

/// The date and the first sight of it, by server. A missing or damaged file gives none, or
/// the lines that make sense.
fn read(cache: &Path) -> BTreeMap<String, (i64, i64)> {
    let line = |l: &str| {
        let f: Vec<&str> = l.split(' ').collect();
        let &[date, first, name] = f.as_slice() else { return None };
        safe_name(name).then_some(())?;
        Some((name.to_string(), (date.parse().ok()?, first.parse().ok()?)))
    };
    read_small(&cache.join(FUTURE)).unwrap_or_default().lines().filter_map(line).collect()
}
