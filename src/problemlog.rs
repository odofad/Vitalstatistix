//! The problem log: when each problem appeared and resolved (docs/PLAN.md,
//! "How problems combine").
//!
//! Format (rulebook §17): a first line `# stix-problems/1`, then one line per
//! event, tab-separated: UTC time (`<=` before it: then or earlier), `appeared` or `resolved`,
//! kind, server, subject (or `-`), detail, and `desktop` on a line about a desktop. A stix from before
//! there were desktops passes over a line with that seventh field. The lines are in the order things were noticed; an
//! `appeared` time can be earlier than the line before it. A problem that is open and gets another level (SMART) has
//! one more `appeared` line, with the new text and its first start. The `appeared` line of a PAUSED server also closes
//! its STALE, OFFLINE or MISSING: they get no `resolved` line of their own. The open problems are found by replaying the log,
//! so no second state file can drift out of step with it.

use std::collections::{btree_map, BTreeMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::clock;
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::fetch;
use crate::private;
use crate::side::Side;
use crate::since::{Since, Starts};
use crate::status::{self, Problem, ProblemKind};

/// First line of every problem log.
pub const HEADER: &str = "# stix-problems/1";
/// The log is shortened when it grows past this, keeping every open problem.
pub const MAX_LOG: usize = 1024 * 1024;
/// How long another stix may be busy with the log before this one says that it hangs. It takes a few
/// milliseconds.
const BUSY: Duration = Duration::from_secs(10);
const NO_SUBJECT: &str = "-";
/// The last field of a line about a desktop.
const DESKTOP: &str = "desktop";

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
    pub at: Since,
    pub event: Event,
    /// Whether `server` is a server or a desktop.
    pub side: Side,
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

    pub fn is_serious(&self) -> bool {
        status::is_serious(self.kind, &self.detail)
    }

    /// The machine for a list. The hub is neither, whichever side its line is about.
    pub fn machine(&self) -> String {
        if self.kind == ProblemKind::Hub {
            self.server.clone()
        } else {
            self.side.named(&self.server)
        }
    }

    /// The entry as one log line (no newline). Tabs and control characters in
    /// fields become spaces, so a line always splits back into its fields.
    pub fn to_line(&self) -> String {
        let subject = if self.subject.is_empty() { NO_SUBJECT } else { &self.subject };
        let at = self.at.to_string();
        let fields = [at.as_str(), self.event.as_str(), self.kind.as_str(), &self.server, subject, &self.detail];
        fields
            .iter()
            .chain((self.side == Side::Desktops).then_some(&DESKTOP))
            .map(|f| field(f))
            .collect::<Vec<_>>()
            .join("\t")
    }

    /// Reads one log line; `None` for the header, blank or foreign lines, and one whose time
    /// can't be read: the next check then writes it again.
    pub fn from_line(line: &str) -> Option<Self> {
        let f: Vec<&str> = line.split('\t').collect();
        let (f, side) = match f.as_slice() {
            [f @ .., DESKTOP] if f.len() == 6 => (f, Side::Desktops),
            f => (f, Side::Servers),
        };
        let [at, event, kind, server, subject, detail] = f else {
            return None;
        };
        let event = match *event {
            "appeared" => Event::Appeared,
            "resolved" => Event::Resolved,
            _ => return None,
        };
        let kind = ProblemKind::from_name(kind)?;
        let none = *subject == NO_SUBJECT && !kind.always_has_subject();
        Some(Self {
            at: Since::parse(at)?,
            event,
            side,
            kind,
            server: (*server).to_string(),
            subject: if none { String::new() } else { (*subject).to_string() },
            detail: (*detail).to_string(),
        })
    }
}

fn field(s: &str) -> String {
    s.chars().map(|c| if crate::vitals::hidden(c) { ' ' } else { c }).collect()
}

/// The problems a log says are open on one side, by identity.
pub fn open_problems(log: &str, side: Side) -> BTreeMap<Key, Entry> {
    replay(log).0.into_iter().filter(|((of, _), _)| *of == side).map(|((_, k), (_, e))| (k, e)).collect()
}

/// The open problems in the order of their lines, which is not always that of their times.
fn open_in_order(log: &str) -> Vec<Entry> {
    let mut open: Vec<(usize, Entry)> = replay(log).0.into_values().collect();
    open.sort_by_key(|(line, _)| *line);
    open.into_iter().map(|(_, e)| e).collect()
}

/// What a pause takes the place of.
const ENDED_BY_PAUSE: [ProblemKind; 3] = [ProblemKind::Stale, ProblemKind::Offline, ProblemKind::Missing];

/// By whose problem it is, and which.
type Of<T> = BTreeMap<(Side, Key), T>;

/// What a log says: the open problems, each with its line's place, and when each problem that
/// was ever resolved was last resolved.
fn replay(log: &str) -> (Of<(usize, Entry)>, Of<i64>) {
    let (mut open, mut resolved): (Of<(usize, Entry)>, Of<i64>) = (BTreeMap::new(), BTreeMap::new());
    for (n, e) in log.lines().filter_map(Entry::from_line).enumerate() {
        if e.event == Event::Appeared && e.kind == ProblemKind::Paused {
            for kind in ENDED_BY_PAUSE {
                let of = (e.side, (kind, e.server.clone(), String::new()));
                if let Some((_, ended)) = open.remove(&of) {
                    // The pause can be older than what it ends: it is noticed later.
                    resolved.insert(of, ended.at.at.max(e.at.at));
                }
            }
        }
        match e.event {
            Event::Appeared => match open.entry((e.side, e.key())) {
                btree_map::Entry::Vacant(new) => {
                    new.insert((n, e));
                }
                // The same problem with another level. It keeps its place and its start.
                btree_map::Entry::Occupied(mut same) => same.get_mut().1.detail = e.detail,
            },
            Event::Resolved => {
                open.remove(&(e.side, e.key()));
                resolved.insert((e.side, e.key()), e.at.at);
            }
        }
    }
    (open, resolved)
}

/// The problems the log says are open on one side, in the order they appeared: the list shown last time,
/// used while the hub cannot be reached, and those of silent machines, which weren't in it.
///
/// # Errors
/// The log can't be read, or isn't a stix log.
pub fn last_open(path: &Path, side: Side) -> Result<Vec<Problem>> {
    let open = open_in_order(whole_lines(&read_log(path)?)).into_iter().filter(|e| e.side == side);
    Ok(open.map(|e| Problem::new(e.kind, &e.server, e.subject, e.detail)).collect())
}

/// Every entry in the log at `path`, oldest first (none if it can't be read).
///
/// # Errors
/// The log can't be read, or isn't a stix log.
pub fn entries(path: &Path) -> Result<Vec<Entry>> {
    Ok(whole_lines(&read_log(path)?).lines().filter_map(Entry::from_line).collect())
}

/// Whoever changes the log holds this from before reading it until it is written. The servers' part of
/// one check and the desktops' part of another can end at the same moment, and share the log. Who only
/// reads needs no lock: the log is replaced in one step, and [`whole_lines`] leaves out a line that is
/// being written. What it says about one side changes only under that side's check lock.
///
/// Its name is not that of a check lock: the log and the cache can be in one folder.
fn lock(log: &Path) -> Result<fetch::Lock> {
    fetch::lock_file(&log.with_extension("log.lock"), BUSY, &|_| ())
}

/// The log without a last line that isn't whole: another stix is writing it, or it was cut off.
fn whole_lines(log: &str) -> &str {
    log.rfind('\n').map_or("", |end| &log[..=end])
}

/// Clears the log but keeps the `appeared` line of every problem still open, so the
/// next check does not log them again as new. Written through a temp file and a rename.
///
/// # Errors
/// File-system failures, or another stix that hangs.
pub fn clear_keep_open(path: &Path) -> Result<usize> {
    let _lock = lock(path)?;
    let keep = open_in_order(whole_lines(&read_log(path)?));
    let mut text = format!("{HEADER}\n");
    for e in &keep {
        text.push_str(&e.to_line());
        text.push('\n');
    }
    replace(path, &text)?;
    Ok(keep.len())
}

/// Replaces the log through a temp file and a rename.
fn replace(path: &Path, text: &str) -> Result<()> {
    let tmp = path.with_extension("log.stix-tmp");
    // A leftover, or a link: what that leads to is someone's file, and must not be emptied.
    fetch::remove_if_there(&tmp)?;
    let mut f = private::open(&tmp, OpenOptions::new().write(true).create_new(true))?;
    f.write_all(text.as_bytes()).ctx(|| format!("writing {}", tmp.display()))?;
    drop(f);
    fs::rename(&tmp, path).ctx(|| format!("replacing {}", path.display()))
}

/// When each open problem of one side appeared, by identity; for the dashboard's "since".
///
/// # Errors
/// The log can't be read, or isn't a stix log.
pub fn open_since(path: &Path, side: Side) -> Result<Starts> {
    Ok(open_problems(whole_lines(&read_log(path)?), side).into_iter().map(|(k, e)| (k, e.at)).collect())
}

/// The log's text. A missing log is empty; any other failure is an error, and so is a
/// file that is not a `stix-problems/1` log, so a damaged log is never mistaken for an
/// empty one and everything logged again on every check.
fn read_log(path: &Path) -> Result<String> {
    if private::not_a_file(path) {
        return Err(not_a_log(path));
    }
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(Error::from(e)).ctx(|| format!("reading {}", path.display())),
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    match text.lines().next() {
        None => Ok(text),
        Some(HEADER) => Ok(text),
        Some(other) if other.starts_with("# stix-problems/") => Err(Error::new(
            ErrorKind::BadInput,
            format!("{} was written by a newer stix ({other}); upgrade stix", path.display()),
        )),
        Some(_) => Err(not_a_log(path)),
    }
}

fn not_a_log(path: &Path) -> Error {
    let what = "is not a stix problem log; move it away and stix starts a new one";
    Error::new(ErrorKind::BadInput, format!("{} {what}", path.display()))
}

/// The log, shortened when it has grown past [`MAX_LOG`]: the header, the `appeared`
/// line of every problem still open, then the newest lines (about half of the limit). The desktops get
/// at most half of those, so that they never push out what the log says about the servers.
fn compact(log: &str) -> String {
    let mut tail: Vec<&str> = Vec::new();
    let (mut size, mut desktops) = (0, 0);
    let mark = format!("\t{DESKTOP}");
    for line in log.lines().rev() {
        if line.starts_with('#') {
            continue;
        }
        let length = line.len() + 1;
        if line.ends_with(&mark) {
            desktops += length;
            // Nor any older one: one that says "appeared" would be left without its "resolved".
            if desktops > MAX_LOG / 4 {
                continue;
            }
        }
        size += length;
        if size > MAX_LOG / 2 {
            break;
        }
        tail.push(line);
    }
    tail.reverse();
    let kept: std::collections::BTreeSet<&str> = tail.iter().copied().collect();
    let mut out = format!("{HEADER}\n");
    for e in open_in_order(log) {
        let line = e.to_line();
        if !kept.contains(line.as_str()) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    for line in tail {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The entries that bring `log` up to the problems a check found on one side at `at`. One that is new
/// began when `starts` says; without a start, at the check. The other side's stay as they are.
fn changes(log: &str, side: Side, current: &[Problem], starts: &Starts, at: i64) -> Vec<Entry> {
    let (open, resolved) = replay(log);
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
        let known = open.get(&(side, k.clone())).map(|(_, e)| e);
        if known.is_some_and(|e| e.is_serious() == p.is_serious()) || !written.insert(k.clone()) {
            continue;
        }
        let from = known.map(|e| e.at).unwrap_or_else(|| {
            let from = starts.get(&k).copied().unwrap_or(Since::exactly(at));
            from.between(resolved.get(&(side, k)).copied(), at)
        });
        out.push(entry(from, Event::Appeared, side, p));
    }
    let paused = out.iter().filter(|e| e.kind == ProblemKind::Paused).map(|e| e.server.clone());
    let paused: std::collections::BTreeSet<String> = paused.collect();
    for ((of, k), (_, e)) in open {
        let ended = ENDED_BY_PAUSE.contains(&k.0) && paused.contains(&k.1);
        if of == side && !now.contains_key(&k) && !ended {
            out.push(Entry { at: Since::exactly(at), event: Event::Resolved, ..e });
        }
    }
    out
}

fn entry(at: Since, event: Event, side: Side, p: &Problem) -> Entry {
    let (server, subject, detail) = (p.server.clone(), p.subject.clone(), p.detail.clone());
    Entry { at, event, side, kind: p.kind, server, subject, detail }
}

/// Appends the changes from the log at `path` to `current`, the problems of one side, which began at
/// `starts`, creating the log with its header if needed. Returns what was appended.
///
/// # Errors
/// File-system failures, or another stix that hangs.
pub fn record(path: &Path, side: Side, current: &[Problem], starts: &Starts, now: SystemTime) -> Result<Vec<Entry>> {
    if let Some(dir) = path.parent() {
        private::dir(dir)?;
    }
    private::tighten(path);
    let changes = |log: &str| changes(whole_lines(log), side, current, starts, clock::epoch(now));
    // Mostly there is nothing to write, and that needs no lock: nobody else writes about this side now.
    let nothing_new = |log: &str| !log.is_empty() && changes(log).is_empty();
    if nothing_new(&read_log(path)?) {
        return Ok(Vec::new());
    }
    let _lock = lock(path)?;
    let mut existing = read_log(path)?;
    if nothing_new(&existing) {
        return Ok(Vec::new());
    }
    let new = changes(&existing);
    if existing.len() > MAX_LOG {
        existing = compact(whole_lines(&existing));
        replace(path, &existing)?;
    }
    let mut f = private::open(path, OpenOptions::new().append(true))?;
    let mut text = String::new();
    if existing.is_empty() {
        text.push_str(HEADER);
        text.push('\n');
    } else if !existing.ends_with('\n') {
        // A cut-off last line (a crash, a full disk): start on a new line, so only that
        // line is lost and this entry is not joined onto it.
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
        Problem { kind, server: server.into(), subject: subject.into(), detail: detail.into(), unknown: None }
    }

    /// An OFFLINE that goes on is one problem, whatever its words say now.
    #[test]
    fn other_words_are_no_new_problem() {
        let path = temp_log("words");
        let offline = |detail: &str| [p(ProblemKind::Offline, "a", "", detail)];
        let reason = "no vitals for 36 min; on the hub its name is a folder, move it away there";
        assert_eq!(record(&path, Side::Servers, &offline(reason), UNIX_EPOCH).unwrap().len(), 1);
        let later = UNIX_EPOCH + Duration::from_secs(600);
        for other in
            ["no vitals for 46 min; on the hub its name is a folder, move it away there", "no vitals for 46 min"]
        {
            assert!(record(&path, Side::Servers, &offline(other), later).unwrap().is_empty());
        }
        assert_eq!(last_open(&path, Side::Servers).unwrap()[0].detail, reason);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// A link in the place of the temp file: what it leads to is someone's, and stays.
    #[test]
    fn a_link_in_the_temp_files_place_costs_no_file() {
        let path = temp_log("link");
        let mine = path.with_file_name("mine");
        fs::write(&mine, "precious").unwrap();
        std::os::unix::fs::symlink(&mine, path.with_extension("log.stix-tmp")).unwrap();
        record(&path, Side::Servers, &[p(ProblemKind::Zfs, "a", "", "x")], UNIX_EPOCH).unwrap();
        assert_eq!(clear_keep_open(&path).unwrap(), 1);
        assert_eq!(fs::read_to_string(&mine).unwrap(), "precious");
        assert!(!path.is_symlink());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Records without knowing when anything began.
    fn record(path: &Path, side: Side, current: &[Problem], now: SystemTime) -> Result<Vec<Entry>> {
        super::record(path, side, current, &Starts::new(), now)
    }

    /// A line about a server.
    fn entry(at: Since, event: Event, kind: ProblemKind, server: &str, subject: &str, detail: &str) -> Entry {
        super::entry(at, event, Side::Servers, &p(kind, server, subject, detail))
    }

    /// A server and a desktop of one name have problems of their own in the one log, and a stix that
    /// knows no desktops, which takes only lines of six fields, sees none of theirs.
    #[test]
    fn a_desktop_is_no_server_of_the_same_name() {
        let path = temp_log("sides");
        let t = |minute: u64| UNIX_EPOCH + Duration::from_secs(1_797_594_000 + minute * 60);
        let unit = p(ProblemKind::Unit, "pc1", "x.service", "x.service failed");
        for side in [Side::Servers, Side::Desktops] {
            assert_eq!(record(&path, side, std::slice::from_ref(&unit), t(0)).unwrap().len(), 1, "{side:?}");
        }
        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], HEADER);
        assert_eq!(lines[2], format!("{}\tdesktop", lines[1]));
        assert_eq!(lines[1].split('\t').count(), 6);
        let read: Vec<Entry> = lines[1..].iter().map(|l| Entry::from_line(l).unwrap()).collect();
        assert_eq!(read.iter().map(Entry::machine).collect::<Vec<_>>(), ["pc1", "pc1 (desktop)"]);
        assert_eq!(read[1].to_line(), lines[2]);
        // The server's is solved; the desktop's stays, also in a log that is cleared.
        assert_eq!(record(&path, Side::Servers, &[], t(5)).unwrap().len(), 1);
        assert_eq!(clear_keep_open(&path).unwrap(), 1);
        assert_eq!(last_open(&path, Side::Servers).unwrap(), []);
        assert_eq!(last_open(&path, Side::Desktops).unwrap(), [unit]);
        assert_eq!(open_since(&path, Side::Desktops).unwrap().len(), 1);
        // Only the last field may say it, and only that word.
        for bad in [format!("{}\tserver", lines[1]), format!("{}\tdesktop", lines[2])] {
            assert_eq!(Entry::from_line(&bad), None, "{bad}");
        }
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn utc_iso_known_dates() {
        assert_eq!(clock::utc_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(clock::utc_iso(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(clock::utc_iso(1_797_594_000), "2026-12-18T11:40:00Z");
    }

    /// A new problem is logged from its start; one that is open stays as it was first written,
    /// and the lines keep the order in which things were noticed.
    #[test]
    fn a_new_problem_is_logged_from_its_start() {
        let path = temp_log("start");
        let t = |minute: u64| UNIX_EPOCH + Duration::from_secs(1_797_594_000 + minute * 60);
        let ago = |minute: i64, or_earlier| Since { at: 1_797_594_000 + minute * 60, or_earlier };
        let zfs = p(ProblemKind::Zfs, "a", "", "a ZFS pool is not healthy");
        let disk = p(ProblemKind::Disk, "b", "", "root disk 95% full");
        let smart = p(ProblemKind::Smart, "b", "", "a drive reports a SMART failure");
        let key = |p: &Problem| (p.kind, p.server.clone(), p.subject.clone());
        let mut starts = Starts::from([(key(&zfs), ago(-120, true))]);
        super::record(&path, Side::Servers, std::slice::from_ref(&disk), &starts, t(0)).unwrap();
        super::record(&path, Side::Servers, &[disk.clone(), zfs.clone()], &starts, t(10)).unwrap();
        starts = Starts::from([(key(&zfs), ago(-30, false)), (key(&smart), ago(-60, false))]);
        let all = [disk.clone(), zfs.clone(), smart.clone()];
        super::record(&path, Side::Servers, &all, &starts, t(20)).unwrap();
        let times = |text: &str| -> Vec<String> {
            text.lines().skip(1).map(|l| l.split('\t').take(3).collect::<Vec<_>>().join(" ")).collect()
        };
        let want = [
            "2026-12-18T11:40:00Z appeared DISK",
            "<=2026-12-18T09:40:00Z appeared ZFS",
            "2026-12-18T10:40:00Z appeared SMART",
        ];
        assert_eq!(times(&fs::read_to_string(&path).unwrap()), want);
        assert_eq!(last_open(&path, Side::Servers).unwrap(), all, "read back as open, in that order");
        assert_eq!(open_since(&path, Side::Servers).unwrap()[&key(&zfs)], ago(-120, true));
        // Shortened and cleared, it keeps the lines and their order.
        assert_eq!(times(&compact(&fs::read_to_string(&path).unwrap())), want);
        clear_keep_open(&path).unwrap();
        assert_eq!(times(&fs::read_to_string(&path).unwrap()), want);
        // Resolved at the check's time; back again, it began no earlier than that.
        super::record(&path, Side::Servers, std::slice::from_ref(&disk), &starts, t(30)).unwrap();
        let again =
            super::record(&path, Side::Servers, &all, &Starts::from([(key(&zfs), ago(-200, true))]), t(40)).unwrap();
        assert_eq!(again.iter().map(|e| e.at).collect::<Vec<_>>(), [ago(30, false), ago(40, false)]);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn line_round_trip() {
        let e = entry(
            Since::exactly(0),
            Event::Appeared,
            ProblemKind::App,
            "store01",
            "magvault|drive x\tfailing",
            "drive x\tfailing",
        );
        let back = Entry::from_line(&e.to_line()).unwrap();
        assert_eq!(back.subject, "magvault|drive x failing");
        assert_eq!(Entry::from_line(&back.to_line()).unwrap(), back);
        let empty = entry(Since::exactly(60), Event::Resolved, ProblemKind::Hub, "10.0.0.1", "", "unreachable");
        assert_eq!(empty.to_line(), "1970-01-01T00:01:00Z\tresolved\tHUB\t10.0.0.1\t-\tunreachable");
        assert_eq!(Entry::from_line(&empty.to_line()).unwrap(), empty);
        assert_eq!(Entry::from_line(HEADER), None);
        for bad in ["1970-01-01T00:01:00Z\tappeared\tNOPE\ts\t-\td", "t\tappeared\tHUB\ts\t-\td"] {
            assert_eq!(Entry::from_line(bad), None);
        }
    }

    /// `failed_units=-` or `probes_hung=-` in a report: the name is what the log writes for
    /// "no subject".
    #[test]
    fn a_problem_named_dash_is_logged_once() {
        for kind in [ProblemKind::Unit, ProblemKind::Check] {
            let path = temp_log(&format!("dash-{kind:?}"));
            let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
            let dash = p(kind, "a", "-", "- failed");
            assert_eq!(record(&path, Side::Servers, std::slice::from_ref(&dash), t).unwrap().len(), 1);
            assert!(
                record(&path, Side::Servers, std::slice::from_ref(&dash), t).unwrap().is_empty(),
                "{kind:?}: still open, not new"
            );
            assert_eq!(last_open(&path, Side::Servers).unwrap(), [dash]);
            assert_eq!(record(&path, Side::Servers, &[], t).unwrap().len(), 1, "resolved once");
            assert!(record(&path, Side::Servers, &[], t).unwrap().is_empty());
            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn appear_then_resolve_once() {
        let dir = std::env::temp_dir().join(format!("stix-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("problems.log");
        let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
        let cpu1 = p(ProblemKind::Cpu, "a", "", "load 2.5 on 1 core");
        let cpu2 = p(ProblemKind::Cpu, "a", "", "load 3.1 on 1 core");
        let unit = p(ProblemKind::Unit, "a", "x.service", "x.service failed");

        assert_eq!(record(&path, Side::Servers, &[cpu1.clone(), unit.clone()], t).unwrap().len(), 2);
        assert!(
            record(&path, Side::Servers, &[cpu2, unit.clone()], t).unwrap().is_empty(),
            "same identity, new numbers: no event"
        );
        let resolved = record(&path, Side::Servers, &[unit], t).unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].event, Event::Resolved);
        assert_eq!(resolved[0].kind, ProblemKind::Cpu);

        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().next(), Some(HEADER));
        assert_eq!(text.lines().count(), 4);
        assert_eq!(open_problems(&text, Side::Servers).len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Logs hold these texts with "for 30 min" at the end too. A problem that is open in one of them
    /// stays the same one: nothing new in the log, and its start stays.
    #[test]
    fn an_older_text_of_an_open_problem_is_no_event() {
        let old = "# stix-problems/1\n\
             2026-12-27T16:00:00Z\tappeared\tCPU\ta\t-\tload 4.03 on 1 cores for 30 min\n\
             2026-12-27T16:00:00Z\tappeared\tMEM\ta\t-\tmemory 95% used for 30 min\n\
             2026-12-27T16:00:00Z\tappeared\tGPU\ta\t-\tGPU 91% busy for 30 min\n";
        let now = [
            p(ProblemKind::Cpu, "a", "", "load 3.9 on 1 core"),
            p(ProblemKind::Mem, "a", "", "memory 95% used"),
            p(ProblemKind::Gpu, "a", "", "GPU 91% busy"),
        ];
        assert_eq!(changes(old, Side::Servers, &now, &Starts::new(), 1_798_400_000), []);
        assert_eq!(
            changes(old, Side::Servers, &now[..2], &Starts::new(), 1_798_400_000).len(),
            1,
            "and it still ends once"
        );
    }

    /// An unreachable hub says nothing about the servers, so nothing of theirs is
    /// logged as resolved or as appeared again.
    #[test]
    fn unreachable_hub_logs_only_hub() {
        let dir = std::env::temp_dir().join(format!("stix-log-hub-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("problems.log");
        let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
        let app1 = p(ProblemKind::App, "a", "demo|serve down", "serve down");
        let app2 = p(ProblemKind::App, "a", "demo|drive failing", "drive failing");
        let offline = p(ProblemKind::Offline, "b", "", "no vitals for 40 min");
        record(&path, Side::Servers, &[app1.clone(), app2.clone(), offline.clone()], t).unwrap();

        let hub = p(
            ProblemKind::Hub,
            "10.0.0.250",
            "",
            "unreachable: ssh: connect to host 10.0.0.250 port 22: No route to host",
        );
        let shown = crate::status::with_last_shown(vec![hub.clone()], last_open(&path, Side::Servers).unwrap());
        assert_eq!(shown, vec![hub.clone(), offline, app1, app2], "HUB first, then last shown, app order kept");
        let logged = record(&path, Side::Servers, &shown, t).unwrap();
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
        let cpu = p(ProblemKind::Cpu, "a", "", "load 3 on 1 core");
        record(&path, Side::Servers, &[unit.clone(), cpu], t).unwrap();
        record(&path, Side::Servers, std::slice::from_ref(&unit), t).unwrap();
        assert_eq!(entries(&path).unwrap().len(), 3);
        assert_eq!(clear_keep_open(&path).unwrap(), 1);
        let left = entries(&path).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!((left[0].event, left[0].kind), (Event::Appeared, ProblemKind::Unit));
        assert!(record(&path, Side::Servers, &[unit], t).unwrap().is_empty(), "the open problem is not logged again");
        assert_eq!(fs::read_to_string(&path).unwrap().lines().next(), Some(HEADER));
        fs::remove_dir_all(&dir).unwrap();
    }

    fn temp_log(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("stix-log-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("problems.log")
    }

    /// A cut multi-byte character at the end must not make
    /// the log look empty and everything be logged again on every check.
    #[test]
    fn a_damaged_ending_is_not_an_empty_log() {
        let path = temp_log("cut");
        let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
        let unit = p(ProblemKind::Unit, "a", "x.service", "x.service failed");
        record(&path, Side::Servers, std::slice::from_ref(&unit), t).unwrap();
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(b"x\xC3").unwrap();
        for _ in 0..3 {
            assert!(record(&path, Side::Servers, std::slice::from_ref(&unit), t).unwrap().is_empty());
        }
        let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
        assert_eq!(text.matches(HEADER).count(), 1, "one header");
        assert_eq!(text.matches("appeared").count(), 1, "logged once");
        // The next event starts on its own line, so it reads back whole.
        let new = record(&path, Side::Servers, &[], t).unwrap();
        assert_eq!(new.len(), 1, "the unit resolves");
        let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
        assert_eq!(text.lines().last().unwrap(), new[0].to_line());
        assert!(open_problems(&text, Side::Servers).is_empty());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// A desktop's line of which the end is still missing would pass for a server's.
    #[test]
    fn a_line_that_is_being_written_doesnt_count() {
        let path = temp_log("half");
        let unit = p(ProblemKind::Unit, "pc1", "x.service", "x.service failed");
        record(&path, Side::Desktops, std::slice::from_ref(&unit), UNIX_EPOCH).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        for cut in ["\tdesktop\n", "\n"] {
            fs::write(&path, text.strip_suffix(cut).unwrap()).unwrap();
            for side in [Side::Servers, Side::Desktops] {
                assert_eq!(last_open(&path, side).unwrap(), [], "{side:?} {cut:?}");
                assert!(open_since(&path, side).unwrap().is_empty());
            }
            assert!(entries(&path).unwrap().is_empty());
        }
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// The servers' part of one check, the desktops' part of another and the log page's Clear at the same
    /// time. Without a lock a Clear, or a log that is shortened, takes away what another one just wrote.
    #[test]
    fn several_write_the_log_at_once_and_nothing_is_lost() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let path = temp_log("at-once");
        let done = AtomicBool::new(false);
        let both = [Side::Servers, Side::Desktops];
        let stays = p(ProblemKind::Zfs, "a", "", "x");
        let comes = p(ProblemKind::Unit, "a", "x.service", "x.service failed");
        for side in both {
            record(&path, side, std::slice::from_ref(&stays), UNIX_EPOCH).unwrap();
        }
        std::thread::scope(|s| {
            let writers: Vec<_> = both
                .map(|side| {
                    let (path, stays, comes) = (&path, &stays, &comes);
                    s.spawn(move || {
                        for n in 0..150 {
                            let open =
                                if n % 2 == 0 { vec![stays.clone(), comes.clone()] } else { vec![stays.clone()] };
                            assert_eq!(record(path, side, &open, UNIX_EPOCH).unwrap().len(), 1, "{side:?} {n}");
                            assert_eq!(last_open(path, side).unwrap(), open, "{side:?} {n}");
                        }
                    })
                })
                .into();
            let clear = s.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    assert!(clear_keep_open(&path).unwrap() >= 2);
                }
            });
            let ended: Vec<_> = writers.into_iter().map(std::thread::ScopedJoinHandle::join).collect();
            done.store(true, Ordering::Relaxed);
            clear.join().unwrap();
            ended.into_iter().for_each(|e| e.unwrap());
        });
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Only who has something to write needs the lock, and it is said when that can't be had.
    #[test]
    fn a_log_that_cant_be_locked() {
        let path = temp_log("no-lock");
        let unit = [p(ProblemKind::Unit, "a", "x.service", "x.service failed")];
        record(&path, Side::Servers, &unit, UNIX_EPOCH).unwrap();
        let place = path.with_file_name("problems.log.lock");
        fs::remove_file(&place).unwrap();
        fs::create_dir(&place).unwrap();
        assert_eq!(record(&path, Side::Servers, &unit, UNIX_EPOCH).unwrap(), [], "nothing new");
        for e in [record(&path, Side::Servers, &[], UNIX_EPOCH).unwrap_err(), clear_keep_open(&path).unwrap_err()] {
            assert!(e.to_string().contains("problems.log.lock: it is a folder"), "{e}");
        }
        assert_eq!(last_open(&path, Side::Servers).unwrap(), unit);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// A drive that only warned fails, and then only warns again: one problem, with its first start.
    #[test]
    fn a_problem_that_changes_its_level_has_one_more_line() {
        let path = temp_log("level");
        let smart = |detail: &str| [p(ProblemKind::Smart, "a", "", detail)];
        let (warns, fails) = (smart("a drive reports a warning: too hot"), smart("a drive reports a SMART failure"));
        let at = |n: u64| UNIX_EPOCH + std::time::Duration::from_secs(n * 60);
        let check = |now: &[Problem], n: u64| record(&path, Side::Servers, now, at(n)).unwrap().len();
        assert_eq!(check(&warns, 0), 1);
        assert_eq!(check(&smart("a drive reports a warning"), 1), 0, "other words are no other level");
        for (n, now) in [(2, &fails), (4, &warns), (6, &fails)] {
            assert_eq!(check(now, n), 1);
            assert_eq!(check(now, n + 1), 0, "only once");
            assert_eq!(last_open(&path, Side::Servers).unwrap(), now);
            let since = open_since(&path, Side::Servers).unwrap();
            assert_eq!(since.values().copied().collect::<Vec<_>>(), [Since::exactly(0)]);
        }
        let levels: Vec<bool> = entries(&path).unwrap().iter().map(Entry::is_serious).collect();
        assert_eq!(levels, [false, true, false, true]);
        assert_eq!(check(&smart("a drive that was failing is gone"), 8), 1);
        assert_eq!(check(&warns, 8), 0, "the same level");
        assert_eq!(check(&fails, 8), 1);
        assert_eq!(clear_keep_open(&path).unwrap(), 1);
        assert_eq!(last_open(&path, Side::Servers).unwrap(), fails, "the newest text");
        assert_eq!(check(&fails, 8), 0);
        assert_eq!(check(&[], 9), 1);
        assert!(last_open(&path, Side::Servers).unwrap().is_empty(), "one line ends it");
        assert_eq!(check(&warns, 10), 1);
        assert_eq!(
            open_since(&path, Side::Servers).unwrap().into_values().next(),
            Some(Since::exactly(600)),
            "a new one"
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_foreign_or_newer_file_is_refused() {
        let path = temp_log("foreign");
        let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
        fs::write(&path, "hello\n").unwrap();
        let e = record(&path, Side::Servers, &[], t).unwrap_err().to_string();
        assert!(e.contains("is not a stix problem log"), "{e}");
        // A pipe or a folder: said the same way, and not opened, which could wait for ever.
        fs::remove_file(&path).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        let e = record(&path, Side::Servers, &[], t).unwrap_err().to_string();
        assert!(e.contains("is not a stix problem log"), "{e}");
        fs::remove_file(&path).unwrap();
        fs::write(&path, "# stix-problems/2\n").unwrap();
        let e = entries(&path).unwrap_err().to_string();
        assert!(e.contains("newer stix"), "{e}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "# stix-problems/2\n", "left as it was");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Desktops that come and go all the time leave the servers their half of a shortened log.
    #[test]
    fn many_desktop_lines_leave_the_servers_theirs() {
        let line = |n: usize, event: &str, side: Side| {
            let mark = if side == Side::Desktops { "\tdesktop" } else { "" };
            format!("2026-12-19T10:00:00Z\t{event}\tUNIT\tb\tu{n}\tflapping service failed{mark}\n")
        };
        let events = |n: usize, side: Side| line(n, "appeared", side) + &line(n, "resolved", side);
        let count = |log: &str, side: Side| log.lines().filter_map(Entry::from_line).filter(|e| e.side == side).count();
        // An open one of each side, 1000 problems of servers, and then a log full of desktops'.
        let mut log =
            format!("{HEADER}\n") + &line(0, "appeared", Side::Servers) + &line(0, "appeared", Side::Desktops);
        (1..=1000).for_each(|n| log += &events(n, Side::Servers));
        let mut n = 1;
        while log.len() <= MAX_LOG {
            log += &events(n, Side::Desktops);
            n += 1;
        }
        let short = compact(&log);
        assert_eq!(count(&short, Side::Servers), 2001, "all of the servers'");
        let desktops: usize = short.lines().filter(|l| l.ends_with("\tdesktop")).map(|l| l.len() + 1).sum();
        assert!(desktops > MAX_LOG / 5 && desktops < MAX_LOG / 4 + 200, "{desktops}");
        assert!(short.ends_with(&events(n - 1, Side::Desktops)), "the newest");
        for side in [Side::Servers, Side::Desktops] {
            assert_eq!(open_problems(&short, side).len(), 1, "{side:?}: what was open, and nothing else");
        }
        // With servers alone they have all of it.
        let servers = compact(&log.replace("\tdesktop\n", "\n"));
        assert!(servers.len() > MAX_LOG / 2 - 200, "{}", servers.len());
    }

    /// The log is shortened past MAX_LOG and keeps every open problem.
    #[test]
    fn a_large_log_is_shortened_keeping_open_problems() {
        let path = temp_log("big");
        let t = UNIX_EPOCH + Duration::from_secs(1_797_594_000);
        let keep = p(ProblemKind::Zfs, "old", "", "a ZFS pool is not healthy");
        record(&path, Side::Servers, std::slice::from_ref(&keep), t).unwrap();
        // Many short-lived problems after it, written straight in, past the limit.
        let mut text = String::new();
        let mut i = 0;
        while text.len() <= MAX_LOG {
            for ev in ["appeared", "resolved"] {
                text.push_str(&format!("2026-12-19T10:00:00Z\t{ev}\tUNIT\tb\tu{i}\tflapping service failed\n"));
            }
            i += 1;
        }
        OpenOptions::new().append(true).open(&path).unwrap().write_all(text.as_bytes()).unwrap();
        let last = p(ProblemKind::Disk, "c", "", "root disk 95% full");
        // The root disk's line has no subject, so /home's is another problem.
        let home = p(ProblemKind::Disk, "c", "home", "home disk 95% full");
        assert_eq!(record(&path, Side::Servers, &[keep.clone(), last.clone(), home], t).unwrap().len(), 2);
        assert_eq!(
            record(&path, Side::Servers, &[keep.clone(), last.clone()], t).unwrap().len(),
            1,
            "only /home is resolved"
        );
        let size = fs::metadata(&path).unwrap().len();
        assert!(size < MAX_LOG as u64, "shortened to {size}");
        let open: Vec<Problem> = last_open(&path, Side::Servers).unwrap();
        assert!(open.contains(&keep), "the old open problem is still open");
        assert!(open.contains(&last));
        assert!(record(&path, Side::Servers, &[keep, last], t).unwrap().is_empty(), "nothing logged again");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
