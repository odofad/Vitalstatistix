//! What the screens say for what is stored: the one table from a vitals file's value to plain
//! words, and the mark of every state.

use ratatui::text::Span;

use super::look;
use super::marks::Mark;
use crate::problemlog::Event;
use crate::status::{ProblemKind, State};
use crate::vitals::{key, value, AppState};

/// Key, stored value, mark, and what the screen says.
const TABLE: [(&str, &str, Mark, &str); 11] = [
    (key::ZFS, "healthy", Mark::Good, "healthy"),
    (key::ZFS, value::NOT_HEALTHY, Mark::Stop, "not healthy"),
    (key::ZFS, value::NOT_PRESENT, Mark::NoValue, "not used"),
    (key::SMART, "healthy", Mark::Good, "healthy"),
    (key::SMART, value::WARNING, Mark::Stop, "a drive is failing"),
    // Unlike a missing GPU, this means that nobody watches the drives.
    (key::SMART, value::NOT_PRESENT, Mark::NoValue, "not checked: no disk smartctl can read"),
    (key::GPU_UTIL, value::NOT_PRESENT, Mark::NoValue, "none fitted"),
    (key::FAIL2BAN, value::NOT_PRESENT, Mark::NoValue, "not installed"),
    (key::FAIL2BAN, "banned 0", Mark::Good, "none banned"),
    (key::UPDATES_AVAILABLE, "yes", Mark::Look, UPDATES_WAITING),
    (key::APPS_DIR, value::UNSAFE, Mark::Look, "not read: /etc/stix/apps.d isn't safe"),
];

pub const UPDATES_WAITING: &str = "updates waiting";

/// What the screen says for the value `stored` of `key`: with a mark if it is a state, and in
/// plain text if it is a figure or a name.
pub fn says(key: &str, stored: Option<&str>) -> Span<'static> {
    let stored = stored.unwrap_or(value::UNKNOWN);
    if stored == value::UNKNOWN {
        return Mark::NoValue.with("unknown");
    }
    if let Some((.., mark, words)) = TABLE.iter().find(|(k, v, ..)| (*k, *v) == (key, stored)) {
        return mark.with(words);
    }
    let words = match (key, stored.strip_prefix(value::BANNED_PREFIX)) {
        (key::FAIL2BAN, Some(n)) => return kind(ProblemKind::Fail2ban).with(&banned(n)),
        // Beside the date of the last upgrade, and nothing to look at.
        (key::UPDATES_AVAILABLE, _) if stored == "no" => "none waiting".to_string(),
        // A value that this version doesn't know.
        _ => stored.replace('_', " "),
    };
    Span::styled(words, look::text())
}

/// For a graphics card that is there and that none of the tools stix asks can read.
pub fn unread_gpu() -> Span<'static> {
    Mark::NoValue.with("not checked: no supported GPU tool")
}

fn banned(n: &str) -> String {
    format!("{n} {} banned", if n == "1" { "address" } else { "addresses" })
}

pub fn state(s: State) -> (Mark, &'static str) {
    match s {
        State::Fresh => (Mark::Good, "fresh"),
        State::Stale => (Mark::Look, "stale"),
        State::Offline => (Mark::Stop, "offline"),
    }
}

pub fn app(s: AppState) -> (Mark, &'static str) {
    match s {
        AppState::Ok => (Mark::Good, "ok"),
        AppState::Problem => (kind(ProblemKind::App), "problem"),
        AppState::Unknown => (Mark::Look, "unknown"),
    }
}

/// The word is the one that the exported log has too.
pub fn event(e: Event) -> &'static str {
    match e {
        Event::Appeared => "APPEARED",
        Event::Resolved => "RESOLVED",
    }
}

/// How bad a problem of this kind is.
pub fn kind(k: ProblemKind) -> Mark {
    level(k.is_serious())
}

/// How bad a problem is.
pub fn level(serious: bool) -> Mark {
    if serious {
        Mark::Stop
    } else {
        Mark::Look
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Key, stored value and what the screen says, for every row.
    pub fn table() -> impl Iterator<Item = (&'static str, &'static str, String)> {
        TABLE.iter().map(|(key, stored, mark, words)| (*key, *stored, format!("{} {words}", mark.symbol())))
    }

    #[test]
    fn stored_values_in_plain_words() {
        for (key, stored, want) in [
            (key::ZFS, Some("not_healthy"), "✖ not healthy"),
            (key::ZFS, Some("unknown"), "— unknown"),
            (key::GPU_UTIL, None, "— unknown"),
            (key::FAIL2BAN, Some("banned 0"), "✓ none banned"),
            (key::FAIL2BAN, Some("banned 3"), "! 3 addresses banned"),
            (key::FAIL2BAN, Some("banned 1"), "! 1 address banned"),
            (key::UPDATES_AVAILABLE, Some("no"), "none waiting"),
            (key::FAILED_UNITS, Some("none"), "none"),
            (key::FAILED_UNITS, Some("unknown"), "— unknown"),
            (key::HOSTNAME, Some("a"), "a"),
            (key::ZFS, Some("some_new_word"), "some new word"),
        ] {
            assert_eq!(says(key, stored).content, want, "{key} {stored:?}");
        }
    }

    /// Serious or a warning: the split that the colours always had.
    #[test]
    fn how_bad_each_kind_is() {
        use ProblemKind as K;
        let serious = [K::Hub, K::Offline, K::Unreadable, K::Duplicate, K::Zfs, K::Smart, K::Disk];
        let warnings = [
            [K::Missing, K::Stale, K::Unit, K::Check, K::Apps, K::App],
            [K::Logins, K::Fail2ban, K::Clock, K::Cpu, K::Mem, K::Gpu],
        ];
        assert!(serious.into_iter().all(|k| kind(k) == Mark::Stop));
        assert!(warnings.concat().into_iter().all(|k| kind(k) == Mark::Look));
    }
}
