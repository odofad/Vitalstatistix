//! The problems that one server's file tells about: every rule about a value in it.

use super::problem::{Problem, ProblemKind, APP_SUBJECT_SEP};
use crate::vitals::{key, value, AppState, Vitals};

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

/// Whether sample `n` of a file (0 is now) shows this problem, for the kinds that the history
/// tells about; `None` for every other kind, and where the sample doesn't have the value.
///
/// The one place for these rules: [`content_problems`] asks it about now, and `since::start`
/// about each earlier sample.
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
    let mut out = Vec::new();
    let now = |kind, subject: &str| shows(v, 0, kind, subject) == Some(true);
    if now(ProblemKind::Zfs, "") {
        out.push(Problem::new(ProblemKind::Zfs, server, "", "a ZFS pool is not healthy"));
    }
    if now(ProblemKind::Smart, "") {
        out.push(Problem::new(ProblemKind::Smart, server, "", "a drive reports a SMART failure"));
    }
    for (subject, disk) in [("", "root"), (HOME_DISK, HOME_DISK)] {
        if let Some(pct) = v.get(disk_key(subject)).filter(|_| now(ProblemKind::Disk, subject)) {
            out.push(Problem::new(ProblemKind::Disk, server, subject, format!("{disk} disk {pct}% full")));
        }
    }
    // One line per unit, up to a limit; the rest fold into one line (audit A-S3).
    for unit in failed_units(v, 0).into_iter().flatten().take(MAX_UNITS) {
        out.push(Problem::new(ProblemKind::Unit, server, unit, format!("{unit} failed")));
    }
    if now(ProblemKind::Unit, MORE_UNITS) {
        let more = failed_units(v, 0).into_iter().flatten().count() - MAX_UNITS;
        out.push(Problem::new(ProblemKind::Unit, server, MORE_UNITS, format!("and {more} more failed units")));
    }
    for tool in v.probes_hung() {
        let detail = format!("{tool} did not answer in {PROBE_SECONDS} s");
        out.push(Problem::new(ProblemKind::Check, server, tool, detail));
    }
    if let Some(n) = failed_logins(v, 0).filter(|_| now(ProblemKind::Logins, "")) {
        out.push(Problem::new(ProblemKind::Logins, server, "", format!("{n} failed SSH logins in the last hour")));
    }
    if let Some(n) = banned(v).filter(|n| *n > 0) {
        out.push(Problem::new(ProblemKind::Fail2ban, server, "", format!("{n} addresses banned")));
    }
    out.extend(prolonged(server, v));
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

fn banned(v: &Vitals) -> Option<u64> {
    v.get(key::FAIL2BAN)?.strip_prefix(value::BANNED_PREFIX)?.parse().ok()
}

/// How far back a value must have stayed over its limit: two 10-minute cron gaps, less a
/// minute of slack each.
const PROLONGED_SECS: i64 = 18 * 60;

/// CPU, MEM and GPU: over their limit now and in every earlier sample back to the first one
/// at least [`PROLONGED_SECS`] old. Under cron that is the two previous samples.
fn prolonged(server: &str, v: &Vitals) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut over = |kind, detail: &dyn Fn(&str) -> String| {
        if let Some(now) = three_over(v, kind) {
            out.push(Problem::new(kind, server, "", detail(now)));
        }
    };
    // Without a word about how long: the log and the dashboard say since when.
    let nproc = cores(v).unwrap_or_default() as u64;
    let s = if nproc == 1 { "" } else { "s" };
    over(ProblemKind::Cpu, &|load| format!("load {load} on {nproc} core{s}"));
    over(ProblemKind::Mem, &|mem| format!("memory {mem}% used"));
    over(ProblemKind::Gpu, &|gpu| format!("GPU {gpu}% busy"));
    out
}

/// The current value that `kind` watches, if it has been over its limit for long enough.
///
/// Judged by the samples' own times, never by how many there are: the collector run by hand
/// three times in a minute is one moment, not 20 minutes. Every sample from now back to
/// the first one at least [`PROLONGED_SECS`] older must be over the limit; a file whose
/// history doesn't reach that far, or has a time that can't be read, raises nothing.
fn three_over(v: &Vitals, kind: ProblemKind) -> Option<&str> {
    let now = v.get(limit(v, kind)?.0)?;
    if shows(v, 0, kind, "") != Some(true) {
        return None;
    }
    let taken = crate::clock::parse_utc_iso(v.get(key::TIMESTAMP)?)?;
    for n in 1..=v.history_count() {
        if shows(v, n, kind, "") != Some(true) {
            return None;
        }
        let then = crate::clock::parse_utc_iso(v.history(n, key::TIMESTAMP)?)?;
        if taken - then >= PROLONGED_SECS {
            return Some(now);
        }
    }
    None
}
