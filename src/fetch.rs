//! Fetching vitals files from the hub into a local cache (docs/PLAN.md, "Client").
//!
//! The cache mirrors the hub's folder: a file that parses replaces the cached
//! copy; one that does not leaves the last good copy in place and counts a
//! failure, so UNREADABLE needs two bad fetches in a row; a file the hub no
//! longer has is dropped. Modification times come from the hub (`scp -p`), so a
//! cached file's age is its age on the hub.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::clock;
use crate::cmd;
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::setup;
use crate::vitals::{key, ParseError, Vitals};

/// Folder of vitals files on the hub.
/// The vitals folder as the hub's `vitals` account sees it: the account is
/// chrooted to `/var/server-status`, so this is `/var/server-status/files`.
pub const REMOTE_DIR: &str = "/files";
const INCOMING: &str = ".incoming";
const BAD: &str = ".bad";
/// Per server: when its `machine_id` changed, to spot two machines writing one file.
const IDS: &str = ".ids";
/// A machine id seen again within this long after another one: DUPLICATE.
const DUPLICATE_WINDOW: i64 = 24 * 3600;
/// Changes kept per server.
const IDS_KEPT: usize = 10;
const SUFFIX: &str = ".vitals";
/// Bad fetches in a row before a server is UNREADABLE.
pub const UNREADABLE_AFTER: u32 = 2;

/// The client's settings, from `~/.config/stix/config`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub hub: String,
    pub user: String,
}

/// Where a client keeps its files.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub key: PathBuf,
    pub known_hosts: PathBuf,
    pub cache: PathBuf,
    pub log: PathBuf,
}

impl Paths {
    /// The standard locations under `home` (XDG state and cache folders when set).
    pub fn under(home: &Path, xdg_state: Option<PathBuf>, xdg_cache: Option<PathBuf>) -> Self {
        let conf = home.join(".config/stix");
        let state = xdg_state.unwrap_or_else(|| home.join(".local/state")).join("stix");
        let cache = xdg_cache.unwrap_or_else(|| home.join(".cache")).join("stix");
        Self {
            config: conf.join("config"),
            key: conf.join("id_ed25519"),
            known_hosts: conf.join("known_hosts"),
            cache,
            log: state.join("problems.log"),
        }
    }
}

/// One server as the client knows it after a fetch.
#[derive(Debug, Clone)]
pub struct Cached {
    /// The file's name without `.vitals`.
    pub name: String,
    /// The last good file, if there is one.
    pub vitals: Option<Vitals>,
    /// Age of the file the age is read from (the good copy, else the bad one).
    pub age: Duration,
    /// Why the newest files failed, once they have failed [`UNREADABLE_AFTER`] times.
    pub unreadable: Option<String>,
    /// Two machines write this server's file: their machine ids took turns lately.
    pub duplicate: Option<String>,
}

/// The result of one fetch.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub servers: Vec<Cached>,
    /// Why the hub could not be reached; `None` when the fetch worked.
    pub hub_error: Option<String>,
}

/// Parses `~/.config/stix/config` (`hub=`, optional `user=`).
///
/// # Errors
/// [`ErrorKind::BadInput`] for a missing or invalid hub, a bad user, or a stray line.
pub fn parse_config(text: &str) -> Result<Config> {
    let mut hub = None;
    let mut user = "vitals".to_string();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        match line.split_once('=') {
            Some(("hub", v)) => hub = Some(setup::validate_host(v)?.to_string()),
            Some(("user", v)) => user = setup::validate_user(v)?.to_string(),
            _ => return Err(Error::new(ErrorKind::BadInput, format!("unexpected line in config: {line:?}"))),
        }
    }
    let hub = hub.ok_or_else(|| Error::new(ErrorKind::BadInput, "config has no hub= line"))?;
    Ok(Config { hub, user })
}

/// Reads the config file.
///
/// # Errors
/// A missing file says to run `stix setup client`; a bad one says what is wrong.
pub fn load_config(paths: &Paths) -> Result<Config> {
    let text = fs::read_to_string(&paths.config).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            Error::new(ErrorKind::Io, format!("{} not found; run `stix setup client` first", paths.config.display()))
        } else {
            Error::from(e)
        }
    })?;
    parse_config(&text).ctx(|| paths.config.display().to_string())
}

/// Copies the hub's vitals files into the cache and reads them back.
///
/// # Errors
/// Only for local file problems; an unreachable hub is reported in
/// [`Fetched::hub_error`] with the last good cache.
pub fn refresh(cfg: &Config, paths: &Paths, now: SystemTime) -> Result<Fetched> {
    fs::create_dir_all(&paths.cache).ctx(|| format!("creating {}", paths.cache.display()))?;
    let incoming = paths.cache.join(INCOMING);
    if incoming.exists() {
        fs::remove_dir_all(&incoming).ctx(|| format!("clearing {}", incoming.display()))?;
    }
    fs::create_dir_all(&incoming).ctx(|| format!("creating {}", incoming.display()))?;

    let hub_error = match scp_from_hub(cfg, paths, &incoming)? {
        Pulled::Files | Pulled::Empty => {
            integrate(&incoming, &paths.cache)?;
            None
        }
        Pulled::Failed(why) => Some(why),
    };
    let _ = fs::remove_dir_all(&incoming);
    Ok(Fetched { servers: load_cache(&paths.cache, now)?, hub_error })
}

enum Pulled {
    Files,
    Empty,
    Failed(String),
}

fn scp_from_hub(cfg: &Config, paths: &Paths, incoming: &Path) -> Result<Pulled> {
    let src = format!("{}@{}:{REMOTE_DIR}/*{SUFFIX}", cfg.user, setup::scp_host(&cfg.hub));
    let key = paths.key.to_string_lossy();
    let kh = format!("UserKnownHostsFile={}", paths.known_hosts.display());
    let dest = incoming.to_string_lossy();
    let args = [
        "-p",
        "-i",
        &key,
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        &kh,
        &src,
        &dest,
    ];
    let r = match cmd::capture("scp", &args, None, cmd::NETWORK) {
        Ok(r) => r,
        Err(e) if e.kind() == ErrorKind::Timeout => return Ok(Pulled::Failed(e.to_string())),
        Err(e) => return Err(e),
    };
    Ok(if r.ok() {
        Pulled::Files
    } else if r.stderr.contains("No such file") {
        Pulled::Empty
    } else {
        Pulled::Failed(if r.stderr.trim().is_empty() {
            format!("scp exited with {}", r.status)
        } else {
            r.stderr_line()
        })
    })
}

/// Moves good files from `incoming` into `cache`, counts bad ones, and drops
/// cached servers the hub no longer has. Returns the names it saw.
///
/// # Errors
/// File-system failures only.
pub fn integrate(incoming: &Path, cache: &Path) -> Result<Vec<String>> {
    let bad_dir = cache.join(BAD);
    fs::create_dir_all(&bad_dir).ctx(|| format!("creating {}", bad_dir.display()))?;
    let mut seen = Vec::new();
    for name in vitals_names(incoming)? {
        let file = incoming.join(format!("{name}{SUFFIX}"));
        let parsed = read_vitals(&file);
        let counter = bad_dir.join(&name);
        match parsed {
            Ok(v) => {
                if let Some(id) = v.get(key::MACHINE_ID).filter(|id| valid_machine_id(id)) {
                    note_machine_id(cache, &name, id, clock::epoch(SystemTime::now()))?;
                }
                fs::rename(&file, cache.join(format!("{name}{SUFFIX}"))).ctx(|| format!("caching {name}"))?;
                let _ = fs::remove_file(&counter);
                let _ = fs::remove_file(bad_dir.join(format!("{name}{SUFFIX}")));
            }
            Err(why) => {
                let n = read_count(&counter) + 1;
                fs::write(&counter, format!("{n}\n{why}\n")).ctx(|| format!("writing {}", counter.display()))?;
                // Keep the bad file beside the counter for its age, in case no good copy exists.
                fs::rename(&file, bad_dir.join(format!("{name}{SUFFIX}"))).ctx(|| format!("keeping {name}"))?;
            }
        }
        seen.push(name);
    }
    for gone in vitals_names(cache)?.into_iter().filter(|n| !seen.contains(n)) {
        let _ = fs::remove_file(cache.join(IDS).join(&gone));
        let _ = fs::remove_file(cache.join(format!("{gone}{SUFFIX}")));
        let _ = fs::remove_file(bad_dir.join(&gone));
        let _ = fs::remove_file(bad_dir.join(format!("{gone}{SUFFIX}")));
    }
    for gone in vitals_names(&bad_dir)?.into_iter().filter(|n| !seen.contains(n)) {
        let _ = fs::remove_file(bad_dir.join(format!("{gone}{SUFFIX}")));
        let _ = fs::remove_file(bad_dir.join(&gone));
    }
    Ok(seen)
}

/// Every server in the cache, by name.
///
/// # Errors
/// File-system failures only.
pub fn load_cache(cache: &Path, now: SystemTime) -> Result<Vec<Cached>> {
    let bad_dir = cache.join(BAD);
    let mut names = vitals_names(cache)?;
    if bad_dir.is_dir() {
        names.extend(vitals_names(&bad_dir)?);
    }
    names.sort();
    names.dedup();
    let mut out = Vec::new();
    for name in names {
        let good = cache.join(format!("{name}{SUFFIX}"));
        let vitals = read_vitals(&good).ok();
        let age_from = if vitals.is_some() { good } else { bad_dir.join(format!("{name}{SUFFIX}")) };
        let age = age_of(&age_from, now);
        let (count, why) = read_bad(&bad_dir.join(&name));
        let unreadable = (count >= UNREADABLE_AFTER).then_some(why);
        if vitals.is_none() && unreadable.is_none() {
            continue; // one bad fetch and nothing good yet: wait for the next
        }
        let duplicate = duplicate_of(cache, &name, clock::epoch(now));
        out.push(Cached { name, vitals, age, unreadable, duplicate });
    }
    Ok(out)
}

/// A machine id as systemd writes it: 32 lowercase hex digits.
pub fn valid_machine_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Records `id` for `name` if it differs from the last one seen: one `<epoch> <id>`
/// line per change, the last [`IDS_KEPT`] kept.
///
/// # Errors
/// File-system failures.
pub fn note_machine_id(cache: &Path, name: &str, id: &str, now: i64) -> Result<()> {
    let dir = cache.join(IDS);
    fs::create_dir_all(&dir).ctx(|| format!("creating {}", dir.display()))?;
    let path = dir.join(name);
    let mut changes = read_ids(&path);
    if changes.last().is_some_and(|(_, last)| last == id) {
        return Ok(());
    }
    changes.push((now, id.to_string()));
    let skip = changes.len().saturating_sub(IDS_KEPT);
    let text: String = changes.iter().skip(skip).map(|(t, i)| format!("{t} {i}\n")).collect();
    fs::write(&path, text).ctx(|| format!("writing {}", path.display()))
}

fn read_ids(path: &Path) -> Vec<(i64, String)> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (t, id) = l.split_once(' ')?;
            valid_machine_id(id).then(|| Some((t.parse().ok()?, id.to_string())))?
        })
        .collect()
}

/// DUPLICATE when a machine id came back after another one, the last time within
/// [`DUPLICATE_WINDOW`]: two machines take turns writing the file. One change alone
/// is a reinstall, not a duplicate.
pub fn duplicate_of(cache: &Path, name: &str, now: i64) -> Option<String> {
    let changes = read_ids(&cache.join(IDS).join(name));
    let back = changes
        .iter()
        .enumerate()
        .any(|(j, (t, id))| now - t <= DUPLICATE_WINDOW && changes[..j].iter().any(|(_, old)| old == id));
    if !back {
        return None;
    }
    let mut ids: Vec<&str> = Vec::new();
    for (_, id) in changes.iter().rev() {
        if !ids.contains(&id.as_str()) {
            ids.push(id);
        }
    }
    let short: Vec<&str> = ids.iter().take(2).map(|i| &i[..8]).collect();
    Some(format!("two machines report as {name} (machine ids {}…)", short.join("…, ")))
}

/// `.vitals` files directly in `dir` with safe names, without the suffix, sorted.
fn vitals_names(dir: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(Error::from(e)).ctx(|| format!("reading {}", dir.display())),
    };
    for entry in entries.filter_map(std::result::Result::ok) {
        let file = entry.file_name().to_string_lossy().into_owned();
        if let Some(name) = file.strip_suffix(SUFFIX).filter(|n| safe_name(n)) {
            if entry.file_type().is_ok_and(|t| t.is_file()) {
                out.push(name.to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Server names: `[A-Za-z0-9._-]`, 1–64 characters, not starting with `.` or `-`.
pub fn safe_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 64
        && !n.starts_with('.')
        && !n.starts_with('-')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn read_vitals(path: &Path) -> std::result::Result<Vitals, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > crate::vitals::MAX_FILE as u64 {
        return Err(ParseError::TooLarge.to_string());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    Vitals::parse(&String::from_utf8_lossy(&bytes)).map_err(|e| e.to_string())
}

fn read_count(counter: &Path) -> u32 {
    read_bad(counter).0
}

fn read_bad(counter: &Path) -> (u32, String) {
    let text = fs::read_to_string(counter).unwrap_or_default();
    let mut lines = text.lines();
    // A counter file exists only after a bad fetch, so an unreadable one counts as 1 (audit L3).
    let n = lines.next().and_then(|l| l.parse().ok()).unwrap_or(if text.is_empty() { 0 } else { 1 });
    (n, lines.next().unwrap_or_default().to_string())
}

fn age_of(path: &Path, now: SystemTime) -> Duration {
    fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn healthy() -> String {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/healthy-resolute.vitals");
        fs::read_to_string(p).unwrap()
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("stix-fetch-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join(INCOMING)).unwrap();
        d
    }

    fn drop_file(dir: &Path, name: &str, text: &str, age: Duration) {
        let p = dir.join(format!("{name}{SUFFIX}"));
        fs::write(&p, text).unwrap();
        File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() - age).unwrap();
    }

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn config_parsing() {
        assert_eq!(
            parse_config("hub=10.77.0.1\nuser=vitals\n").unwrap(),
            Config { hub: "10.77.0.1".into(), user: "vitals".into() }
        );
        assert_eq!(parse_config("# c\nhub=hub.lan\n").unwrap().user, "vitals");
        assert!(parse_config("user=vitals\n").is_err());
        assert!(parse_config("hub=-oProxyCommand=x\n").is_err());
        assert!(parse_config("hub=a\nrm -rf /\n").is_err());
    }

    #[test]
    fn paths_follow_xdg() {
        let p = Paths::under(Path::new("/home/u"), None, None);
        assert_eq!(p.log, PathBuf::from("/home/u/.local/state/stix/problems.log"));
        assert_eq!(p.cache, PathBuf::from("/home/u/.cache/stix"));
        let x = Paths::under(Path::new("/home/u"), Some("/s".into()), Some("/c".into()));
        assert_eq!(x.log, PathBuf::from("/s/stix/problems.log"));
        assert_eq!(x.cache, PathBuf::from("/c/stix"));
    }

    #[test]
    fn good_files_are_cached_with_hub_age() {
        let d = tmp("good");
        drop_file(&d.join(INCOMING), "a", &healthy(), 3 * MIN);
        assert_eq!(integrate(&d.join(INCOMING), &d).unwrap(), vec!["a".to_string()]);
        let s = load_cache(&d, SystemTime::now()).unwrap();
        assert_eq!(s.len(), 1);
        assert!(s[0].vitals.is_some() && s[0].unreadable.is_none());
        assert!(s[0].age >= 3 * MIN && s[0].age < 4 * MIN);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn one_bad_fetch_keeps_the_good_copy_two_make_it_unreadable() {
        let d = tmp("bad");
        let inc = d.join(INCOMING);
        drop_file(&inc, "a", &healthy(), MIN);
        integrate(&inc, &d).unwrap();
        let truncated = healthy().replace("end=1\n", "");
        drop_file(&inc, "a", &truncated, Duration::ZERO);
        integrate(&inc, &d).unwrap();
        let s = load_cache(&d, SystemTime::now()).unwrap();
        assert!(s[0].vitals.is_some(), "good copy kept");
        assert!(s[0].unreadable.is_none(), "one bad fetch is not enough");
        drop_file(&inc, "a", &truncated, Duration::ZERO);
        integrate(&inc, &d).unwrap();
        let s = load_cache(&d, SystemTime::now()).unwrap();
        assert!(s[0].vitals.is_some());
        assert_eq!(s[0].unreadable.as_deref(), Some("last line is not end=1 (incomplete upload)"));
        drop_file(&inc, "a", &healthy(), Duration::ZERO);
        integrate(&inc, &d).unwrap();
        assert!(load_cache(&d, SystemTime::now()).unwrap()[0].unreadable.is_none(), "a good file clears it");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_new_server_with_only_bad_files() {
        let d = tmp("newbad");
        let inc = d.join(INCOMING);
        drop_file(&inc, "b", "garbage", MIN);
        integrate(&inc, &d).unwrap();
        assert!(load_cache(&d, SystemTime::now()).unwrap().is_empty(), "first bad fetch waits");
        drop_file(&inc, "b", "garbage", MIN);
        integrate(&inc, &d).unwrap();
        let s = load_cache(&d, SystemTime::now()).unwrap();
        assert_eq!(s.len(), 1);
        assert!(s[0].vitals.is_none() && s[0].unreadable.is_some());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn servers_gone_from_the_hub_are_dropped() {
        let d = tmp("gone");
        let inc = d.join(INCOMING);
        drop_file(&inc, "a", &healthy(), MIN);
        drop_file(&inc, "b", &healthy(), MIN);
        integrate(&inc, &d).unwrap();
        drop_file(&inc, "a", &healthy(), MIN);
        integrate(&inc, &d).unwrap();
        let names: Vec<_> = load_cache(&d, SystemTime::now()).unwrap().into_iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["a".to_string()]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn unsafe_names_are_ignored() {
        for bad in ["", ".hidden", "-x", "a b", "a/b", "a;b"] {
            assert!(!safe_name(bad), "{bad}");
        }
        assert!(safe_name("sillyserver1") && safe_name("dl385.lan"));
        let d = tmp("names");
        drop_file(&d.join(INCOMING), ".sneaky", &healthy(), MIN);
        assert!(integrate(&d.join(INCOMING), &d).unwrap().is_empty());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn machine_ids_flag_two_machines_not_a_reinstall() {
        let d = std::env::temp_dir().join(format!("stix-ids-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let a = "0123456789abcdef0123456789abcdef";
        let b = "fedcba9876543210fedcba9876543210";
        let t = 1_797_600_000;
        note_machine_id(&d, "gw02", a, t).unwrap();
        note_machine_id(&d, "gw02", a, t + 600).unwrap();
        assert_eq!(duplicate_of(&d, "gw02", t + 600), None, "one id");
        note_machine_id(&d, "gw02", b, t + 1200).unwrap();
        assert_eq!(duplicate_of(&d, "gw02", t + 1200), None, "a reinstall changes the id once");
        note_machine_id(&d, "gw02", a, t + 1800).unwrap();
        assert_eq!(
            duplicate_of(&d, "gw02", t + 1800).as_deref(),
            Some("two machines report as gw02 (machine ids 01234567…, fedcba98…)")
        );
        assert_eq!(duplicate_of(&d, "gw02", t + 1800 + 25 * 3600), None, "clears a day after the last turn");
        assert_eq!(fs::read_to_string(d.join(IDS).join("gw02")).unwrap().lines().count(), 3);
        assert!(!valid_machine_id("0123"));
        assert!(!valid_machine_id("0123456789ABCDEF0123456789ABCDEF"));
        fs::remove_dir_all(&d).unwrap();
    }
}
