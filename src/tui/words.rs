//! What the screens say for what is stored: the one table from a vitals file's value to plain
//! words, and the mark of every state.

use ratatui::text::Span;

use super::look;
use super::marks::Mark;
use crate::problemlog::Event;
use crate::status::{ProblemKind, State};
use crate::vitals::{key, value, AppState};

/// Key, stored value, mark, and what the screen says.
const TABLE: [(&str, &str, Mark, &str); 12] = [
    (key::ZFS, "healthy", Mark::Good, "healthy"),
    (key::ZFS, value::NOT_HEALTHY, Mark::Stop, "not healthy"),
    (key::ZFS, value::NOT_PRESENT, Mark::NoValue, "no pools"),
    (key::SMART, "healthy", Mark::Good, "healthy"),
    (key::SMART, value::WARNING, Mark::Stop, "a drive is failing"),
    // Unlike a missing GPU, this means that nobody watches the drives.
    (key::SMART, value::NOT_PRESENT, Mark::NoValue, "not checked (no smartctl or SMART disk)"),
    (key::GPU_UTIL, value::NOT_PRESENT, Mark::NoValue, "not present"),
    (key::FAIL2BAN, value::NOT_PRESENT, Mark::NoValue, "not installed"),
    (key::FAIL2BAN, "banned 0", Mark::Good, "none banned"),
    (key::UPDATES_AVAILABLE, "yes", Mark::Look, UPDATES_WAITING),
    (key::UPDATES_AVAILABLE, "no", Mark::Good, "no updates waiting"),
    (key::APPS_DIR, value::UNSAFE, Mark::Look, "/etc/stix/apps.d is not safe; no app health read"),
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
        (key::FAIL2BAN, Some(n)) => return kind(ProblemKind::Fail2ban).with(&format!("{n} banned")),
        // A value that this version doesn't know.
        _ => stored.replace('_', " "),
    };
    Span::styled(words, look::text())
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
        AppState::Problem => (Mark::Stop, "problem"),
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
    match k {
        ProblemKind::Hub
        | ProblemKind::Offline
        | ProblemKind::Unreadable
        | ProblemKind::Duplicate
        | ProblemKind::Zfs
        | ProblemKind::Smart
        | ProblemKind::Disk => Mark::Stop,
        _ => Mark::Look,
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
            (key::FAIL2BAN, Some("banned 3"), "! 3 banned"),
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
