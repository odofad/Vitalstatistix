//! The hub's folder listing (`sftp`'s `ls -ln`): which files are there, and which of
//! them a check may copy.
//!
//! File names on the hub are untrusted: anyone with a key can choose them. sftp draws
//! each line itself from the file's attributes, so the size is not the server's text, but
//! a name's newline is printed raw. A name can't hold a `/`, so a line without one is the
//! rest of a name, and the entry above it is dropped with it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::clock;
use crate::fetch::{safe_name, MAX_SERVERS, SUFFIX};
use crate::status::FRESH_UNDER;
use crate::vitals::{ParseError, MAX_FILE};

/// Fields before the path on an `ls -ln` line: mode, links, owner, group, size, month,
/// day, and time or year.
const FIELDS: usize = 8;
const MODE: usize = 0;
const SIZE: usize = 4;
const MONTH: usize = 5;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The reason for a folder that has the name of a report.
pub const A_FOLDER: &str = "on the hub this is a folder, not a report; move it away there";

/// One server's file as the hub lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Why it must not be copied (too large, not a regular file, no size given).
    pub refused: Option<String>,
    /// When to copy it, from how the last fetch went.
    pub turn: Turn,
}

impl Entry {
    /// The time ran out while it was being copied: the link's fault, not a bad fetch.
    pub fn is_cut_off(&self) -> bool {
        self.refused.as_deref() == Some(CUT_OFF)
    }
}

/// The order files are copied in. Those whose turn never came go first, the longest without a
/// copy ahead, so on a link too slow for all of them every server still gets its turn; one
/// that ran out the time goes last, so it can't hold up the same servers twice. One that was
/// too large stays last until it is copied whole, whether or not its turn comes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Turn {
    /// The time ran out before its turn; how many checks in a row it hasn't been copied.
    NotReached(Reverse<u32>),
    /// The last fetch was good, or this is the first.
    #[default]
    Usual,
    /// It arrived bad, or was refused.
    Bad,
    /// It was being copied when the time ran out.
    CutOff,
    /// It was too large, or grew past the limit while it was copied.
    TooLarge,
}

/// What the client's cache says about one name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Past {
    pub turn: Turn,
    /// It has a good copy. Only then does it come before new names: a junk file that never
    /// parsed takes no server's place.
    pub good: bool,
    /// The cache has something of it, good or bad. If not, only its turn is known, and it may
    /// be gone from the hub.
    pub cached: bool,
}

/// Every name in the client's cache.
pub type Known = BTreeMap<String, Past>;

/// Why a file wasn't copied: the time ran out while it was being copied.
pub const CUT_OFF: &str = "still being copied at the time limit";

impl Turn {
    /// The turn after a bad fetch with the recorded reason `why`.
    pub fn after(why: &str) -> Self {
        if why == ParseError::TooLarge.to_string() {
            Self::TooLarge
        } else {
            Self::Bad
        }
    }
}

/// What one check does with the hub's folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The servers this check takes in, by name.
    pub take: Vec<Entry>,
    /// Servers beyond [`MAX_SERVERS`], and known ones a cut listing doesn't show: not
    /// copied, but not gone either.
    pub left_out: Vec<String>,
    /// Servers the time ran out for, in the order they would have been copied.
    pub not_reached: Vec<String>,
    /// The listing was too long to read whole.
    pub cut: bool,
    /// The hub has a list of paused servers, and it didn't come.
    pub no_paused: bool,
    /// When each file was written, as the listing says it (see [`when`]): also of those that aren't copied.
    pub times: BTreeMap<String, String>,
}

impl Plan {
    /// The plan for what `ls -ln <dir>` printed; `cut` when its start was lost. Servers the
    /// client has a good copy of come before the rest, so new files can't push them out.
    pub fn new(stdout: &str, dir: &str, cut: bool, known: &Known) -> Self {
        let (mut take, times): (Vec<Entry>, Vec<Option<String>>) = entries(stdout, dir, cut).into_iter().unzip();
        let times = take.iter().zip(times).filter_map(|(e, time)| Some((e.name.clone(), time?))).collect();
        for e in &mut take {
            e.turn = known.get(&e.name).copied().unwrap_or_default().turn;
        }
        let lost = |n: &str| cut && !take.iter().any(|e| e.name == n);
        let unlisted: Vec<String> = known.iter().filter(|(n, p)| p.cached && lost(n)).map(|(n, _)| n.clone()).collect();
        // Stable, so each group stays in order of name.
        take.sort_by_key(|e| !known.get(&e.name).is_some_and(|p| p.good));
        let mut left_out: Vec<String> =
            take.split_off(take.len().min(MAX_SERVERS)).into_iter().map(|e| e.name).collect();
        left_out.extend(unlisted);
        take.sort_by(|a, b| a.name.cmp(&b.name));
        Self { take, left_out, not_reached: Vec::new(), cut, no_paused: false, times }
    }

    /// The names to copy, in the order to copy them.
    pub fn wanted(&self) -> Vec<&str> {
        let mut w: Vec<&Entry> = self.take.iter().filter(|e| e.refused.is_none()).collect();
        w.sort_by_key(|e| e.turn);
        w.into_iter().map(|e| e.name.as_str()).collect()
    }

    /// The time ran out before the turn of `names`: they are not taken in after all.
    pub fn set_not_reached(&mut self, names: Vec<String>) {
        self.take.retain(|e| !names.contains(&e.name));
        self.not_reached = names;
    }

    /// Whether `name` was not copied for a reason that says nothing about the server: over
    /// the limit, or out of time, before its turn or while it was being copied.
    pub fn is_passed_over(&self, name: &str) -> bool {
        self.left_out.iter().chain(&self.not_reached).any(|n| n == name)
            || self.take.iter().any(|e| e.name == name && e.is_cut_off())
    }

    /// Whether the hub no longer has `name`'s file.
    pub fn is_gone(&self, name: &str) -> bool {
        !self.take.iter().any(|e| e.name == name) && !self.is_passed_over(name)
    }

    /// How many servers within the limit were not copied: refused, cut off or not reached.
    pub fn missing(&self) -> usize {
        self.take.iter().filter(|e| e.refused.is_some()).count() + self.not_reached.len()
    }

    /// When `name`'s file arrived at the hub, in epoch seconds, as far as the listing tells; `now` is the time
    /// here. `known` is that of the newest file that this client had, or has now: the listing leaves out the
    /// seconds, and after half a year the hours. Where they could be the same file they are, else it is the
    /// latest time that it can be. sftp also leaves out the hours of a time ahead of the clock here: when that is
    /// behind the hub's, `hub_now`, a file that just came has only the day, so then it isn't taken for a known one.
    pub fn arrived(&self, name: &str, known: Option<i64>, now: i64, hub_now: i64) -> Option<i64> {
        let time = self.times.get(name)?;
        let (first, last) = when(time, now)?;
        let just_came = !time.contains(':') && last >= hub_now - FRESH_UNDER.as_secs().cast_signed();
        Some(known.filter(|t| !just_came && (first..=last).contains(t)).unwrap_or(last))
    }

    /// The servers that have a file on the hub, copied or not.
    pub fn listed(&self) -> BTreeSet<String> {
        self.take.iter().map(|e| &e.name).chain(&self.left_out).chain(&self.not_reached).cloned().collect()
    }
}

/// The first and the last second that a time in a listing can mean. sftp writes `Dec 27 00:58` for a time within
/// half a year before `now`, else `Dec 27  2025`; in UTC, as `crate::cmd` asks of it.
fn when(time: &str, now: i64) -> Option<(i64, i64)> {
    let f: Vec<&str> = time.split(' ').collect();
    let &[month, day, rest] = f.as_slice() else { return None };
    let month = MONTHS.iter().position(|m| *m == month)? + 1;
    let day: u32 = day.parse().ok()?;
    let at = |year: i64, clock: &str| clock::parse_utc_iso(&format!("{year:04}-{month:02}-{day:02}T{clock}:00Z"));
    if rest.contains(':') {
        let (year, ..) = clock::civil_from_days(now.div_euclid(24 * 3600));
        let times = (year - 1..=year + 1).filter_map(|year| at(year, rest));
        times.min_by_key(|t| t.abs_diff(now)).map(|t| (t, t + 59))
    } else {
        at(rest.parse().ok()?, "00:00").map(|t| (t, t + 24 * 3600 - 1))
    }
}

/// The `<dir>/<name>.vitals` entries with safe names and their times, sorted by name.
fn entries(stdout: &str, dir: &str, cut: bool) -> Vec<(Entry, Option<String>)> {
    let path = format!(" {dir}/");
    // The start of a cut listing is part of a line.
    let stdout = if cut { stdout.split_once('\n').map_or("", |(_, rest)| rest) } else { stdout };
    let mut out: Vec<Option<(Entry, Option<String>)>> = Vec::new();
    // Not `lines()`: it would drop a carriage return that belongs to the name.
    for line in stdout.strip_suffix('\n').unwrap_or(stdout).split('\n') {
        if !line.contains('/') {
            if let Some(last) = out.last_mut() {
                *last = None;
            }
            continue;
        }
        out.push(line.split_once(&path).and_then(|(attributes, file)| entry(attributes, file)));
    }
    let mut out: Vec<(Entry, Option<String>)> = out.into_iter().flatten().collect();
    out.sort_by(|(a, _), (b, _)| a.name.cmp(&b.name));
    out
}

fn entry(attributes: &str, file: &str) -> Option<(Entry, Option<String>)> {
    let name = file.strip_suffix(SUFFIX).filter(|n| safe_name(n))?;
    let f: Vec<&str> = attributes.split_whitespace().collect();
    // An echoed command (`sftp> ls -ln …`) is not an entry; its first word is not a mode.
    let mode = f.get(MODE)?;
    if *mode == "sftp>" {
        return None;
    }
    let size = f.get(SIZE).filter(|_| f.len() == FIELDS).and_then(|s| s.parse::<u64>().ok());
    let refused = match size {
        _ if mode.starts_with('d') => Some(A_FOLDER.to_string()),
        _ if !mode.starts_with('-') => Some("the hub's copy is not a regular file".to_string()),
        Some(s) if s <= MAX_FILE as u64 => None,
        Some(_) => Some(ParseError::TooLarge.to_string()),
        // Never treated as gone: an unexpected line format must not empty the cache.
        None => Some("the hub's listing gives no size for this file".to_string()),
    };
    let time = (f.len() == FIELDS).then(|| f[MONTH..].join(" "));
    Some((Entry { name: name.to_string(), refused, turn: Turn::Usual }, time))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(mode: &str, size: u64, name: &str) -> String {
        format!("{mode}    ? vitals   vitals   {size:>8} Dec 27 00:58 /files/{name}\n")
    }

    fn plan(listing: &str) -> Plan {
        Plan::new(
            &format!("sftp> ls -ln /files\n{listing}sftp> -put \"/home/u/.probe\" /files/.clock-a\n"),
            "/files",
            false,
            &Known::new(),
        )
    }

    fn good(turn: Turn) -> Past {
        Past { turn, good: true, cached: true }
    }

    fn refusal(p: &Plan, name: &str) -> Option<String> {
        p.take.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("{name} is listed")).refused.clone()
    }

    #[test]
    fn only_small_regular_files_are_wanted() {
        let p = plan(
            &[
                line("-rw-r-----", 65_536, "atlimit.vitals"),
                line("-rw-r-----", 65_537, "big.vitals"),
                line("drwxr-xr-x", 40, "dir.vitals"),
                line("-rw-r-----", 3000, "good.vitals"),
                line("-rw-r-----", 5_368_709_120, "huge.vitals"),
                line("lrwxrwxrwx", 11, "link.vitals"),
                line("-rw-r-----", 3000, "notes.txt"),
            ]
            .concat(),
        );
        assert_eq!(p.wanted(), ["atlimit", "good"]);
        assert_eq!(refusal(&p, "big").as_deref(), Some("file larger than 65536 bytes"));
        assert_eq!(refusal(&p, "huge").as_deref(), Some("file larger than 65536 bytes"));
        assert_eq!(refusal(&p, "dir").as_deref(), Some(A_FOLDER));
        assert_eq!(refusal(&p, "link").as_deref(), Some("the hub's copy is not a regular file"));
        assert_eq!(p.take.len(), 6, "the text file is not a server");
    }

    #[test]
    fn unsafe_names_are_not_servers() {
        for name in [
            "-dash.vitals",
            ".hidden.vitals",
            "with space.vitals",
            "good.vitals ",
            "good.vitals\r",
            "tab\tname.vitals",
            r"ctl\007.vitals",
            "-rw-r--r-- 1 0 0 5 Dec 27 00:00 size.vitals",
        ] {
            assert!(plan(&line("-rw-r-----", 5, name)).take.is_empty(), "{name:?}");
        }
    }

    /// sftp prints a newline in a name raw, so one entry can fill two lines.
    #[test]
    fn a_newline_in_a_name_fakes_nothing() {
        let fake = "-rw-r--r--    ? vitals   vitals   10 Dec 27 00:00 fake.vitals";
        let listing = [
            line("-rw-r-----", 9_999_999, "real.vitals"),
            line("-rw-r-----", 5, "real.vitals\n"),
            line("-rw-r-----", 5, &format!("real.vitals\n{fake}")),
            line("-rw-r-----", 5, "ghost.vitals\nsftp> "),
        ]
        .concat();
        let p = plan(&listing);
        assert_eq!(p.take.len(), 1, "{:?}", p.take);
        assert!(refusal(&p, "real").is_some(), "the real entry's size stands");
    }

    #[test]
    fn a_line_without_a_readable_size_is_refused_not_gone() {
        let p = plan("-rw-r-----    ? two words   vitals   3000 Dec 27 00:58 /files/a.vitals\n");
        assert_eq!(refusal(&p, "a").as_deref(), Some("the hub's listing gives no size for this file"));
        assert!(!p.is_gone("a"));
    }

    #[test]
    fn the_first_500_by_name_are_taken_and_the_rest_are_not_gone() {
        let listing: String =
            (0..=MAX_SERVERS).rev().map(|i| line("-rw-r-----", 10, &format!("s{i:03}.vitals"))).collect();
        let p = plan(&listing);
        assert_eq!(p.take.len(), MAX_SERVERS);
        assert_eq!(p.take[0].name, "s000");
        assert_eq!(p.left_out, ["s500"]);
        assert_eq!(p.listed().len(), MAX_SERVERS + 1);
        assert!(!p.is_gone("s500") && p.is_gone("other"));
    }

    #[test]
    fn when_a_file_arrived() {
        let at = |t: &str| clock::parse_utc_iso(t).unwrap();
        let now = at("2027-01-02T04:00:00Z");
        let range = |first: &str, last: &str| Some((at(first), at(last)));
        for (says, want) in [
            ("Jan 2 03:58", range("2027-01-02T03:58:00Z", "2027-01-02T03:58:59Z")),
            ("Jan 2 04:09", range("2027-01-02T04:09:00Z", "2027-01-02T04:09:59Z")),
            ("Dec 27 00:58", range("2026-12-27T00:58:00Z", "2026-12-27T00:58:59Z")),
            ("Feb 3 2026", range("2026-02-03T00:00:00Z", "2026-02-03T23:59:59Z")),
            ("May 4 2031", range("2031-05-04T00:00:00Z", "2031-05-04T23:59:59Z")),
            ("Feb 30 2026", None),
            ("Mai 4 2031", None),
            ("May 4 99999999999", None),
            ("May 4 25:00", None),
            ("May 4", None),
            ("", None),
        ] {
            assert_eq!(when(says, now), want, "{says}");
        }
        let leap = at("2028-03-01T00:30:00Z");
        assert_eq!(when("Feb 29 23:00", leap), range("2028-02-29T23:00:00Z", "2028-02-29T23:00:59Z"));

        // Also of a file that isn't copied. Where it can be the one that is known, it is.
        let listing = [line("-rw-r-----", 99_999, "big.vitals"), line("drwxr-xr-x", 1, "dir.vitals")].concat();
        let p = plan(&listing);
        let (first, last) = (at("2026-12-27T00:58:00Z"), at("2026-12-27T00:58:59Z"));
        for (known, want) in [(None, last), (Some(first + 7), first + 7), (Some(first - 1), last), (Some(now), last)] {
            assert_eq!(p.arrived("big", known, now, now), Some(want), "{known:?}");
        }
        assert_eq!((p.arrived("dir", None, now, now), p.arrived("other", None, now, now)), (Some(last), None));
    }

    /// What sftp printed in UTC at 05:34, of files that came three minutes later, then, and eleven months before.
    /// It leaves out the hour of what is ahead of the clock here.
    #[test]
    fn a_time_without_an_hour() {
        let listing = "sftp> ls -ln /files\n\
            -rw-r--r--    ? 999      988         70000 Jan  2  2027 /files/ahead.vitals\n\
            drwxr-xr-x    ? 999      988          4096 Jan  2  2027 /files/dir.vitals\n\
            -rw-r--r--    ? 999      988           900 Jan  2 05:34 /files/now.vitals\n\
            -rw-r--r--    ? 999      988           900 Feb  3  2026 /files/old.vitals\n";
        let at = |t: &str| clock::parse_utc_iso(t).unwrap();
        let (p, now, hub) = (plan(listing), at("2027-01-02T05:34:16Z"), at("2027-01-02T05:37:30Z"));
        let (end, morning, old) = (at("2027-01-02T23:59:59Z"), at("2027-01-02T01:00:00Z"), at("2026-02-03T04:05:00Z"));
        for name in ["ahead", "dir"] {
            for known in [None, Some(morning), Some(end)] {
                assert_eq!(p.arrived(name, known, now, hub), Some(end), "{name}: not the one of {known:?}");
            }
        }
        assert_eq!(p.arrived("now", Some(morning), now, hub), Some(at("2027-01-02T05:34:59Z")));
        assert_eq!(p.arrived("old", Some(old), now, hub), Some(old));
        // The day before is over for longer than a server is fresh.
        let (now, hub) = (at("2027-01-02T20:00:00Z"), at("2027-01-03T00:14:00Z"));
        assert_eq!(p.arrived("ahead", Some(morning), now, hub), Some(end));
        assert_eq!(p.arrived("ahead", Some(morning), now, hub + 120), Some(morning));
    }

    #[test]
    fn known_servers_come_before_new_ones() {
        let listing: String = (0..MAX_SERVERS)
            .map(|i| line("-rw-r-----", 10, &format!("aaa{i:03}.vitals")))
            .chain([line("-rw-r-----", 10, "zeus.vitals")])
            .collect();
        // Junk fetched before, but never good: known by its bad-fetch record only.
        let junk = |i| (format!("aaa{i:03}"), Past { turn: Turn::Bad, good: false, cached: true });
        let mut known: Known = (0..MAX_SERVERS).map(junk).collect();
        known.insert("zeus".into(), good(Turn::Usual));
        let p = Plan::new(&listing, "/files", false, &known);
        assert!(p.take.iter().any(|e| e.name == "zeus"), "junk can't push a known server out");
        assert_eq!((p.take.len(), p.left_out.as_slice()), (MAX_SERVERS, ["aaa499".to_string()].as_slice()));
    }

    #[test]
    fn files_are_copied_in_order_of_turn() {
        let listing: String =
            ["a", "b", "c", "d", "e"].map(|n| line("-rw-r-----", 10, &format!("{n}.vitals"))).concat();
        let turn = |why: &str| Turn::after(why);
        let known = Known::from([
            ("a".into(), good(Turn::CutOff)),
            ("b".into(), good(turn("last line is not end=1 (incomplete upload)"))),
            ("c".into(), good(Turn::NotReached(Reverse(1)))),
            ("d".into(), good(Turn::Usual)),
        ]);
        let p = Plan::new(&listing, "/files", false, &known);
        assert_eq!(p.wanted(), ["c", "d", "e", "b", "a"]);
        assert!(turn("file larger than 65536 bytes") > Turn::CutOff, "after an honest one");
    }

    #[test]
    fn a_cut_listing_drops_its_first_line_and_calls_nothing_gone() {
        let p = Plan::new(
            &format!("5 Dec 27 00:58 /files/a.vitals\n{}", line("-rw-r-----", 5, "b.vitals")),
            "/files",
            true,
            &Known::from([("a".into(), good(Turn::Usual)), ("other".into(), good(Turn::Usual))]),
        );
        assert_eq!(p.wanted(), ["b"]);
        assert_eq!(p.left_out, ["a", "other"]);
        assert!(!p.is_gone("a") && !p.is_gone("other"));
    }
}
