//! The problems that one server's file tells about: every rule about a value in it.

use super::problem::{Problem, ProblemKind, APP_SUBJECT_SEP, DRIVE_GONE, DRIVE_UNSURE, DRIVE_WARNS};
use crate::vitals::{key, value, AppState, Vitals, MAX_RECORD_CHARS};

/// LOGINS is raised at this many failed logins in the collector's window.
pub const LOGINS_AT: u64 = 5;
/// CPU: load above this many times the core count, for three samples.
pub const LOAD_PER_CORE_OVER: f64 = 2.0;
/// MEM: used memory above this percentage, for three samples.
pub const MEM_PCT_OVER: f64 = 90.0;
/// GPU: busy above this percentage, for three samples.
pub const GPU_PCT_OVER: f64 = 80.0;
/// DISK from this root-disk use, in percent (no three-sample rule: disks fill, they don't spike).
pub const DISK_PCT_AT: f64 = 90.0;
/// Failed units shown one per line; more fold into one line.
pub const MAX_UNITS: usize = 20;
/// How long the collector gives a tool (`PROBE_SECONDS` in `collect_vitals.sh`: change them
/// together), for CHECK.
const PROBE_SECONDS: u32 = 20;
/// The subject of a DISK problem about `/home`; the root disk has none.
pub const HOME_DISK: &str = "home";
/// The subject of the UNIT line for the units past [`MAX_UNITS`].
const MORE_UNITS: &str = "+more";

/// The readings that a problem of the machine's own comes from: the kind, its subject, and the key. Every
/// unit has the same one.
pub(super) const WATCHED: [(ProblemKind, &str, &str); 10] = [
    (ProblemKind::Zfs, "", key::ZFS),
    (ProblemKind::Smart, "", key::SMART),
    (ProblemKind::Disk, "", key::ROOT_PCT),
    (ProblemKind::Disk, HOME_DISK, key::HOME_PCT),
    (ProblemKind::Unit, "", key::FAILED_UNITS),
    (ProblemKind::Logins, "", key::FAILED_LOGINS),
    (ProblemKind::Fail2ban, "", key::FAIL2BAN),
    (ProblemKind::Cpu, "", key::LOAD),
    (ProblemKind::Mem, "", key::MEM_USED_PCT),
    (ProblemKind::Gpu, "", key::GPU_UTIL),
];

/// Whether sample `n` of a file (0 is now) shows this problem, for the kinds that the history
/// tells about; `None` for every other kind, and where the sample doesn't have the value.
///
/// The one place for these rules: [`content_problems`] asks it about now, `held` and
/// `since::start` about each earlier sample.
pub fn shows(v: &Vitals, n: u32, kind: ProblemKind, subject: &str) -> Option<bool> {
    let reads = |k: &str, bad: &str| known(v, n, k).map(|s| s == bad);
    match kind {
        ProblemKind::Zfs => reads(key::ZFS, value::NOT_HEALTHY),
        ProblemKind::Smart => reads(key::SMART, value::WARNING),
        ProblemKind::Disk => number(v, n, disk_key(subject)).map(|x| x >= DISK_PCT_AT),
        ProblemKind::Unit => failed_units(v, n).map(|mut units| match subject {
            MORE_UNITS => units.count() > MAX_UNITS,
            _ => units.any(|u| u == subject),
        }),
        ProblemKind::Logins => failed_logins(v, n).map(|x| x >= LOGINS_AT),
        ProblemKind::Fail2ban => match known(v, n, key::FAIL2BAN)? {
            value::NOT_PRESENT => Some(false),
            _ => banned(v, n).map(|x| x > 0),
        },
        ProblemKind::Gpu if v.sample(n, key::GPU_UTIL) == Some(value::NOT_PRESENT) => Some(false),
        ProblemKind::Cpu | ProblemKind::Mem | ProblemKind::Gpu => {
            limit(v, kind).and_then(|(k, limit)| number(v, n, k).map(|x| x > limit))
        }
        _ => None,
    }
}

/// The value of a sample; `None` when it is missing, empty or unknown.
fn known<'a>(v: &'a Vitals, n: u32, k: &str) -> Option<&'a str> {
    v.sample(n, k).filter(|s| !matches!(*s, "" | value::UNKNOWN))
}

fn number(v: &Vitals, n: u32, k: &str) -> Option<f64> {
    v.sample(n, k)?.parse().ok()
}

fn disk_key(subject: &str) -> &'static str {
    if subject == HOME_DISK {
        key::HOME_PCT
    } else {
        key::ROOT_PCT
    }
}

/// The failed units of a sample; `None` when it can't tell.
fn failed_units(v: &Vitals, n: u32) -> Option<impl Iterator<Item = &str>> {
    let units = known(v, n, key::FAILED_UNITS)?;
    Some(if units == value::NONE { "" } else { units }.split_whitespace())
}

fn failed_logins(v: &Vitals, n: u32) -> Option<u64> {
    v.sample(n, key::FAILED_LOGINS)?.parse().ok()
}

/// The value that CPU, MEM or GPU watches, and what it must stay over. The number of cores is
/// the one of now; the samples don't have it.
fn limit(v: &Vitals, kind: ProblemKind) -> Option<(&'static str, f64)> {
    match kind {
        ProblemKind::Cpu => cores(v).map(|n| (key::LOAD, LOAD_PER_CORE_OVER * n)),
        ProblemKind::Mem => Some((key::MEM_USED_PCT, MEM_PCT_OVER)),
        ProblemKind::Gpu => Some((key::GPU_UTIL, GPU_PCT_OVER)),
        _ => None,
    }
}

fn cores(v: &Vitals) -> Option<f64> {
    number(v, 0, key::NPROC).filter(|n| *n > 0.0)
}

/// Problems read from one server's file.
pub fn content_problems(server: &str, v: &Vitals) -> Vec<Problem> {
    let mut out = of_sample(server, v, 0);
    for tool in v.probes_hung() {
        let detail = format!("{tool} did not answer in {PROBE_SECONDS} s");
        out.push(Problem::new(ProblemKind::Check, server, tool, detail));
    }
    for (subject, detail) in without_answer(v) {
        if !out.iter().any(|p| p.kind == ProblemKind::Check && p.subject == subject) {
            out.push(Problem::new(ProblemKind::Check, server, subject, detail));
        }
    }
    if v.get(key::APPS_DIR) == Some(value::UNSAFE) {
        out.push(Problem::new(ProblemKind::Apps, server, "", "/etc/stix/apps.d is unsafe; no app health read"));
    }
    for app in v.apps().into_iter().filter(|a| a.state == AppState::Problem) {
        for record in app.records {
            out.push(Problem::new(ProblemKind::App, server, format!("{}{APP_SUBJECT_SEP}{record}", app.name), record));
        }
    }
    out
}

/// The problems that sample `n` of a file shows, of the kinds that the samples tell about.
pub(super) fn of_sample(server: &str, v: &Vitals, n: u32) -> Vec<Problem> {
    let mut out = Vec::new();
    let then = |kind, subject: &str| shows(v, n, kind, subject) == Some(true);
    if then(ProblemKind::Zfs, "") {
        out.push(Problem::new(ProblemKind::Zfs, server, "", "a ZFS pool is not healthy"));
    }
    if then(ProblemKind::Smart, "") {
        let detail = match v.drive_warning(n) {
            _ if v.drive_gone(n).is_some() => DRIVE_GONE.to_string(),
            _ if v.drive_unsure(n) == Some(false) => DRIVE_UNSURE.to_string(),
            None => "a drive reports a SMART failure".to_string(),
            Some("") => DRIVE_WARNS.to_string(),
            Some(words) => format!("{DRIVE_WARNS}: {words}"),
        };
        out.push(Problem::new(ProblemKind::Smart, server, "", detail));
    }
    for (subject, disk) in [("", "root"), (HOME_DISK, HOME_DISK)] {
        if let Some(pct) = v.sample(n, disk_key(subject)).filter(|_| then(ProblemKind::Disk, subject)) {
            out.push(Problem::new(ProblemKind::Disk, server, subject, format!("{disk} disk {pct}% full")));
        }
    }
    // One line per unit, up to a limit; the rest fold into one line.
    for unit in failed_units(v, n).into_iter().flatten().take(MAX_UNITS) {
        out.push(Problem::new(ProblemKind::Unit, server, unit, format!("{unit} failed")));
    }
    if then(ProblemKind::Unit, MORE_UNITS) {
        let more = failed_units(v, n).into_iter().flatten().count() - MAX_UNITS;
        out.push(Problem::new(ProblemKind::Unit, server, MORE_UNITS, format!("and {more} more failed units")));
    }
    if let Some(count) = failed_logins(v, n).filter(|_| then(ProblemKind::Logins, "")) {
        out.push(Problem::new(ProblemKind::Logins, server, "", format!("{count} failed SSH logins in the last hour")));
    }
    if let Some(count) = banned(v, n).filter(|_| then(ProblemKind::Fail2ban, "")) {
        out.push(Problem::new(ProblemKind::Fail2ban, server, "", format!("{count} addresses banned")));
    }
    for kind in [ProblemKind::Cpu, ProblemKind::Mem, ProblemKind::Gpu] {
        if let Some(detail) = busy(v, n, kind).filter(|_| over_for_long(v, n, kind)) {
            out.push(Problem::new(kind, server, "", detail));
        }
    }
    out
}

/// The tools and apps that have given no answer for long enough, each with what to say: only about readings
/// that could raise a problem. One failure passes; a tool that hangs is told at once.
fn without_answer(v: &Vitals) -> Vec<(&str, String)> {
    let mut out: Vec<(&str, String)> = Vec::new();
    for now in v.no_answers(0) {
        let app = now.app();
        let judged = app.is_some() || WATCHED.iter().any(|(_, _, reading)| *reading == now.reading);
        let name = app.as_deref().unwrap_or(now.tool);
        if !judged || name.is_empty() || name.chars().count() > MAX_RECORD_CHARS {
            continue;
        }
        if out.iter().all(|(tool, _)| *tool != now.tool)
            && for_long(v, 0, |n| v.no_answers(n).any(|then| then.reading == now.reading))
        {
            let why = if now.stopped { " (fail2ban is not running)" } else { "" };
            out.push((now.tool, format!("{name} gave no answer{why}")));
        }
    }
    out
}

fn banned(v: &Vitals, n: u32) -> Option<u64> {
    v.sample(n, key::FAIL2BAN)?.strip_prefix(value::BANNED_PREFIX)?.parse().ok()
}

/// How far back it must have been so: two 10-minute cron gaps, less a minute of slack each.
const PROLONGED_SECS: i64 = 18 * 60;

/// Whether this kind is a problem only when it lasts.
pub(super) fn has_to_last(kind: ProblemKind) -> bool {
    matches!(kind, ProblemKind::Cpu | ProblemKind::Mem | ProblemKind::Gpu)
}

/// What to say of a machine that was this busy in sample `n`. Without a word about how long: the log and
/// the dashboard say since when.
pub(super) fn busy(v: &Vitals, n: u32, kind: ProblemKind) -> Option<String> {
    let value = v.sample(n, limit(v, kind)?.0)?;
    let nproc = cores(v).unwrap_or_default() as u64;
    let s = if nproc == 1 { "" } else { "s" };
    match kind {
        ProblemKind::Cpu => Some(format!("load {value} on {nproc} core{s}")),
        ProblemKind::Mem => Some(format!("memory {value}% used")),
        ProblemKind::Gpu => Some(format!("GPU {value}% busy")),
        _ => None,
    }
}

/// CPU, MEM and GPU: over their limit in sample `from` and in every earlier one back to the first at least
/// [`PROLONGED_SECS`] older. Under cron that is the two previous samples.
pub(super) fn over_for_long(v: &Vitals, from: u32, kind: ProblemKind) -> bool {
    for_long(v, from, |n| shows(v, n, kind, "") == Some(true))
}

/// Whether `so` holds of sample `from` and has held for long enough by then.
///
/// Judged by the samples' own times, never by how many there are: the collector run by hand
/// three times in a minute is one moment, not 20 minutes. Every sample from that one back to
/// the first one at least [`PROLONGED_SECS`] older must be so; a file whose
/// history doesn't reach that far, or has a time that can't be read, raises nothing.
fn for_long(v: &Vitals, from: u32, so: impl Fn(u32) -> bool) -> bool {
    let taken = |n: u32| v.sample(n, key::TIMESTAMP).and_then(crate::clock::parse_utc_iso);
    let Some(end) = taken(from).filter(|_| so(from)) else { return false };
    for n in from + 1..=v.history_count() {
        match taken(n).filter(|_| so(n)) {
            None => return false,
            Some(then) if end - then >= PROLONGED_SECS => return true,
            Some(_) => {}
        }
    }
    false
}
