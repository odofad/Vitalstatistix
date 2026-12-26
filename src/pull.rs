//! Copying the vitals files from the hub: two `sftp` sessions into a download folder
//! (docs/PLAN.md, "Client"). What arrives is judged and cached by `fetch`.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use crate::cmd;
use crate::error::{Ctx, ErrorKind, Result};
use crate::fetch::{read_vitals, remove_if_there, ssh_options, Config, HubError, Paths, REMOTE_DIR, SUFFIX};
use crate::listing::Plan;
use crate::setup;

/// What one fetch from the hub gave.
pub enum Pulled {
    /// The hub's folder was listed; the files that could be copied are in the download
    /// folder. `hub_now` is the hub's clock, from the probe. `unfinished`: the time limit
    /// passed before every file was copied.
    Listed { plan: Plan, hub_now: Option<SystemTime>, unfinished: bool },
    /// No connection, refused login, or the folder can't be read.
    Failed(HubError),
}

/// Two `sftp` sessions within one [`cmd::NETWORK`] limit, so a file's size is known before
/// it is copied: any key holder can make a file of any size.
/// 1. list the folder with sizes, write the clock probe and read its time back (the hub's clock);
/// 2. copy, by name, only the files [`Plan`] wants.
///
/// Decided by sftp's exit code and by what arrived, never by its message text (audit A-M1,
/// A-S2, A-M2):
/// - 255: no connection or no login: the hub is unreachable;
/// - 1: connected, but the folder can't be listed (missing, unreadable);
/// - 0: listed. A listed file that didn't arrive is a bad fetch for that server only.
///
/// # Errors
/// Local file problems, or sftp not installed; a hub that can't be read is [`Pulled::Failed`].
pub fn pull(cfg: &Config, paths: &Paths, incoming: &Path) -> Result<Pulled> {
    let target = format!("{}@{}", cfg.user, setup::scp_host(&cfg.hub));
    let batch_file = incoming.join(".batch");
    let sftp = |batch: &str, limit: Duration| {
        fs::write(&batch_file, batch).ctx(|| format!("writing {}", batch_file.display()))?;
        // No -q: it would also hide ssh's own reason for a failed connection.
        let mut args: Vec<String> = vec!["-b".into(), batch_file.to_string_lossy().into_owned()];
        args.extend(ssh_options(&paths.key, &paths.known_hosts));
        args.push(target.clone());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        cmd::capture("sftp", &args, None, limit)
    };
    pull_with(sftp, REMOTE_DIR, incoming, cmd::NETWORK)
}

/// [`pull`] with the way to run one sftp batch given, so it is tested without a hub.
fn pull_with(
    sftp: impl Fn(&str, Duration) -> Result<cmd::Ran>,
    dir: &str,
    incoming: &Path,
    limit: Duration,
) -> Result<Pulled> {
    let start = Instant::now();
    let probe_src = incoming.join(".probe");
    fs::write(&probe_src, "").ctx(|| format!("writing {}", probe_src.display()))?;
    let probe_back = incoming.join(".clock");
    let probe = format!("{dir}/.clock-{}", probe_name());
    let q = |p: &Path| format!("\"{}\"", p.display());
    let batch = format!(
        "ls -ln {dir}\n-put {src} {probe}\n-get -p {probe} {back}\n",
        src = q(&probe_src),
        back = q(&probe_back)
    );
    let r = match sftp(&batch, limit) {
        Ok(r) => r,
        Err(e) if e.kind() == ErrorKind::Timeout => return Ok(Pulled::Failed(HubError::Unreachable(e.to_string()))),
        Err(e) => return Err(e),
    };
    if let Some(why) = failure(&r) {
        return Ok(Pulled::Failed(why));
    }
    let hub_now = fs::metadata(&probe_back).and_then(|m| m.modified()).ok();
    let plan = Plan::new(&r.stdout, dir, r.stdout_cut);

    let batch: String = plan
        .wanted()
        .map(|n| format!("-get -p {dir}/{n}{SUFFIX} {}\n", q(&incoming.join(format!("{n}{SUFFIX}")))))
        .collect();
    let mut unfinished = false;
    if !batch.is_empty() {
        let copying_from = SystemTime::now();
        match sftp(&batch, limit.saturating_sub(start.elapsed())) {
            Ok(r) => {
                if let Some(why) = failure(&r) {
                    return Ok(Pulled::Failed(why));
                }
            }
            Err(e) if e.kind() == ErrorKind::Timeout => {
                unfinished = true;
                drop_half_copied(&plan, incoming, copying_from)?;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(Pulled::Listed { plan, hub_now, unfinished })
}

/// Why an sftp run got nothing, by its exit code; `None` when it worked.
fn failure(r: &cmd::Ran) -> Option<HubError> {
    if r.ok() {
        return None;
    }
    let why = if r.stderr.trim().is_empty() { format!("sftp exited with {}", r.status) } else { r.stderr_line() };
    Some(if r.status.code() == Some(255) { HubError::Unreachable(why) } else { HubError::FolderUnreadable(why) })
}

/// Removes the file sftp was copying when the time limit stopped it: the last one to
/// arrive, if it isn't whole or doesn't have the hub's time yet. sftp sets the time after
/// the last byte, so until then an old file would look fresh.
fn drop_half_copied(plan: &Plan, incoming: &Path, copying_from: SystemTime) -> Result<()> {
    let arrived = |n: &str| Some(incoming.join(format!("{n}{SUFFIX}"))).filter(|p| p.exists());
    let Some(last) = plan.wanted().filter_map(arrived).last() else { return Ok(()) };
    let modified = fs::metadata(&last).and_then(|m| m.modified()).ctx(|| format!("reading {}", last.display()))?;
    if modified >= copying_from || read_vitals(&last).is_err() {
        remove_if_there(&last)?;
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
    use std::cell::RefCell;
    use std::path::PathBuf;

    const SFTP_SERVER: &str = "/usr/lib/openssh/sftp-server";
    const LIMIT: Duration = Duration::from_secs(20);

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

    /// The real sftp client talking to a local sftp-server: no network, no login.
    fn local_sftp(d: &Path, batch: &str, limit: Duration) -> Result<cmd::Ran> {
        let file = d.join("batch");
        fs::write(&file, batch).unwrap();
        cmd::capture("sftp", &["-D", SFTP_SERVER, "-b", &file.to_string_lossy()], None, limit)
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
        if !Path::new(SFTP_SERVER).exists() {
            return; // openssh-sftp-server is not a build dependency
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
        let p = pull_with(|b, l| local_sftp(&d, b, l), &dir, &inc, LIMIT).unwrap();
        let Pulled::Listed { plan, hub_now, unfinished } = p else { panic!("listed") };
        assert!(hub_now.is_some() && !unfinished);
        assert_eq!(vitals_in(&inc), ["good.vitals"]);
        let listed: Vec<_> = plan.take.iter().map(|e| (e.name.as_str(), e.refused.as_deref())).collect();
        assert_eq!(
            listed,
            [
                ("dir", Some("the hub's copy is not a regular file")),
                ("good", None),
                ("huge", Some("file larger than 65536 bytes")),
            ]
        );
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
        let sftp = |batch: &str, limit: Duration| {
            batches.borrow_mut().push((batch.to_string(), limit));
            if batches.borrow().len() == 1 {
                return Ok(ran(0, &listing(&["a", "b", "c"])));
            }
            fs::write(inc.join("a.vitals"), healthy()).unwrap();
            fs::File::options().write(true).open(inc.join("a.vitals")).unwrap().set_modified(old).unwrap();
            fs::write(inc.join("b.vitals"), &healthy()[..200]).unwrap();
            Err(Error::new(ErrorKind::Timeout, "sftp did not finish within 90 s"))
        };
        let p = pull_with(sftp, "/files", &inc, LIMIT).unwrap();
        assert!(matches!(p, Pulled::Listed { unfinished: true, .. }), "not an unreachable hub");
        assert_eq!(vitals_in(&inc), ["a.vitals"], "the half-copied file is gone");
        let batches = batches.into_inner();
        assert!(!batches[1].0.contains('*') && batches[1].0.lines().count() == 3, "{}", batches[1].0);
        assert!(batches[1].1 < LIMIT, "both runs share one limit");
        fs::remove_dir_all(&d).unwrap();
    }

    /// All bytes copied but stopped before sftp set the hub's time: it would look fresh.
    #[test]
    fn a_whole_file_without_the_hubs_time_is_not_used() {
        let (d, _, inc) = folders("notime");
        let sftp = |batch: &str, _| {
            if batch.starts_with("ls") {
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
        pull_with(sftp, "/files", &inc, LIMIT).unwrap();
        assert!(vitals_in(&inc).is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn exit_codes_keep_their_meaning_in_both_runs() {
        let (d, _, inc) = folders("codes");
        for failing_run in ["ls", "-get"] {
            for (code, unreachable) in [(255, true), (1, false)] {
                let sftp = |batch: &str, _| {
                    Ok(if batch.starts_with(failing_run) { ran(code, "") } else { ran(0, &listing(&["a"])) })
                };
                let Pulled::Failed(why) = pull_with(sftp, "/files", &inc, LIMIT).unwrap() else { panic!("failed") };
                assert_eq!(matches!(why, HubError::Unreachable(_)), unreachable, "{failing_run} {code}");
            }
        }
        let late = |_: &str, _| Err(Error::new(ErrorKind::Timeout, "late"));
        let p = pull_with(late, "/files", &inc, LIMIT).unwrap();
        assert!(matches!(p, Pulled::Failed(HubError::Unreachable(_))), "the listing itself ran out of time");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_empty_hub_needs_one_run() {
        let (d, _, inc) = folders("empty");
        let runs = RefCell::new(0);
        let sftp = |_: &str, _| {
            *runs.borrow_mut() += 1;
            Ok(ran(0, "sftp> ls -ln /files\n"))
        };
        assert!(matches!(pull_with(sftp, "/files", &inc, LIMIT).unwrap(), Pulled::Listed { unfinished: false, .. }));
        assert_eq!(runs.into_inner(), 1);
        fs::remove_dir_all(&d).unwrap();
    }
}
