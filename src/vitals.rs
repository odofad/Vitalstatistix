//! One vitals file: parsing and key names (docs/PLAN.md, "Vitals file contract").
//!
//! Files are untrusted (rulebook §16): size and line length are capped, control
//! characters are stripped from values, and a file must start with `schema=1`,
//! end with `end=1` and hold every required key. Keys this client does not know
//! are kept but ignored, so the format can grow within `schema=1`.

use std::collections::BTreeMap;
use std::fmt;

/// Vitals key names (rulebook §14): no key is spelled as a literal elsewhere.
pub mod key {
    pub const SCHEMA: &str = "schema";
    pub const HOSTNAME: &str = "hostname";
    pub const NPROC: &str = "nproc";
    pub const TIMESTAMP: &str = "timestamp";
    pub const LOAD: &str = "load";
    pub const LOAD_PCT: &str = "load_pct";
    pub const MEM_USED_PCT: &str = "mem_used_pct";
    pub const ROOT_PCT: &str = "root_pct";
    pub const ZFS: &str = "zfs";
    pub const FAILED_UNITS: &str = "failed_units";
    pub const FAILED_LOGINS: &str = "failed_logins";
    pub const GPU_UTIL: &str = "gpu_util";
    /// Optional, with `gpu_util=not_present`: the graphics cards that no tool there can read.
    pub const GPU_CARD: &str = "gpu_card";
    pub const SMART: &str = "smart";
    /// Optional: `smart` is `warning` because a drive warns, and none is failing. Its words, or empty.
    pub const SMART_WARNING: &str = "smart_warning";
    /// Optional: `smart` is `warning` because a drive that was failing is gone. The last day it was there.
    pub const SMART_LAST_SEEN: &str = "smart_last_seen";
    /// Optional: `smart` is `warning` because a drive was failing, nobody noted which, and one that is there gives
    /// no verdict. `failing`, or `maybe` when that has been so for 30 days.
    pub const SMART_UNSURE: &str = "smart_unsure";
    pub const UPTIME: &str = "uptime";
    pub const IPS: &str = "ips";
    pub const LAST_LOGIN: &str = "last_login";
    /// Only from a desktop: `ssh` when its last login was one over SSH, not at the screen.
    pub const LAST_LOGIN_VIA: &str = "last_login_via";
    pub const FAILED_UNITS_IGNORED: &str = "failed_units_ignored";
    pub const SUDO_RECENT: &str = "sudo_recent";
    pub const LAST_UPGRADE: &str = "last_upgrade";
    pub const UPDATES_AVAILABLE: &str = "updates_available";
    pub const FAIL2BAN: &str = "fail2ban";
    pub const HISTORY_COUNT: &str = "history_count";
    pub const END: &str = "end";
    pub const APPS_DIR: &str = "apps_dir";
    /// Optional: how full `/home` is, when it is a local file system of its own.
    pub const HOME_PCT: &str = "home_pct";
    /// Optional: `/etc/machine-id`, to tell two machines with one hostname apart.
    pub const MACHINE_ID: &str = "machine_id";
    /// Optional: the tools that didn't answer the collector in time.
    pub const PROBES_HUNG: &str = "probes_hung";
    /// Optional: the readings that were asked for and got no answer, `READING:TOOL` each, or `none`; in a
    /// sample only when there are any. Without it nobody can tell why a reading is unknown.
    pub const PROBES_FAILED: &str = "probes_failed";
    /// Optional: the web pages, `web_1_name`, `web_1_addr`, `web_1_note` and on (`web.rs`).
    pub const WEB_PREFIX: &str = "web_";
    pub const APP_PREFIX: &str = "app_";
    pub const PROBLEMS_SUFFIX: &str = "_problems";

    /// Keys every file must have (the same list as `tests/check_vitals.sh`).
    pub const REQUIRED: &[&str] = &[
        SCHEMA,
        HOSTNAME,
        NPROC,
        TIMESTAMP,
        LOAD,
        LOAD_PCT,
        MEM_USED_PCT,
        ROOT_PCT,
        ZFS,
        FAILED_UNITS,
        FAILED_LOGINS,
        GPU_UTIL,
        SMART,
        UPTIME,
        IPS,
        LAST_LOGIN,
        SUDO_RECENT,
        LAST_UPGRADE,
        UPDATES_AVAILABLE,
        FAIL2BAN,
        HISTORY_COUNT,
        END,
    ];
}

/// Values the collector writes, compared by name rather than by literal.
pub mod value {
    pub const NONE: &str = "none";
    pub const UNKNOWN: &str = "unknown";
    pub const NOT_HEALTHY: &str = "not_healthy";
    pub const NOT_PRESENT: &str = "not_present";
    pub const WARNING: &str = "warning";
    pub const UNSAFE: &str = "unsafe";
    pub const STOPPED: &str = "stopped";
    pub const BANNED_PREFIX: &str = "banned ";
    pub const LOCAL: &str = "local";
    pub const BY_HAND: &str = "hand";
    pub const APP_OK: &str = "ok";
    pub const APP_PROBLEM: &str = "problem";
}

/// The only schema this client reads.
pub const SCHEMA_VERSION: &str = "1";
/// Largest file accepted, in bytes.
pub const MAX_FILE: usize = 64 * 1024;
/// Longest line accepted, in bytes.
pub const MAX_LINE: usize = 4096;
const END_LINE: &str = "end=1";

/// Why a file was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// Over [`MAX_FILE`] bytes.
    TooLarge,
    /// The first line is not `schema=...`.
    NoSchema,
    /// A schema this client does not know.
    UnsupportedSchema(String),
    /// The last line is not `end=1`: a half-written upload.
    Truncated,
    /// A line that is blank, too long or not `key=value` (1-based line number).
    BadLine(usize),
    /// A key that appears twice.
    Duplicate(String),
    /// A required key is missing.
    Missing(&'static str),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(f, "file larger than {MAX_FILE} bytes"),
            Self::NoSchema => f.write_str("first line is not schema="),
            Self::UnsupportedSchema(v) => write!(f, "schema {v} is not supported"),
            Self::Truncated => f.write_str("last line is not end=1 (incomplete upload)"),
            Self::BadLine(n) => write!(f, "line {n} is not key=value"),
            Self::Duplicate(k) => write!(f, "key {k} appears twice"),
            Self::Missing(k) => write!(f, "missing key {k}"),
        }
    }
}

/// The state of one registered app (docs/app-health.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppState {
    Ok,
    Problem,
    Unknown,
}

/// One app's health as written in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppHealth {
    /// App name as registered, e.g. `resolve-sync`.
    pub name: String,
    pub state: AppState,
    /// Problem records, or the one reason for `unknown`; empty for `ok`.
    pub records: Vec<String>,
}

/// The most apps one file reports, as the collector (docs/app-health.md).
pub const MAX_APPS: usize = 16;
/// The most problem records per app.
pub const MAX_RECORDS: usize = 5;
/// The most hung tools taken from one file; more than the collector's `PROBE_TOOLS`.
pub const MAX_HUNG: usize = 16;
/// The most readings without an answer taken from one sample: more than there are, with the apps.
const MAX_NO_ANSWERS: usize = 40;
/// The longest words of a drive that warns (`SMART_WORDS_MAX` in `collect_vitals.sh`).
const MAX_DRIVE_WORDS: usize = 40;
/// The longest problem record or tool name, in characters.
pub const MAX_RECORD_CHARS: usize = 120;

/// A parsed vitals file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vitals {
    values: BTreeMap<String, String>,
}

impl Vitals {
    /// Parses a vitals file.
    ///
    /// # Errors
    /// A [`ParseError`] saying why the file is not usable.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        if text.len() > MAX_FILE {
            return Err(ParseError::TooLarge);
        }
        let lines: Vec<&str> = text.strip_suffix('\n').unwrap_or(text).split('\n').collect();
        if lines.last() != Some(&END_LINE) {
            return Err(ParseError::Truncated);
        }
        let mut values = BTreeMap::new();
        for (i, line) in lines.iter().enumerate() {
            let (k, v) = split_line(line).ok_or(ParseError::BadLine(i + 1))?;
            if i == 0 && k != key::SCHEMA {
                return Err(ParseError::NoSchema);
            }
            let v = if is_percentage(k) { percentage(v) } else { clean_value(v) };
            if values.insert(k.to_string(), v).is_some() {
                return Err(ParseError::Duplicate(k.to_string()));
            }
        }
        let schema = values.get(key::SCHEMA).map(String::as_str).unwrap_or_default();
        if schema != SCHEMA_VERSION {
            return Err(ParseError::UnsupportedSchema(schema.to_string()));
        }
        if let Some(missing) = key::REQUIRED.iter().find(|k| !values.contains_key(**k)) {
            return Err(ParseError::Missing(missing));
        }
        Ok(Self { values })
    }

    /// The value of `key`, if present.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// The value of `key` in history sample `n` (1 = newest earlier sample).
    pub fn history(&self, n: u32, key: &str) -> Option<&str> {
        if n > self.history_count() {
            return None;
        }
        self.get(&format!("history_{n}_{key}"))
    }

    /// The value of `key` in sample `n`: 0 is now, 1 the newest earlier one.
    pub fn sample(&self, n: u32, key: &str) -> Option<&str> {
        if n == 0 {
            self.get(key)
        } else {
            self.history(n, key)
        }
    }

    /// The words of a drive that warns while none is failing, in sample `n`; empty when it has none, or none
    /// that may be shown. `None` when no drive warns, or one is failing.
    pub fn drive_warning(&self, n: u32) -> Option<&str> {
        let words =
            self.sample(n, key::SMART_WARNING).filter(|_| self.sample(n, key::SMART) == Some(value::WARNING))?;
        // As the collector's `drive_words`. The words go to every screen and into the log.
        let plain = |c: char| c.is_ascii_alphanumeric() || " .,:/()%+-".contains(c);
        Some(if words.len() <= MAX_DRIVE_WORDS && words.chars().all(plain) { words.trim() } else { "" })
    }

    /// Whether a drive that was failing is gone, by sample `n`: noon UTC of the last day it was there, which is
    /// that day in nearly every time zone, or `None` when that can't be read.
    pub fn drive_gone(&self, n: u32) -> Option<Option<i64>> {
        let day =
            self.sample(n, key::SMART_LAST_SEEN).filter(|_| self.sample(n, key::SMART) == Some(value::WARNING))?;
        Some(crate::clock::parse_utc_iso(&format!("{day}T12:00:00Z")))
    }

    /// Whether it is so because a drive without a verdict can be the one that was failing, in sample `n`, and
    /// whether that still counts as a failure.
    pub fn drive_unsure(&self, n: u32) -> Option<bool> {
        let word = self.sample(n, key::SMART_UNSURE).filter(|_| self.sample(n, key::SMART) == Some(value::WARNING))?;
        Some(word != "maybe")
    }

    /// How many history samples the file holds.
    pub fn history_count(&self) -> u32 {
        self.get(key::HISTORY_COUNT).and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    /// The tools that didn't answer the collector in time, each once. Capped like app
    /// records, for a hand-made file.
    pub fn probes_hung(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for name in self.get(key::PROBES_HUNG).unwrap_or_default().split_whitespace() {
            let name: String = name.chars().take(MAX_RECORD_CHARS).collect();
            if out.len() < MAX_HUNG && !out.contains(&name) {
                out.push(name);
            }
        }
        out
    }

    /// The readings that got no answer in sample `n`, when the collector tells. Capped, for a hand-made file.
    pub fn no_answers(&self, n: u32) -> impl Iterator<Item = NoAnswer<'_>> {
        let list = self.sample(n, key::PROBES_FAILED).filter(|l| *l != value::NONE).unwrap_or_default();
        list.split_whitespace().take(MAX_NO_ANSWERS).map(|entry| {
            let mut parts = entry.split(':');
            let reading = parts.next().unwrap_or_default();
            NoAnswer { reading, tool: parts.next().unwrap_or(reading), stopped: parts.next() == Some(value::STOPPED) }
        })
    }

    /// Every registered app in the file, by name.
    ///
    /// The collector's limits apply here too (docs/app-health.md): at most [`MAX_APPS`]
    /// apps and [`MAX_RECORDS`] records each, records cut to [`MAX_RECORD_CHARS`], so a
    /// hand-made file can't flood every client.
    pub fn apps(&self) -> Vec<AppHealth> {
        self.values
            .iter()
            .filter_map(|(k, v)| {
                let short = k.strip_prefix(key::APP_PREFIX)?;
                if short.ends_with(key::PROBLEMS_SUFFIX) {
                    return None;
                }
                let state = match v.as_str() {
                    value::APP_OK => AppState::Ok,
                    value::APP_PROBLEM => AppState::Problem,
                    _ => AppState::Unknown,
                };
                let records = match self.get(&format!("{k}{}", key::PROBLEMS_SUFFIX)) {
                    None | Some(value::NONE) => Vec::new(),
                    Some(r) => r
                        .split('|')
                        .filter(|s| !s.is_empty())
                        .take(MAX_RECORDS)
                        .map(|s| s.chars().take(MAX_RECORD_CHARS).collect())
                        .collect(),
                };
                Some(AppHealth { name: app_name(short), state, records })
            })
            .take(MAX_APPS)
            .collect()
    }
}

/// An app's name from its key without `app_`; no name has a `_`.
fn app_name(short: &str) -> String {
    short.replace('_', "-")
}

/// A reading that a tool was asked for and gave no answer about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoAnswer<'a> {
    /// The key of the reading; for an app, its key.
    pub reading: &'a str,
    /// For an app, its key too.
    pub tool: &'a str,
    /// The service that the tool asks isn't running.
    pub stopped: bool,
}

impl NoAnswer<'_> {
    /// The name of the app that this is about.
    pub fn app(&self) -> Option<String> {
        self.reading.strip_prefix(key::APP_PREFIX).map(app_name)
    }
}

/// `key=value` with a `[a-z0-9_]` key, within [`MAX_LINE`]; `None` otherwise.
fn split_line(line: &str) -> Option<(&str, &str)> {
    if line.len() > MAX_LINE {
        return None;
    }
    let (k, v) = line.split_once('=')?;
    let key_ok = !k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    key_ok.then_some((k, v))
}

/// Whether `key` holds a percentage that can't be over 100, now or in a history sample.
fn is_percentage(key: &str) -> bool {
    let sample = key.strip_prefix("history_").and_then(|k| k.split_once('_'));
    let key = sample.filter(|(n, _)| n.bytes().all(|b| b.is_ascii_digit())).map_or(key, |(_, k)| k);
    [key::ROOT_PCT, key::HOME_PCT, key::MEM_USED_PCT, key::GPU_UTIL].contains(&key)
}

/// A whole number from 0 to 100, or `not_present`; anything else is `unknown`, so it is never
/// shown as a percentage or judged as one.
fn percentage(v: &str) -> String {
    let number = !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) && v.parse::<u8>().is_ok_and(|n| n <= 100);
    if number || v == value::NOT_PRESENT { v } else { value::UNKNOWN }.to_string()
}

/// Values lose control characters and hidden format characters (rulebook §16, [`hidden`]).
pub fn clean_value(v: &str) -> String {
    v.chars().filter(|c| !hidden(*c)).collect()
}

/// Characters that would hide or rearrange text on screen: control characters, and
/// the invisible and direction-changing format characters (zero-width spaces and joiners,
/// bidi marks, embeddings, overrides and isolates, the byte-order mark). Untrusted text
/// from a server never carries them to the screen or the log.
pub fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_that_is_gone() {
        let with = |smart: &str, day: &str| {
            let text =
                healthy().replacen("\nsmart=not_present\n", &format!("\nsmart={smart}\nsmart_last_seen={day}\n"), 1);
            Vitals::parse(&text).unwrap().drive_gone(0)
        };
        assert_eq!(with("warning", "2026-12-28"), Some(crate::clock::parse_utc_iso("2026-12-28T12:00:00Z")));
        for odd in ["", "yesterday", "2026-13-28", "2026-02-30", "2026-12-28T10:00:00Z", "2026-12-2é"] {
            assert_eq!(with("warning", odd), Some(None), "{odd}");
        }
        assert_eq!(with("healthy", "2026-12-28"), None);
        assert_eq!(Vitals::parse(&healthy()).unwrap().drive_gone(0), None);
    }

    #[test]
    fn a_drive_that_may_be_failing() {
        let with = |smart: &str, word: &str| {
            let text =
                healthy().replacen("\nsmart=not_present\n", &format!("\nsmart={smart}\nsmart_unsure={word}\n"), 1);
            Vitals::parse(&text).unwrap().drive_unsure(0)
        };
        assert_eq!((with("warning", "failing"), with("warning", "maybe")), (Some(true), Some(false)));
        assert_eq!(with("warning", "what"), Some(true), "a word that isn't known plays nothing down");
        assert_eq!(with("healthy", "maybe"), None);
        assert_eq!(Vitals::parse(&healthy()).unwrap().drive_unsure(0), None);
    }

    /// Only plain words of at most 40 characters, and only beside `smart=warning`.
    #[test]
    fn the_words_of_a_drive_that_warns() {
        let with = |smart: &str, words: &str| {
            let text =
                healthy().replacen("\nsmart=not_present\n", &format!("\nsmart={smart}\nsmart_warning={words}\n"), 1);
            Vitals::parse(&text).unwrap().drive_warning(0).map(str::to_string)
        };
        let long = "x".repeat(40);
        for words in ["power loss expected", "a, b. (c) 1:2/3 +4-5 %", "", &long] {
            assert_eq!(with("warning", words).as_deref(), Some(words));
        }
        for odd in ["a|b", "a;b", "é", "<a>", "\"a\"", "a=b", "a\u{202E}b;", &format!("{long}x"), " "] {
            assert_eq!(with("warning", odd).as_deref(), Some(""), "{odd}");
        }
        for other in ["healthy", "unknown", "not_present"] {
            assert_eq!(with(other, "power loss expected"), None, "{other}");
        }
        assert_eq!(Vitals::parse(&healthy()).unwrap().drive_warning(0), None);
    }
    use std::fs;
    use std::path::PathBuf;

    fn fixtures() -> Vec<(String, String)> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let mut out: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".vitals"))
            .map(|e| (e.file_name().to_string_lossy().into_owned(), fs::read_to_string(e.path()).unwrap()))
            .collect();
        out.sort();
        out
    }

    fn healthy() -> String {
        fixtures().into_iter().find(|(n, _)| n == "healthy-resolute.vitals").unwrap().1
    }

    #[test]
    fn every_real_fixture_parses_except_truncated() {
        let all = fixtures();
        assert!(all.len() >= 5, "fixtures missing");
        for (name, text) in all {
            let r = Vitals::parse(&text);
            if name == "truncated.vitals" {
                assert_eq!(r.unwrap_err(), ParseError::Truncated);
            } else {
                assert!(r.is_ok(), "{name}: {:?}", r.err());
            }
        }
    }

    #[test]
    fn reads_values_and_history() {
        let v = Vitals::parse(&healthy()).unwrap();
        assert_eq!(v.get(key::SCHEMA), Some("1"));
        assert_eq!(v.get(key::HOSTNAME), Some("test-a"));
        assert_eq!(v.history_count(), 12);
        assert!(v.history(1, key::TIMESTAMP).is_some());
        assert!(v.history(12, key::LOAD).is_some());
        assert_eq!(v.history(13, key::LOAD), None);
    }

    #[test]
    fn refuses_broken_files() {
        let good = healthy();
        let swap = |from: &str, to: &str| good.replacen(from, to, 1);
        assert_eq!(
            Vitals::parse(&swap("schema=1", "schema=2")).unwrap_err(),
            ParseError::UnsupportedSchema("2".into())
        );
        assert_eq!(Vitals::parse(&swap("schema=1\n", "")).unwrap_err(), ParseError::NoSchema);
        assert_eq!(Vitals::parse(&good.replace("end=1\n", "")).unwrap_err(), ParseError::Truncated);
        assert_eq!(Vitals::parse(&swap("zfs=", "\nzfs=")).unwrap_err(), ParseError::BadLine(9));
        assert_eq!(Vitals::parse(&swap("zfs=", "Zfs=")).unwrap_err(), ParseError::BadLine(9));
        assert_eq!(Vitals::parse(&swap("smart=", "zfs=")).unwrap_err(), ParseError::Duplicate("zfs".into()));
        let no_ips: String = good.lines().filter(|l| !l.starts_with("ips=")).map(|l| format!("{l}\n")).collect();
        assert_eq!(Vitals::parse(&no_ips).unwrap_err(), ParseError::Missing(key::IPS));
        let huge = format!("schema=1\nx={}\nend=1\n", "a".repeat(MAX_FILE));
        assert_eq!(Vitals::parse(&huge).unwrap_err(), ParseError::TooLarge);
    }

    #[test]
    fn unknown_keys_are_ignored_and_values_cleaned() {
        let good = healthy();
        let more = good.replacen("history_count=", "future_key=whatever\nhistory_count=", 1);
        let v = Vitals::parse(&more).unwrap();
        assert_eq!(v.get("future_key"), Some("whatever"));
        let dirty = good.replacen("uptime=", "uptime=\u{1b}[31m", 1);
        assert!(!Vitals::parse(&dirty).unwrap().get(key::UPTIME).unwrap().contains('\u{1b}'));
    }

    #[test]
    fn reads_app_health() {
        let text = healthy().replacen(
            "history_count=",
            "app_resolve_sync=ok\napp_resolve_sync_problems=none\napp_magvault=problem\napp_magvault_problems=serve down|drive x failing\napp_demo=unknown\napp_demo_problems=unknown format\nhistory_count=",
            1,
        );
        let apps = Vitals::parse(&text).unwrap().apps();
        assert_eq!(apps.len(), 3);
        assert_eq!(
            apps[0],
            AppHealth { name: "demo".into(), state: AppState::Unknown, records: vec!["unknown format".into()] }
        );
        assert_eq!(apps[1].name, "magvault");
        assert_eq!(apps[1].records, vec!["serve down".to_string(), "drive x failing".to_string()]);
        assert_eq!(apps[2], AppHealth { name: "resolve-sync".into(), state: AppState::Ok, records: vec![] });
    }

    /// A hand-made file can hold anything where a percentage belongs (`inf` is a number too).
    #[test]
    fn a_percentage_is_a_whole_number_to_100_or_unknown() {
        let file = std::fs::read_to_string("tests/fixtures/healthy-resolute.vitals").unwrap();
        let with = |key: &str, v: &str| {
            let old = file.lines().find(|l| l.starts_with(&format!("{key}="))).unwrap_or("end=1");
            let new = if old == "end=1" { format!("{key}={v}\nend=1") } else { format!("{key}={v}") };
            let text = file.replace(&format!("\n{old}\n"), &format!("\n{new}\n"));
            Vitals::parse(&text).unwrap().get(key).unwrap().to_string()
        };
        for key in ["root_pct", "home_pct", "mem_used_pct", "gpu_util", "history_1_root_pct", "history_1_home_pct"] {
            for good in ["0", "9", "93", "100", value::UNKNOWN, value::NOT_PRESENT] {
                assert_eq!(with(key, good), good, "{key}");
            }
            for bad in ["inf", "NaN", "1e2", "101", "99999999999999999999", "-1", "+5", "93.5", "93%", " 93", "", "９"]
            {
                assert_eq!(with(key, bad), value::UNKNOWN, "{key}={bad}");
            }
        }
        assert_eq!(with("load_pct", "250"), "250", "a load can be over 100");
        assert_eq!(with("home_pct_x", "inf"), "inf", "not a percentage we know");
    }

    #[test]
    fn hidden_characters_are_dropped() {
        for c in ['\u{202E}', '\u{200B}', '\u{2066}', '\u{FEFF}', '\u{1B}', '\u{9B}'] {
            assert!(hidden(c), "{:04X}", c as u32);
        }
        for c in ['a', 'é', '…', '·', '▶', ' '] {
            assert!(!hidden(c), "{c}");
        }
    }
}
