//! Servers that are switched off on purpose: the list that the hub keeps of them
//! (`stix hub pause`), and what its lines mean. It is root's, so that no key that reports to the hub
//! can begin a pause.
//!
//! A line is `NAME TIME`, the time in epoch seconds by the hub's clock. It is compared with the time a
//! report arrived at the hub, so no other clock plays a part.

use std::collections::BTreeMap;

use crate::fetch::{safe_name, MAX_SERVERS};
use crate::status::CLOCK_OFF_OVER;

/// The list's name, in the folder above the one of the reports.
pub const FILE: &str = "paused";
/// The name of a client's copy, in its download folder and in its cache.
pub const INCOMING: &str = ".paused";
/// For this long after the pause was set, a report doesn't end it: the server still has to be shut down.
pub const TO_SHUT_DOWN: i64 = 3600;

/// The servers on the list, and since when.
pub type List = BTreeMap<String, i64>;

/// Reads the list: its good lines, and how many others there are. Of two lines for one server the first
/// counts.
pub fn parse(text: &str) -> (List, usize) {
    let mut list = List::new();
    let mut wrong = 0;
    for line in text.lines() {
        match entry(line) {
            Some((name, _)) if list.contains_key(name) || list.len() == MAX_SERVERS => wrong += 1,
            Some((name, since)) => _ = list.insert(name.to_string(), since),
            None => wrong += 1,
        }
    }
    (list, wrong)
}

fn entry(line: &str) -> Option<(&str, i64)> {
    let (name, since) = line.split_once(' ')?;
    let digits = !since.is_empty() && since.bytes().all(|b| b.is_ascii_digit());
    (safe_name(name) && digits).then_some((name, since.parse().ok()?))
}

/// The list as [`parse`] reads it.
pub fn text(list: &List) -> String {
    list.iter().map(|(name, since)| format!("{name} {since}\n")).collect()
}

/// Whether a report that arrived at `report` ended the pause that was set at `since`.
pub fn ended(since: i64, report: i64) -> bool {
    report > since.saturating_add(TO_SHUT_DOWN)
}

/// Whether a pause is dated ahead of the hub's clock, by more than clocks differ: that one doesn't count.
pub fn ahead(since: i64, hub_now: i64) -> bool {
    since > hub_now.saturating_add(CLOCK_OFF_OVER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_name_and_a_time() {
        let good = List::from([("db01".to_string(), 1_798_350_000), ("web03".to_string(), 0)]);
        assert_eq!(parse(&text(&good)), (good, 0));
        assert_eq!(parse(""), (List::new(), 0));
        let wrong = [
            "",
            "web03",
            "web03 ",
            " 5",
            "web03  5",
            "web03 5 ",
            "web03\r5",
            "web03 +5",
            "web03 -5",
            "web03 5 6",
            "web03\t5",
            ".hidden 5",
            "-x 5",
            "a/b 5",
            "\u{1b}[31m 5",
            "web03 99999999999999999999",
        ];
        for line in wrong {
            let want = (List::from([("db01".to_string(), 7)]), 1);
            assert_eq!(parse(&format!("{line}\ndb01 7\n")), want, "{line:?}");
        }
        assert_eq!(parse("web03 5\nweb03 9\n"), (List::from([("web03".to_string(), 5)]), 1), "the first counts");
        let many: String = (0..=MAX_SERVERS).map(|n| format!("s{n} 1\n")).collect();
        let (list, bad) = parse(&many);
        assert_eq!((list.len(), bad), (MAX_SERVERS, 1));
    }

    #[test]
    fn when_a_pause_ends_and_when_it_is_wrong() {
        assert!(!ended(1000, 900) && !ended(1000, 1000 + 3600) && ended(1000, 1001 + 3600));
        assert!(!ahead(1000, 700) && ahead(1000, 699) && !ahead(1000, 5000));
        assert!(!ended(i64::MAX, 5) && !ahead(5, i64::MAX));
    }
}
