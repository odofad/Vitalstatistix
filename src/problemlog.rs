//! The problem log: when each problem appeared and resolved (docs/PLAN.md,
//! "How problems combine").
//!
//! Format (rulebook §17): a first line `# stix-problems/1`, then one line per
//! event, tab-separated: UTC time, `appeared` or `resolved`, kind, server,
//! subject (or `-`), detail. The open problems are found by replaying the log,
//! so no second state file can drift out of step with it.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::SystemTime;

use crate::clock::utc_iso;

use crate::error::{Ctx, Result};
use crate::status::{Problem, ProblemKind};

/// First line of every problem log.
pub const HEADER: &str = "# stix-problems/1";
const NO_SUBJECT: &str = "-";

/// What happened to a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Appeared,
    Resolved,
}

impl Event {
    fn as_str(self) -> &'static str {
        match self {
            Event::Appeared => "appeared",
            Event::Resolved => "resolved",
        }
    }
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub at: String,
    pub event: Event,
    pub kind: ProblemKind,
    pub server: String,
    pub subject: String,
    pub detail: String,
}

/// A problem's identity: kind, server, subject.
pub type Key = (ProblemKind, String, String);

impl Entry {
    fn key(&self) -> Key {
        (self.kind, self.server.clone(), self.subject.clone())
    }

    /// The entry as one log line (no newline). Tabs and control characters in
    /// fields become spaces, so a line always splits back into six fields.
    pub fn to_line(&self) -> String {
        let subject = if self.subject.is_empty() { NO_SUBJECT } else { &self.subject };
        [self.at.as_str(), self.event.as_str(), self.kind.as_str(), &self.server, subject, &self.detail]
            .iter()
            .map(|f| field(f))
            .collect::<Vec<_>>()
            .join("\t")
    }

    /// Reads one log line; `None` for the header, blank or foreign lines.
    pub fn from_line(line: &str) -> Option<Self> {
        let f: Vec<&str> = line.split('\t').collect();
        let [at, event, kind, server, subject, detail] = f.as_slice() else {
            return None;
        };
        let event = match *event {
            "appeared" => Event::Appeared,
            "resolved" => Event::Resolved,
            _ => return None,
        };
        Some(Self {
            at: (*at).to_string(),
            event,
            kind: ProblemKind::from_name(kind)?,
            server: (*server).to_string(),
            subject: if *subject == NO_SUBJECT { String::new() } else { (*subject).to_string() },
            detail: (*detail).to_string(),
        })
    }
}

fn field(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// The problems a log says are open, by identity.
pub fn open_problems(log: &str) -> BTreeMap<Key, Entry> {
    let mut open = BTreeMap::new();
    for e in log.lines().filter_map(Entry::from_line) {
        match e.event {
            Event::Appeared => {
                open.insert(e.key(), e);
            }
            Event::Resolved => {
                open.remove(&e.key());
            }
        }
    }
    open
}

/// The problems the log says are open, in the order they appeared: the list
/// shown last time, used while the hub cannot be reached.
pub fn last_shown(path: &Path) -> Vec<Problem> {
    let log = fs::read_to_string(path).unwrap_or_default();
    let open = open_problems(&log);
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for e in log.lines().filter_map(Entry::from_line) {
        if let Some(o) = open.get(&e.key()).filter(|o| **o == e) {
            if seen.insert(e.key()) {
                out.push(Problem::new(o.kind, &o.server, o.subject.clone(), o.detail.clone()));
            }
        }
    }
    out
}

/// Every entry in the log at `path`, oldest first (none if it can't be read).
pub fn entries(path: &Path) -> Vec<Entry> {
    fs::read_to_string(path).unwrap_or_default().lines().filter_map(Entry::from_line).collect()
}

/// Clears the log but keeps the `appeared` line of every problem still open, so the
/// next check does not log them again as new. Written through a temp file and a rename.
///
/// # Errors
/// File-system failures.
pub fn clear_keep_open(path: &Path) -> Result<usize> {
    let log = fs::read_to_string(path).ctx(|| format!("reading {}", path.display()))?;
    let open = open_problems(&log);
    let mut keep: Vec<&Entry> = open.values().collect();
    keep.sort_by(|a, b| a.at.cmp(&b.at));
    let mut text = format!("{HEADER}\n");
    for e in &keep {
        text.push_str(&e.to_line());
        text.push('\n');
    }
    let tmp = path.with_extension("log.stix-tmp");
    let _ = fs::remove_file(&tmp);
    fs::write(&tmp, text).ctx(|| format!("writing {}", tmp.display()))?;
    fs::rename(&tmp, path).ctx(|| format!("replacing {}", path.display()))?;
    Ok(keep.len())
}

/// When each open problem appeared (UTC ISO), by identity; for the dashboard's "since".
pub fn open_since(path: &Path) -> BTreeMap<Key, String> {
    let log = fs::read_to_string(path).unwrap_or_default();
    open_problems(&log).into_iter().map(|(k, e)| (k, e.at)).collect()
}

/// The entries that bring a log with `open` problems up to `current`.
pub fn changes(open: &BTreeMap<Key, Entry>, current: &[Problem], at: &str) -> Vec<Entry> {
    let now: BTreeMap<Key, &Problem> = current
        .iter()
        .map(|p| {
            let (kind, server, subject) = p.identity();
            ((kind, server.to_string(), subject.to_string()), p)
        })
        .collect();
    let mut out = Vec::new();
    // New problems in the order shown, so an app's records keep its order.
    let mut written = std::collections::BTreeSet::new();
    for p in current {
        let (kind, server, subject) = p.identity();
        let k = (kind, server.to_string(), subject.to_string());
        if !open.contains_key(&k) && written.insert(k) {
            out.push(entry(at, Event::Appeared, p.kind, &p.server, &p.subject, &p.detail));
        }
    }
    for (k, e) in open {
        if !now.contains_key(k) {
            out.push(entry(at, Event::Resolved, e.kind, &e.server, &e.subject, &e.detail));
        }
    }
    out
}

fn entry(at: &str, event: Event, kind: ProblemKind, server: &str, subject: &str, detail: &str) -> Entry {
    Entry {
        at: at.to_string(),
        event,
        kind,
        server: server.to_string(),
        subject: subject.to_string(),
        detail: detail.to_string(),
    }
}

/// Appends the changes from the log at `path` to `current`, creating the log
/// with its header if needed. Returns what was appended.
///
/// # Errors
/// File-system failures.
pub fn record(path: &Path, current: &[Problem], now: SystemTime) -> Result<Vec<Entry>> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let new = changes(&open_problems(&existing), current, &utc_iso(now));
    if new.is_empty() && !existing.is_empty() {
        return Ok(new);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).ctx(|| format!("creating {}", dir.display()))?;
    }
    let mut f =
        OpenOptions::new().create(true).append(true).open(path).ctx(|| format!("opening {}", path.display()))?;
    let mut text = String::new();
    if existing.is_empty() {
        text.push_str(HEADER);
        text.push('\n');
    }
    for e in &new {
        text.push_str(&e.to_line());
        text.push('\n');
    }
    f.write_all(text.as_bytes()).ctx(|| format!("writing {}", path.display()))?;
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn p(kind: ProblemKind, server: &str, subject: &str, detail: &str) -> Problem {
        Problem { kind, server: server.into(), subject: subject.into(), detail: detail.into() }
    }

    #[test]
    fn utc_iso_known_dates() {
        assert_eq!(utc_iso(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(utc_iso(UNIX_EPOCH + Duration::from_secs(951_782_400)), "2000-02-29T00:00:00Z");
        assert_eq!(utc_iso(UNIX_EPOCH + Duration::from_secs(1_797_594_000)), "2026-12-18T11:40:00Z");
    }

    #[test]
    fn line_round_trip() {
        let e = entry(
            "2026-12-18T11:40:00Z",
            Event::Appeared,
            ProblemKind::App,
            "serval",
            "magvault|drive x\tfailing",
            "drive x\tfailing",
        );
        let back = Entry::from_line(&e.to_line()).unwrap();
        assert_eq!(back.subject, "magvault|drive x failing");
        assert_eq!(Entry::from_line(&back.to_line()).unwrap(), back);
        let empty = entry("t", Event::Resolved, ProblemKind::Hub, "10.77.0.1", "", "unreachable");
        assert_eq!(empty.to_line(), "t\tresolved\tHUB\t10.77.0.1\t-\tunreachable");
        assert_eq!(Entry::from_line(&empty.to_line()).unwrap(), empty);
        assert_eq!(Entry::from_line(HEADER), None);
        assert_eq!(Entry::from_line("t\tappeared\tNOPE\ts\t-\td"), None);
    }

    #[test]
    fn appear_then_resolve_once() {
        let dir = std::env::temp_dir().join(format!("stix-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("problems.log");
        let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
        let cpu1 = p(ProblemKind::Cpu, "a", "", "load 2.5 on 1 cores for 30 min");
        let cpu2 = p(ProblemKind::Cpu, "a", "", "load 3.1 on 1 cores for 30 min");
        let unit = p(ProblemKind::Unit, "a", "x.service", "x.service failed");

        assert_eq!(record(&path, &[cpu1.clone(), unit.clone()], t).unwrap().len(), 2);
        assert!(record(&path, &[cpu2, unit.clone()], t).unwrap().is_empty(), "same identity, new numbers: no event");
        let resolved = record(&path, &[unit], t).unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].event, Event::Resolved);
        assert_eq!(resolved[0].kind, ProblemKind::Cpu);

        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().next(), Some(HEADER));
        assert_eq!(text.lines().count(), 4);
        assert_eq!(open_problems(&text).len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Regression for test report phase4-c77c696, P4-06: an unreachable hub
    /// logged OFFLINE as resolved and an old UNIT as appeared again.
    #[test]
    fn unreachable_hub_logs_only_hub() {
        let dir = std::env::temp_dir().join(format!("stix-log-hub-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("problems.log");
        let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
        let app1 = p(ProblemKind::App, "a", "demo|serve down", "serve down");
        let app2 = p(ProblemKind::App, "a", "demo|drive failing", "drive failing");
        let offline = p(ProblemKind::Offline, "b", "", "no vitals for 40 min");
        record(&path, &[app1.clone(), app2.clone(), offline.clone()], t).unwrap();

        let hub = p(
            ProblemKind::Hub,
            "10.77.0.250",
            "",
            "unreachable: ssh: connect to host 10.77.0.250 port 22: No route to host",
        );
        let shown = crate::status::with_last_shown(vec![hub.clone()], last_shown(&path));
        assert_eq!(shown, vec![hub.clone(), offline, app1, app2], "HUB first, then last shown, app order kept");
        let logged = record(&path, &shown, t).unwrap();
        assert_eq!(logged.len(), 1);
        assert_eq!((logged[0].event, logged[0].kind), (Event::Appeared, ProblemKind::Hub));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clear_keeps_only_open_problems() {
        let dir = std::env::temp_dir().join(format!("stix-log-clear-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("problems.log");
        let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
        let unit = p(ProblemKind::Unit, "a", "x.service", "x.service failed");
        let cpu = p(ProblemKind::Cpu, "a", "", "load 3 on 1 cores for 30 min");
        record(&path, &[unit.clone(), cpu], t).unwrap();
        record(&path, std::slice::from_ref(&unit), t).unwrap();
        assert_eq!(entries(&path).len(), 3);
        assert_eq!(clear_keep_open(&path).unwrap(), 1);
        let left = entries(&path);
        assert_eq!(left.len(), 1);
        assert_eq!((left[0].event, left[0].kind), (Event::Appeared, ProblemKind::Unit));
        assert!(record(&path, &[unit], t).unwrap().is_empty(), "the open problem is not logged again");
        assert_eq!(fs::read_to_string(&path).unwrap().lines().next(), Some(HEADER));
        fs::remove_dir_all(&dir).unwrap();
    }
}
