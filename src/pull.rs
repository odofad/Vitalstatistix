//! Copying the vitals files from the hub: two `sftp` sessions into a download folder
//! (docs/PLAN.md, "Client"). What arrives is judged and cached by `fetch`.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use crate::clock::HubTime;
use crate::cmd;
use crate::error::{Ctx, ErrorKind, Result};
use crate::fetch::{read_vitals, remove_if_there, ssh_options, Config, HubError, Limits, Paths, REMOTE_DIR, SUFFIX};
use crate::listing::{Known, Plan, CUT_OFF};
use crate::paused;
use crate::setup;
use crate::side::Side;
use crate::vitals::{ParseError, MAX_FILE};

/// Speed limit for the copying run, in Kbit/s (sftp's `-l`): about 1 MB/s. A file that grows
/// while it is copied can then fill at most about 90 MB of this client's disk before
/// [`cmd::NETWORK`] stops it, while 500 files of the largest size still take only about 33 s.
const COPY_KBITS: &str = "8000";

/// Which of a check's two sftp runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    List,
    Copy,
}

/// What one fetch from the hub gave.
pub enum Pulled {
    /// The hub's folder was listed; the files that could be copied are in the download
    /// folder. `hub_now` is the hub's clock, from the probe. `unfinished`: the time limit
    /// passed before every file was copied.
    Listed { plan: Plan, hub_now: Option<HubTime>, unfinished: bool },
    /// No connection, refused login, or the folder can't be read.
    Failed(HubError),
}

/// Two `sftp` sessions within one limit, [`cmd::NETWORK`] at most, so a file's size is known before
/// it is copied: any key holder can make a file of any size. The first can have a shorter one of its own.
/// 1. list the folder with sizes, write the clock probe and read its time back (the hub's clock), and for the
///    servers get the list of those that are paused (`crate::paused`), which a hub may not have;
/// 2. copy, by name, only the files [`Plan`] wants.
///
/// Decided by sftp's exit code and by what arrived, never by its message text:
/// - 255: no connection or no login: the hub is unreachable;
/// - 1: connected, but the folder can't be listed (missing, unreadable);
/// - 0: listed. A listed file that didn't arrive is a bad fetch for that server only.
///
/// # Errors
/// Local file problems, or sftp not installed; a hub that can't be read is [`Pulled::Failed`].
pub fn pull(cfg: &Config, paths: &Paths, incoming: &Path, limits: &Limits, known: &Known) -> Result<Pulled> {
    let target = format!("{}@{}", cfg.user, setup::scp_host(&cfg.hub));
    let batch_file = incoming.join(".batch");
    let sftp = |run: Run, batch: &str, limit: Duration| {
        fs::write(&batch_file, batch).ctx(|| format!("writing {}", batch_file.display()))?;
        let mut args = run_options(run, &batch_file);
        args.extend(ssh_options(&paths.key, &paths.known_hosts));
        args.push(target.clone());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        #[cfg(test)]
        if cfg.hub == NO_HUB {
            return cmd::capture("sh", &["-c", NO_WAY], None, limit);
        }
        cmd::capture("sftp", &args, None, limit)
    };
    pull_with(sftp, REMOTE_DIR, paths.side, incoming, limits, known)
}

/// In the tests no sftp is started for this hub, which has no way to it: the real one would say what the ssh
/// settings of this computer make of it, and a package build may have none.
#[cfg(test)]
const NO_HUB: &str = "host.invalid";
#[cfg(test)]
const NO_WAY: &str = "echo 'ssh: Could not resolve hostname host.invalid: Name or service not known' >&2; exit 255";

/// sftp's own options for one run. No -q: it would also hide ssh's reason for a failed
/// connection.
fn run_options(run: Run, batch_file: &Path) -> Vec<String> {
    let mut args = vec!["-b".to_string(), batch_file.to_string_lossy().into_owned()];
    if run == Run::Copy {
        args.extend(["-l".to_string(), COPY_KBITS.to_string()]);
    }
    args
}

/// [`pull`] with the way to run one sftp batch given, so it is tested without a hub.
fn pull_with(
    sftp: impl Fn(Run, &str, Duration) -> Result<cmd::Ran>,
    dir: &str,
    side: Side,
    incoming: &Path,
    limits: &Limits,
    known: &Known,
) -> Result<Pulled> {
    let start = Instant::now();
    let probe_src = incoming.join(".probe");
    fs::write(&probe_src, "").ctx(|| format!("writing {}", probe_src.display()))?;
    let probe_back = incoming.join(".clock");
    let probe = format!("{dir}/.clock-{}", probe_name());
    let q = |p: &Path| format!("\"{}\"", p.display());
    let mut batch = format!(
        "ls -ln {dir}\n-put {src} {probe}\n-get -p {probe} {back}\n",
        src = q(&probe_src),
        back = q(&probe_back)
    );
    // Beside the reports' folder, and after it: of a listing that is too long the start is lost.
    let list = format!("{}/{}", dir.rsplit_once('/').map_or("", |(above, _)| above), paused::FILE);
    let list_here = incoming.join(paused::INCOMING);
    if side == Side::Servers {
        batch += &format!("-ls -ln {list}\n-get {list} {}\n", q(&list_here));
    }
    let r = match sftp(Run::List, &batch, limits.listing.min(limits.copying)) {
        Ok(r) => r,
        Err(e) if e.kind() == ErrorKind::Timeout => return Ok(Pulled::Failed(HubError::Unreachable(e.to_string()))),
        Err(e) => return Err(e),
    };
    if let Some(why) = failure(&r) {
        return Ok(Pulled::Failed(why));
    }
    let hub_now = fs::metadata(&probe_back).and_then(|m| m.modified()).ok().map(HubTime);
    let mut plan = Plan::new(&r.stdout, dir, r.stdout_cut, known);
    plan.no_paused = is_there(&r.stdout, &list) && !list_here.is_file();

    let batch: String = plan
        .wanted()
        .into_iter()
        .map(|n| format!("-get -p {dir}/{n}{SUFFIX} {}\n", q(&incoming.join(format!("{n}{SUFFIX}")))))
        .collect();
    let mut unfinished = false;
    if !batch.is_empty() {
        let copying_from = SystemTime::now();
        match sftp(Run::Copy, &batch, limits.copying.saturating_sub(start.elapsed())) {
            Ok(r) => {
                if let Some(why) = failure(&r) {
                    return Ok(Pulled::Failed(why));
                }
            }
            Err(e) if e.kind() == ErrorKind::Timeout => {
                unfinished = true;
                stopped_midway(&mut plan, incoming, copying_from)?;
            }
            Err(e) => return Err(e),
        }
        drop_oversized(&mut plan, incoming)?;
    }
    Ok(Pulled::Listed { plan, hub_now, unfinished })
}

/// Whether sftp's `ls -ln` shows `path`, or something in it. No file's name can look like that: it has no `/`.
fn is_there(stdout: &str, path: &str) -> bool {
    let (itself, within) = (format!(" {path}"), format!(" {path}/"));
    let listed = stdout.lines().filter(|l| !l.starts_with("sftp>"));
    listed.into_iter().any(|l| l.ends_with(&itself) || l.contains(&within))
}

/// Why an sftp run got nothing, by its exit code; `None` when it worked.
fn failure(r: &cmd::Ran) -> Option<HubError> {
    if r.ok() {
        return None;
    }
    let why = if r.stderr.trim().is_empty() { format!("sftp exited with {}", r.status) } else { r.stderr_line() };
    Some(if r.status.code() == Some(255) { HubError::Unreachable(why) } else { HubError::FolderUnreadable(why) })
}

/// Sorts out a copying run the time limit stopped: every file that didn't arrive goes to
/// [`Plan::not_reached`], and the one sftp was busy with is removed and marked [`CUT_OFF`].
/// That is the last one to arrive, if it isn't whole or doesn't have the hub's time yet: sftp
/// sets the time after the last byte, so until then an old file would look fresh. One already
/// past the size limit grew since the listing, and is marked too large: the time ran out
/// because of the file, not the link.
fn stopped_midway(plan: &mut Plan, incoming: &Path, copying_from: SystemTime) -> Result<()> {
    let path = |n: &str| incoming.join(format!("{n}{SUFFIX}"));
    let mut order: Vec<String> = plan.wanted().into_iter().map(str::to_string).collect();
    let not_reached = order.split_off(order.iter().rposition(|n| path(n).exists()).map_or(0, |i| i + 1));
    if let Some(last) = order.last() {
        let file = path(last);
        let about = fs::metadata(&file).ctx(|| format!("reading {}", file.display()))?;
        let modified = about.modified().ctx(|| format!("reading {}", file.display()))?;
        if modified >= copying_from || read_vitals(&file).is_err() {
            remove_if_there(&file)?;
            for e in plan.take.iter_mut().filter(|e| e.name == *last) {
                let grew = about.len() > MAX_FILE as u64;
                e.refused = Some(if grew { ParseError::TooLarge.to_string() } else { CUT_OFF.to_string() });
            }
        }
    }
    plan.set_not_reached(not_reached);
    Ok(())
}

/// Removes every file that arrived larger than the limit (it grew after it was listed), so
/// it never reaches the cache.
fn drop_oversized(plan: &mut Plan, incoming: &Path) -> Result<()> {
    for e in plan.take.iter_mut().filter(|e| e.refused.is_none()) {
        let file = incoming.join(format!("{}{SUFFIX}", e.name));
        if fs::metadata(&file).is_ok_and(|m| m.len() > MAX_FILE as u64) {
            remove_if_there(&file)?;
            e.refused = Some(ParseError::TooLarge.to_string());
        }
    }
    Ok(())
}

/// This client's probe file name on the hub: host and user, so clients never share one.
fn probe_name() -> String {
    let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default();
    let host = setup::short_hostname().unwrap_or_default();
    let raw = format!("{host}-{user}");
    raw.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::fetch;
    use crate::listing::{Past, Turn};
    use std::cell::RefCell;
    use std::path::PathBuf;

    const SFTP_SERVER: &str = "/usr/lib/openssh/sftp-server";
    const LIMIT: Duration = Duration::from_secs(20);
    const LIMITS: Limits = Limits { listing: LIMIT, copying: LIMIT, margin: LIMIT };

    fn healthy() -> String {
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/healthy-resolute.vitals"))
            .unwrap()
    }

    /// A folder for the hub's files and one for the download.
    fn folders(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("stix-pull-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (hub, inc) = (d.join("files"), d.join("incoming"));
        fs::create_dir_all(&hub).unwrap();
        fs::create_dir_all(&inc).unwrap();
        (d, hub, inc)
    }

    /// The package's build has both. A build by hand may not, and they refuse a user without a name.
    fn sftp_server_works() -> bool {
        let named = || cmd::capture("id", &["-un"], None, LIMIT).is_ok_and(|r| r.ok());
        let works = Path::new(SFTP_SERVER).exists() && cmd::capture("sftp", &["-h"], None, LIMIT).is_ok() && named();
        if !works {
            eprintln!("not tested: no sftp, no {SFTP_SERVER}, or a user without a name");
        }
        works
    }

    /// The real sftp client talking to a local sftp-server: no network, no login.
    fn local_sftp(d: &Path, run: Run, batch: &str, limit: Duration) -> Result<cmd::Ran> {
        let file = d.join("batch");
        fs::write(&file, batch).unwrap();
        let mut args = run_options(run, &file);
        args.extend(["-D".to_string(), SFTP_SERVER.to_string()]);
        cmd::capture("sftp", &args.iter().map(String::as_str).collect::<Vec<_>>(), None, limit)
    }

    fn vitals_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(SUFFIX))
            .collect();
        v.sort();
        v
    }

    fn ran(code: i32, stdout: &str) -> cmd::Ran {
        let mut r = cmd::capture("sh", &["-c", &format!("exit {code}")], None, LIMIT).unwrap();
        r.stdout = stdout.to_string();
        r
    }

    #[test]
    fn real_sftp_copies_only_small_regular_files() {
        if !sftp_server_works() {
            return;
        }
        let (d, hub, inc) = folders("real");
        fs::write(hub.join("good.vitals"), healthy()).unwrap();
        fs::write(hub.join("huge.vitals"), "x".repeat(70_000)).unwrap();
        fs::create_dir(hub.join("dir.vitals")).unwrap();
        fs::write(hub.join("huge.vitals\n"), "x").unwrap();
        fs::write(hub.join("huge.vitals\r"), "x").unwrap();
        fs::write(hub.join("-dash.vitals"), "x").unwrap();
        fs::write(hub.join("a b.vitals"), "x").unwrap();
        let dir = hub.to_string_lossy().into_owned();
        let p =
            pull_with(|r, b, l| local_sftp(&d, r, b, l), &dir, Side::Servers, &inc, &LIMITS, &Known::new()).unwrap();
        let Pulled::Listed { plan, hub_now, unfinished } = p else { panic!("listed") };
        assert!(hub_now.is_some() && !unfinished);
        assert_eq!(vitals_in(&inc), ["good.vitals"]);
        let listed: Vec<_> = plan.take.iter().map(|e| (e.name.as_str(), e.refused.as_deref())).collect();
        assert_eq!(
            listed,
            [
                ("dir", Some("on the hub this is a folder, not a report; move it away there")),
                ("good", None),
                ("huge", Some("file larger than 65536 bytes")),
            ]
        );
        fs::remove_dir_all(&d).unwrap();
    }

    /// A hub may have no list of paused servers, or one that this account can't read. Neither ends the run.
    #[test]
    fn the_list_of_paused_servers_comes_when_there_is_one() {
        use std::os::unix::fs::PermissionsExt;
        if !sftp_server_works() {
            return;
        }
        let (d, hub, inc) = folders("paused");
        fs::write(hub.join("a.vitals"), healthy()).unwrap();
        let list = d.join("paused");
        // Whether it came, and whether it is missed.
        let pulled = |side| {
            let _ = fs::remove_file(inc.join(paused::INCOMING));
            let dir = hub.to_string_lossy().into_owned();
            let p = pull_with(|r, b, l| local_sftp(&d, r, b, l), &dir, side, &inc, &LIMITS, &Known::new()).unwrap();
            let Pulled::Listed { plan, hub_now, .. } = p else { panic!("listed") };
            assert!(hub_now.is_some() && vitals_in(&inc) == ["a.vitals"]);
            (fs::read_to_string(inc.join(paused::INCOMING)).ok(), plan.no_paused)
        };
        assert_eq!(pulled(Side::Servers), (None, false), "a hub without one");
        fs::write(&list, "web03 5\n").unwrap();
        assert_eq!(pulled(Side::Servers), (Some("web03 5\n".into()), false));
        assert_eq!(pulled(Side::Desktops), (None, false), "not asked for");
        fs::set_permissions(&list, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&list).is_err() {
            assert_eq!(pulled(Side::Servers), (None, true));
        }
        fs::remove_file(&list).unwrap();
        fs::create_dir(&list).unwrap();
        fs::write(list.join("x"), "").unwrap();
        assert_eq!(pulled(Side::Servers), (None, true), "a folder");
        fs::remove_dir_all(&d).unwrap();
    }

    /// A folder in the place of a report is a bad file of that name: UNREADABLE after two checks, with the last
    /// good report kept, and the others are read as ever. The same for servers and desktops.
    #[test]
    fn a_folder_with_a_reports_name_touches_no_other_machine() {
        if !sftp_server_works() {
            return;
        }
        for (side, of) in [("servers", Side::Servers), ("desktops", Side::Desktops)] {
            let (d, hub, inc) = folders(&format!("folder-{side}"));
            let servers = Paths::under(&d, None, None);
            let paths = if of == Side::Desktops { servers.of_desktops() } else { servers };
            fs::create_dir_all(&paths.cache).unwrap();
            let check = || {
                let dir = hub.to_string_lossy().into_owned();
                let known = fetch::known_servers(&paths.cache).unwrap();
                let p = pull_with(|r, b, l| local_sftp(&d, r, b, l), &dir, of, &inc, &LIMITS, &known).unwrap();
                let f = fetch::take_in(p, &paths, &inc, SystemTime::now()).unwrap();
                assert_eq!(f.hub_error, None, "{side}");
                let brief = |c: &fetch::Cached| (c.name.clone(), c.vitals.is_some(), c.unreadable.clone());
                f.servers.iter().map(brief).collect::<Vec<_>>()
            };
            let good = |name: &str| (name.to_string(), true, None);
            fs::write(hub.join("a.vitals"), healthy()).unwrap();
            fs::write(hub.join("c.vitals"), healthy()).unwrap();
            assert_eq!(check(), [good("a"), good("c")], "{side}");

            fs::rename(hub.join("a.vitals"), d.join("a.old")).unwrap();
            for name in ["a.vitals", "b.vitals"] {
                fs::create_dir(hub.join(name)).unwrap();
                fs::write(hub.join(name).join("x.vitals"), healthy()).unwrap();
            }
            assert_eq!(check(), [good("a"), good("c")], "{side}: one bad fetch is nothing yet");
            let why = Some("on the hub this is a folder, not a report; move it away there".to_string());
            let bad = [("a".to_string(), true, why.clone()), ("b".to_string(), false, why), good("c")];
            assert_eq!(check(), bad, "{side}");

            fs::rename(hub.join("a.vitals"), d.join("a.folder")).unwrap();
            fs::rename(hub.join("b.vitals"), d.join("b.folder")).unwrap();
            fs::write(hub.join("a.vitals"), healthy()).unwrap();
            assert_eq!(check(), [good("a"), good("c")], "{side}: over once the folder is away");
            fs::remove_dir_all(&d).unwrap();
        }
    }

    /// An sftp that ends and leaves something behind that has its stdout or its stderr open, as a
    /// `ProxyCommand` in the user's own ssh config can.
    #[test]
    fn an_sftp_that_leaves_something_behind_holds_nothing_up() {
        if !sftp_server_works() {
            return;
        }
        for kept in ["2>/dev/null", ">/dev/null"] {
            let (d, hub, inc) = folders("left-behind");
            fs::write(hub.join("a.vitals"), healthy()).unwrap();
            let tool = format!("sftp \"$@\"; rc=$?; setsid sleep 60 {kept} & exit $rc");
            let sftp = |run: Run, batch: &str, limit: Duration| {
                let file = d.join("batch");
                fs::write(&file, batch).unwrap();
                let mut args = vec!["-c".to_string(), tool.clone(), "sftp".to_string()];
                args.extend(run_options(run, &file));
                args.extend(["-D".to_string(), SFTP_SERVER.to_string()]);
                cmd::capture("sh", &args.iter().map(String::as_str).collect::<Vec<_>>(), None, limit)
            };
            let start = Instant::now();
            let p = pull_with(sftp, &hub.to_string_lossy(), Side::Servers, &inc, &LIMITS, &Known::new()).unwrap();
            assert!(start.elapsed() < Duration::from_secs(40), "{kept}: {:?}", start.elapsed());
            let Pulled::Listed { plan, hub_now, unfinished } = p else { panic!("listed") };
            assert!(hub_now.is_some() && !unfinished && !plan.cut, "{kept}");
            assert_eq!(vitals_in(&inc), ["a.vitals"], "{kept}");
            fs::remove_dir_all(&d).unwrap();
        }
    }

    /// Any key holder can take the mode off this client's probe file on the hub, so that its
    /// clock can't be read. A file dated in the future must not look fresh for that.
    #[test]
    fn a_spoiled_probe_file_hides_no_future_date() {
        use std::os::unix::fs::PermissionsExt;
        if !sftp_server_works() {
            return;
        }
        let (d, hub, inc) = folders("probe");
        let now = SystemTime::now();
        fs::write(hub.join("a.vitals"), healthy()).unwrap();
        let file = fs::File::options().write(true).open(hub.join("a.vitals")).unwrap();
        file.set_modified(now + Duration::from_secs(12 * 60 + 30)).unwrap();
        let probe = hub.join(format!(".clock-{}", probe_name()));
        fs::write(&probe, "").unwrap();
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&probe).is_ok() {
            return; // root can read it all the same
        }
        let dir = hub.to_string_lossy().into_owned();
        let p =
            pull_with(|r, b, l| local_sftp(&d, r, b, l), &dir, Side::Servers, &inc, &LIMITS, &Known::new()).unwrap();
        assert!(matches!(p, Pulled::Listed { hub_now: None, unfinished: false, .. }), "listed, its clock unknown");
        let paths = Paths { cache: d.join("cache"), ..Paths::under(&d, None, None) };
        let f = fetch::take_in(p, &paths, &inc, now).unwrap();
        assert_eq!(f.clock_offset, None);
        assert_eq!(f.servers[0].ahead.as_secs() / 60, 12, "{:?}", f.servers[0]);
        fs::remove_dir_all(&d).unwrap();
    }

    fn listing(names: &[&str]) -> String {
        names.iter().map(|n| format!("-rw-r----- ? vitals vitals 3000 Dec 27 00:58 /files/{n}.vitals\n")).collect()
    }

    /// A double for sftp: the first run lists `a`, `b`, `c`; the second copies `a` and part
    /// of `b`, then runs out of time.
    #[test]
    fn a_copy_that_runs_out_of_time_keeps_what_arrived() {
        let (d, _, inc) = folders("late");
        let old = SystemTime::now() - Duration::from_secs(300);
        let batches = RefCell::new(Vec::new());
        let sftp = |_, batch: &str, limit: Duration| {
            batches.borrow_mut().push((batch.to_string(), limit));
            if batches.borrow().len() == 1 {
                return Ok(ran(0, &listing(&["a", "b", "c"])));
            }
            fs::write(inc.join("a.vitals"), healthy()).unwrap();
            fs::File::options().write(true).open(inc.join("a.vitals")).unwrap().set_modified(old).unwrap();
            fs::write(inc.join("b.vitals"), &healthy()[..200]).unwrap();
            Err(Error::new(ErrorKind::Timeout, "sftp did not finish within 90 s"))
        };
        let p = pull_with(sftp, "/files", Side::Servers, &inc, &LIMITS, &Known::new()).unwrap();
        assert!(matches!(p, Pulled::Listed { unfinished: true, .. }), "not an unreachable hub");
        assert_eq!(vitals_in(&inc), ["a.vitals"], "the half-copied file is gone");
        let Pulled::Listed { plan, .. } = p else { panic!("listed") };
        let why: Vec<_> = plan.take.iter().map(|e| e.refused.as_deref()).collect();
        assert_eq!(why, [None, Some(CUT_OFF)]);
        assert_eq!(plan.not_reached, ["c"]);
        let batches = batches.into_inner();
        assert!(!batches[1].0.contains('*') && batches[1].0.lines().count() == 3, "{}", batches[1].0);
        assert!(batches[1].1 < LIMIT, "both runs share one limit");
        fs::remove_dir_all(&d).unwrap();
    }

    /// A hub that hangs is given up at the end of the listing's own time, which counts for the copying.
    #[test]
    fn a_listing_that_doesnt_come_is_the_end() {
        let (d, _, inc) = folders("hangs");
        let limits = Limits { listing: Duration::from_secs(5), ..LIMITS };
        for hangs in [true, false] {
            let runs = RefCell::new(Vec::new());
            let sftp = |run, _: &str, limit: Duration| {
                runs.borrow_mut().push((run, limit));
                match hangs {
                    true => Err(Error::new(ErrorKind::Timeout, "sftp did not finish within 5 s")),
                    false => Ok(ran(0, &listing(&["a"]))),
                }
            };
            let p = pull_with(sftp, "/files", Side::Servers, &inc, &limits, &Known::new()).unwrap();
            assert_eq!(matches!(p, Pulled::Failed(HubError::Unreachable(_))), hangs);
            let runs = runs.into_inner();
            assert_eq!(runs[0], (Run::List, limits.listing));
            assert_eq!(runs.len(), if hangs { 1 } else { 2 });
            assert!(hangs || runs[1].1 > limits.listing && runs[1].1 < limits.copying, "{runs:?}");
        }
        fs::remove_dir_all(&d).unwrap();
    }

    /// All bytes copied but stopped before sftp set the hub's time: it would look fresh.
    #[test]
    fn a_whole_file_without_the_hubs_time_is_not_used() {
        let (d, _, inc) = folders("notime");
        let sftp = |run, _: &str, _| {
            if run == Run::List {
                return Ok(ran(0, &listing(&["a"])));
            }
            // File times are coarser than the clock: write until this one is later.
            let from = SystemTime::now();
            let file = inc.join("a.vitals");
            while !fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| t >= from) {
                fs::write(&file, healthy()).unwrap();
            }
            Err(Error::new(ErrorKind::Timeout, "late"))
        };
        pull_with(sftp, "/files", Side::Servers, &inc, &LIMITS, &Known::new()).unwrap();
        assert!(vitals_in(&inc).is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn exit_codes_keep_their_meaning_in_both_runs() {
        let (d, _, inc) = folders("codes");
        for failing_run in [Run::List, Run::Copy] {
            for (code, unreachable) in [(255, true), (1, false)] {
                let sftp =
                    |run, _: &str, _| Ok(if run == failing_run { ran(code, "") } else { ran(0, &listing(&["a"])) });
                let Pulled::Failed(why) =
                    pull_with(sftp, "/files", Side::Servers, &inc, &LIMITS, &Known::new()).unwrap()
                else {
                    panic!("failed")
                };
                assert_eq!(matches!(why, HubError::Unreachable(_)), unreachable, "{failing_run:?} {code}");
            }
        }
        let late = |_, _: &str, _| Err(Error::new(ErrorKind::Timeout, "late"));
        let p = pull_with(late, "/files", Side::Servers, &inc, &LIMITS, &Known::new()).unwrap();
        assert!(matches!(p, Pulled::Failed(HubError::Unreachable(_))), "the listing itself ran out of time");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_empty_hub_needs_one_run() {
        let (d, _, inc) = folders("empty");
        let runs = RefCell::new(0);
        let sftp = |_, _: &str, _| {
            *runs.borrow_mut() += 1;
            Ok(ran(0, "sftp> ls -ln /files\n"))
        };
        assert!(matches!(
            pull_with(sftp, "/files", Side::Servers, &inc, &LIMITS, &Known::new()).unwrap(),
            Pulled::Listed { unfinished: false, .. }
        ));
        assert_eq!(runs.into_inner(), 1);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn only_the_copying_run_has_a_speed_limit() {
        let file = Path::new("/b");
        assert_eq!(run_options(Run::List, file), ["-b", "/b"]);
        assert_eq!(run_options(Run::Copy, file), ["-b", "/b", "-l", "8000"]);
    }

    /// Real sftp and a file that jumps in size once listed: the check stops in time, a
    /// bounded amount is written, and none of it is left.
    #[test]
    fn a_file_that_grows_after_the_listing_leaves_nothing() {
        if !sftp_server_works() {
            return;
        }
        let (d, hub, inc) = folders("grows");
        for n in ["a", "b", "c"] {
            fs::write(hub.join(format!("{n}.vitals")), healthy()).unwrap();
            let f = fs::File::options().write(true).open(hub.join(format!("{n}.vitals"))).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(300)).unwrap();
        }
        let written = RefCell::new(0);
        let sftp = |run, batch: &str, _| {
            if run == Run::List {
                return local_sftp(&d, run, batch, LIMIT);
            }
            // Sparse, and small enough to do no harm if the speed limit is ever lost.
            fs::File::options().write(true).open(hub.join("b.vitals")).unwrap().set_len(20 << 20).unwrap();
            let r = local_sftp(&d, run, batch, Duration::from_secs(2));
            *written.borrow_mut() = fs::metadata(inc.join("b.vitals")).unwrap().len();
            r
        };
        let p = pull_with(sftp, &hub.to_string_lossy(), Side::Servers, &inc, &LIMITS, &Known::new()).unwrap();
        let written = written.into_inner();
        assert!(written > MAX_FILE as u64 && written < 4_000_000, "about 1 MB/s: {written}");
        assert_eq!(vitals_in(&inc), ["a.vitals"]);
        let Pulled::Listed { plan, unfinished: true, .. } = p else { panic!("ran out of time") };
        assert_eq!(plan.take[1].refused.as_deref(), Some("file larger than 65536 bytes"));
        // Next time it goes last, so `c` is copied before the time runs out again.
        let known: Known = plan
            .take
            .iter()
            .map(|e| {
                let turn = e.refused.as_deref().map_or(Turn::Usual, Turn::after);
                (e.name.clone(), Past { turn, good: true, cached: true })
            })
            .collect();
        assert_eq!(Plan::new(&listing(&["a", "b", "c"]), "/files", false, &known).wanted(), ["a", "c", "b"]);
        fs::remove_dir_all(&d).unwrap();
    }

    /// It grew, but sftp still finished in time: never handed on.
    #[test]
    fn an_oversized_file_that_arrives_whole_is_removed() {
        let (d, _, inc) = folders("over");
        let sftp = |run, _: &str, _| {
            if run == Run::Copy {
                fs::write(inc.join("a.vitals"), "x".repeat(MAX_FILE + 1)).unwrap();
            }
            Ok(ran(0, &listing(&["a"])))
        };
        let p = pull_with(sftp, "/files", Side::Servers, &inc, &LIMITS, &Known::new()).unwrap();
        assert!(vitals_in(&inc).is_empty());
        let Pulled::Listed { plan, .. } = p else { panic!("listed") };
        assert_eq!(plan.take[0].refused.as_deref(), Some("file larger than 65536 bytes"));
        fs::remove_dir_all(&d).unwrap();
    }

    /// One whole check of a hub with `names`, over a link that copies `whole` files, then part
    /// of the next, before the time runs out. `growing` files never end. Gives the servers copied.
    fn check_over(d: &Path, names: &[&str], whole: usize, growing: &[&str]) -> (Vec<String>, fetch::Fetched) {
        let paths = Paths { cache: d.join("cache"), ..Paths::under(d, None, None) };
        let inc = d.join("incoming");
        fs::create_dir_all(&inc).unwrap();
        fs::create_dir_all(&paths.cache).unwrap();
        let copied = RefCell::new(Vec::new());
        let sftp = |run, batch: &str, _| {
            if run == Run::List {
                fs::write(inc.join(".clock"), "").unwrap();
                return Ok(ran(0, &listing(names)));
            }
            for l in batch.lines() {
                let name = l.split(['/', '.']).nth(2).unwrap();
                let file = inc.join(format!("{name}{SUFFIX}"));
                let grows = growing.contains(&name);
                if grows || copied.borrow().len() == whole {
                    fs::write(&file, "x".repeat(if grows { MAX_FILE + 1 } else { 100 })).unwrap();
                    return Err(Error::new(ErrorKind::Timeout, "late"));
                }
                fs::write(&file, healthy()).unwrap();
                let old = SystemTime::now() - Duration::from_secs(60);
                fs::File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();
                copied.borrow_mut().push(name.to_string());
            }
            Ok(ran(0, ""))
        };
        let known = fetch::known_servers(&paths.cache).unwrap();
        let p = pull_with(sftp, "/files", Side::Servers, &inc, &LIMITS, &known).unwrap();
        let fetched = fetch::take_in(p, &paths, &inc, SystemTime::now()).unwrap();
        fs::remove_dir_all(&inc).unwrap();
        (copied.into_inner(), fetched)
    }

    /// The servers each of `checks` checks copied, as one word per check.
    fn copied_over(tag: &str, checks: usize, names: &[&str], whole: usize, growing: &[&str]) -> Vec<String> {
        let (d, _, _) = folders(tag);
        let copied = (0..checks).map(|_| check_over(&d, names, whole, growing).0.concat()).collect();
        fs::remove_dir_all(&d).unwrap();
        copied
    }

    /// Two files fit in a check, one is cut off, and there are seven: every server gets its
    /// turn, the longest waiting first, and none is called unreadable for the slow link.
    #[test]
    fn a_too_slow_link_reaches_different_servers_each_time() {
        let (d, _, _) = folders("slow");
        let names = ["a", "b", "c", "d", "e", "f", "g"];
        let turns: Vec<_> = (0..5).map(|_| check_over(&d, &names, 2, &[])).collect();
        let copied: Vec<String> = turns.iter().map(|(c, _)| c.concat()).collect();
        assert_eq!(copied, ["ab", "de", "cg", "fb", "ae"]);
        for (_, f) in &turns {
            assert!(f.servers.iter().all(|s| s.unreadable.is_none()), "{:?}", f.servers);
            assert_eq!(f.warnings, [fetch::Warning::Unfinished { missing: 5, of: 7 }], "one line, not one per server");
        }
        let first = &turns[0].1;
        assert_eq!(
            (first.servers.len(), first.listed.as_ref().map(std::collections::BTreeSet::len)),
            (2, Some(7)),
            "stix status counts the files on the hub"
        );
        let not_judged: Vec<_> = turns[1].1.servers.iter().filter(|s| s.left_out).map(|s| s.name.as_str()).collect();
        assert_eq!(not_judged, ["a", "b"], "their copies are old only because of the link");
        fs::remove_dir_all(&d).unwrap();
    }

    /// An honest file that was cut off keeps gaining turns, so none is starved.
    #[test]
    fn a_slow_link_keeps_reaching_every_server() {
        for (names, whole) in [(&["a", "b", "c", "d"][..], 1), (&["a", "b", "c", "d", "e", "f", "g"], 2)] {
            let copied = copied_over("keeps", 16, names, whole, &[]);
            for part in copied.chunks(8) {
                assert!(names.iter().all(|n| part.concat().contains(n)), "{copied:?}");
            }
        }
    }

    /// Files that grow and come first by name hold up the rest once each, then go last.
    #[test]
    fn growing_files_hold_up_the_rest_once_each() {
        let two = copied_over("two", 6, &["g1", "g2", "x", "y", "z"], 9, &["g1", "g2"]);
        assert_eq!(two, ["", "", "xyz", "xyz", "xyz", "xyz"]);
        let three = copied_over("three", 6, &["g1", "g2", "g3", "x", "y", "z"], 9, &["g1", "g2", "g3"]);
        assert_eq!(three, ["", "", "", "xyz", "xyz", "xyz"]);
        // Nor do they starve anyone on a slow link.
        let slow = copied_over("twoslow", 14, &["g1", "g2", "x", "y", "z"], 1, &["g1", "g2"]);
        for name in ["x", "y", "z"] {
            assert!(slow.iter().filter(|c| *c == name).count() >= 2, "{name}: {slow:?}");
        }
    }

    /// Two files that take turns growing, on a fresh cache.
    #[test]
    fn files_that_take_turns_growing_hold_up_nobody_for_long() {
        let (d, _, _) = folders("turns");
        let honest: Vec<String> = (1..=10).map(|i| format!("s{i:02}")).collect();
        let names: Vec<&str> = ["a0", "a1"].into_iter().chain(honest.iter().map(String::as_str)).collect();
        let checks: Vec<_> = ["a0", "a1", "a0", "a1", "a0", "a1"].map(|g| check_over(&d, &names, 99, &[g])).into();
        assert_eq!(
            checks[0].1.warnings[0].detail(crate::side::Side::Servers),
            "fetch did not finish: 12 of 12 servers not copied"
        );
        let copied: Vec<String> = checks.iter().map(|(c, _)| c.concat()).collect();
        let all: Vec<bool> = copied.iter().map(|c| c.contains(&honest.concat())).collect();
        // Copied whole in check 4, a0 is in the usual order again, so check 5 is held up once.
        assert_eq!(all, [false, false, true, true, false, true], "{copied:?}");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_that_grew_is_back_in_order_after_one_whole_copy() {
        let (d, _, _) = folders("back");
        let copied = |growing: &[&str]| check_over(&d, &["a", "g", "z"], 9, growing);
        copied(&["g"]);
        let (names, fetched) = copied(&["g"]);
        assert_eq!(names, ["z", "a"]);
        assert_eq!(fetched.servers[1].unreadable.as_deref(), Some("file larger than 65536 bytes"));
        assert_eq!(copied(&[]).0, ["a", "z", "g"], "still last until it is copied whole");
        let (names, fetched) = copied(&[]);
        assert_eq!(names, ["a", "g", "z"]);
        assert!(fetched.servers.iter().all(|s| s.unreadable.is_none()));
        fs::remove_dir_all(&d).unwrap();
    }
}
