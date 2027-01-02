//! Fetching vitals files from the hub into a local cache (docs/PLAN.md, "Client").
//!
//! The cache mirrors the hub's folder: a file that parses replaces the cached
//! copy; one that does not leaves the last good copy in place and counts a
//! failure, so UNREADABLE needs two bad fetches in a row; a file the hub no
//! longer has is dropped. One `sftp` session lists the folder with sizes and reads the
//! hub's clock; a second one copies only the files that are small enough, by name, with
//! the hub's modification times (`get -p`), so a cached file's age is its age on the hub.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::clock::{self, HubTime};
use crate::cmd;
use crate::config::{self, quoted, Found, Purpose};
use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::future;
use crate::listing::{Known, Past, Plan, Turn};
use crate::paused;
use crate::private::{self, shown};
use crate::pull::{pull, Pulled};
use crate::setup;
use crate::side::Side;
use crate::status;
use crate::vitals::{key, ParseError, Vitals, MAX_FILE};
use crate::waits;

/// Folder of vitals files on the hub.
/// The vitals folder as the hub's `vitals` account sees it: the account is
/// chrooted to `/var/server-status`, so this is `/var/server-status/files`.
pub const REMOTE_DIR: &str = "/files";
/// How the names of the download folders begin.
const INCOMING: &str = ".incoming";
const BAD: &str = ".bad";
/// A server's bad-fetch counter in `.bad/`: `<name>.count`, beside its bad copy
/// `<name>.vitals`, so no name's counter is another name's copy.
const COUNT: &str = ".count";
/// Per server: when its `machine_id` changed, to spot two machines writing one file.
const IDS: &str = ".ids";
/// A machine id seen again within this long after another one: DUPLICATE.
const DUPLICATE_WINDOW: i64 = 24 * 3600;
/// Changes kept per server.
const IDS_KEPT: usize = 10;
pub const SUFFIX: &str = ".vitals";
/// The most servers one fetch takes in; a warning says how many were left out.
pub const MAX_SERVERS: usize = 500;
/// Bad fetches in a row before a server is UNREADABLE.
pub const UNREADABLE_AFTER: u32 = 2;

/// The client's settings, from `~/.config/stix/config`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub hub: String,
    pub user: String,
    /// The servers that should have a file on the hub (`expect=` lines); MISSING when not.
    pub expect: BTreeSet<String>,
    /// The same for the desktops (`desktop_user=`, `expect_desktop=`), where one without a file is no
    /// problem. Only with an account for them; without it the client asks for no desktops.
    pub desktops: Option<Box<Config>>,
}

/// The config key of a server that should be there.
pub const EXPECT: &str = "expect";
/// And of a desktop.
const EXPECT_DESKTOP: &str = "expect_desktop";

/// Where a client keeps its files.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub key: PathBuf,
    pub known_hosts: PathBuf,
    pub cache: PathBuf,
    pub log: PathBuf,
    /// Whose copies are in `cache`.
    pub side: Side,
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
            side: Side::Servers,
        }
    }

    /// The same for the desktops: the copies, and all that is noted about them, have a folder of their
    /// own in the cache. The lock and the log are the servers' too.
    pub fn of_desktops(&self) -> Self {
        Self { cache: self.cache.join(Side::Desktops.in_cache()), side: Side::Desktops, ..self.clone() }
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
    /// How far that file is dated ahead of the hub's clock, or of this client's when the hub's
    /// is unknown; zero when it isn't.
    pub ahead: Duration,
    /// Set while that file is one that was dated in the future when this client first saw it.
    pub future: Option<status::Future>,
    /// Why the newest files failed, once they have failed [`UNREADABLE_AFTER`] times.
    pub unreadable: Option<String>,
    /// With `unreadable`: how many seconds ago the newest of those files was written, by the hub's
    /// clock; below zero when it is dated ahead. `None` where stix has no copy of it.
    pub broken_ago: Option<i64>,
    /// When the newest file arrived, by the hub's clock in epoch seconds, whether or not it was copied or can be
    /// read; `None` when that isn't known.
    pub newest: Option<i64>,
    /// Whether that was asked in this fetch. Else it is what an earlier one knew.
    pub newest_asked: bool,
    /// Two machines write this server's file: their machine ids took turns lately.
    pub duplicate: Option<String>,
    /// Not copied by this fetch (see [`Plan::is_passed_over`]), so that its copy is old for that
    /// reason alone, or [`copy_blocked`]: it is not judged and keeps the state and problems shown last time. Not set
    /// once that has gone on for long (see [`waits::note`]).
    pub left_out: bool,
}

/// Why a fetch got nothing from the hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubError {
    /// No connection, or no login (sftp's exit 255, or the time limit).
    Unreachable(String),
    /// Connected, but the folder can't be listed (missing or unreadable).
    FolderUnreadable(String),
}

impl HubError {
    /// The reason as the tool gave it.
    pub fn reason(&self) -> &str {
        match self {
            Self::Unreachable(r) | Self::FolderUnreadable(r) => r,
        }
    }

    /// Whether there was no way to the hub, as before the network is up: not when the hub, or what this
    /// computer knows of it, refused the login. What isn't known is no such case.
    pub fn is_no_way(&self) -> bool {
        const NO_WAY: [&str; 7] = [
            "connect to host",
            "Could not resolve hostname",
            "timed out",
            "did not finish within",
            "banner exchange",
            "Connection reset",
            "Broken pipe",
        ];
        const REFUSED: [&str; 4] = [
            "Permission denied",
            "Host key verification failed",
            "IDENTIFICATION HAS CHANGED",
            "authentication failures",
        ];
        let Self::Unreachable(why) = self else { return false };
        let says = |words: &[&str]| words.iter().any(|w| why.contains(w));
        says(&NO_WAY) && !says(&REFUSED)
    }

    /// The HUB problem's detail.
    pub fn detail(&self) -> String {
        match self {
            Self::Unreachable(r) => format!("unreachable: {r}"),
            Self::FolderUnreadable(r) => format!("reachable, but its {REMOTE_DIR} folder can't be read: {r}"),
        }
    }
}

/// Something about a fetch that worked, or worked in part, worth a HUB line of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// More files than [`MAX_SERVERS`]; this many were left out.
    LeftOut(usize),
    /// The folder's listing was too long to read whole.
    ListingCut,
    /// The time limit passed before every file was copied: `missing` of the `of` this check
    /// was to copy didn't come, whatever the reason.
    Unfinished { missing: usize, of: usize },
    /// The hub's list of paused servers didn't come, or this many of its lines don't count.
    Paused(Option<usize>),
    /// This client's probe file could not be written or read back.
    ClockUnknown,
    /// The cache's record of this name can't be kept, because a folder is in its place.
    NoTimes(&'static str),
    /// The same for `record`, one of `server`'s own, and for `more` others.
    NoRecord { server: String, record: String, more: usize },
}

impl Warning {
    /// The HUB problem's subject: each warning is a problem of its own in the log.
    pub fn subject(&self) -> &'static str {
        match self {
            Self::LeftOut(_) => "files",
            Self::ListingCut => "listing",
            Self::Unfinished { .. } => "fetch",
            Self::ClockUnknown => "clock",
            Self::Paused(_) => "paused",
            Self::NoTimes(_) => "times",
            Self::NoRecord { .. } => "records",
        }
    }

    /// The HUB problem's detail, for a fetch of these machines.
    pub fn detail(&self, side: Side) -> String {
        let (machine, cache) = (side.machine(), side.in_cache());
        match self {
            Self::LeftOut(n) => format!("{n} not copied (over {MAX_SERVERS} files; {machine}s already known go first)"),
            Self::ListingCut if side == Side::Desktops => {
                "too many files in the desktops' folder to list them all".to_string()
            }
            Self::ListingCut => "too many files in the folder to list them all".to_string(),
            Self::Unfinished { missing, of } => {
                let s = if *of == 1 { "" } else { "s" };
                format!("fetch did not finish: {missing} of {of} {machine}{s} not copied")
            }
            Self::ClockUnknown if side == Side::Desktops => {
                "its clock can't be read in the desktops' folder; their ages use this computer's clock".to_string()
            }
            Self::ClockUnknown => "its clock can't be read; ages use this computer's clock".to_string(),
            Self::Paused(None) => {
                "its list of paused servers can't be read, so none counts as paused; see `sudo stix hub paused` there"
                    .to_string()
            }
            Self::Paused(Some(n)) => {
                let (lines, count) = if *n == 1 { ("line", "counts") } else { ("lines", "count") };
                format!("{n} {lines} of its list of paused servers no longer {count}; see `sudo stix hub paused` there")
            }
            Self::NoTimes(name) => {
                format!(
                    "old reports may look new: {cache}{name} in this computer's stix cache is a folder; move it away"
                )
            }
            Self::NoRecord { server, record, more } => {
                let others = if *more > 0 { format!(" (and {more} more)") } else { String::new() };
                format!(
                    "problems of {server} may not show: {cache}{record} in this computer's stix cache is a folder; \
                     move it away{others}"
                )
            }
        }
    }
}

/// The result of one fetch.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub servers: Vec<Cached>,
    /// Why the hub's folder could not be read; `None` when the fetch worked.
    pub hub_error: Option<HubError>,
    /// The hub's clock minus this client's, in seconds, from the probe; `None` when unknown.
    pub clock_offset: Option<i64>,
    /// "Now" by the hub's clock (the client's when the offset is unknown): ages use it.
    pub hub_now: HubTime,
    /// The servers that have a file on the hub, by its listing; `None` when it wasn't read.
    pub listed: Option<BTreeSet<String>>,
    /// The servers that are paused on the hub, and since when by the hub's clock; those of the last fetch
    /// that worked.
    pub paused: paused::List,
    /// What the fetch had to leave out, when it worked.
    pub warnings: Vec<Warning>,
}

/// Parses `~/.config/stix/config` (`hub=`, and optional `user=`, `expect=`, `desktop_user=` and
/// `expect_desktop=`).
///
/// # Errors
/// [`ErrorKind::BadInput`] for a missing or invalid hub, a bad user, or a stray line.
pub fn parse_config(text: &str) -> Result<Config> {
    let mut hub = None;
    let mut user = "vitals".to_string();
    let (mut expect, mut expect_desktops) = (BTreeSet::new(), BTreeSet::new());
    let mut desktop_user = None;
    config_lines(text, |_, line| {
        match line {
            ConfigLine::Hub(v) => hub = Some(setup::validate_host(v)?.to_string()),
            ConfigLine::User(v) => user = setup::validate_user(v)?.to_string(),
            ConfigLine::Expect(name) => _ = expect.insert(name.to_string()),
            ConfigLine::DesktopUser(v) => desktop_user = Some(setup::validate_user(v)?.to_string()),
            ConfigLine::ExpectDesktop(name) => _ = expect_desktops.insert(name.to_string()),
            ConfigLine::Comment => {}
        }
        Ok(())
    })?;
    let hub = hub.ok_or_else(|| Error::new(ErrorKind::BadInput, "config has no hub= line"))?;
    let of_desktops = |user| Box::new(Config { hub: hub.clone(), user, expect: expect_desktops, desktops: None });
    let desktops = desktop_user.map(of_desktops);
    Ok(Config { hub, user, expect, desktops })
}

/// One line of the config; an address or a user not checked yet.
pub enum ConfigLine<'a> {
    Hub(&'a str),
    User(&'a str),
    Expect(&'a str),
    /// The hub's account for the desktops.
    DesktopUser(&'a str),
    ExpectDesktop(&'a str),
    Comment,
}

/// Hands each line of a config that isn't blank to `take`, without the spaces around it, and as
/// what it is. Setup and the checks read a config through this, so that they agree about it.
///
/// # Errors
/// A line that is none of these, or an error of `take`; both with the line's number.
pub fn config_lines<'a>(text: &'a str, mut take: impl FnMut(&'a str, ConfigLine<'a>) -> Result<()>) -> Result<()> {
    for (n, line) in text.lines().map(str::trim).enumerate().filter(|(_, l)| !l.is_empty()) {
        let known = match line.split_once('=') {
            _ if line.starts_with('#') => Ok(ConfigLine::Comment),
            Some(("hub", v)) => Ok(ConfigLine::Hub(v)),
            Some(("user", v)) => Ok(ConfigLine::User(v)),
            Some(("desktop_user", v)) => Ok(ConfigLine::DesktopUser(v)),
            Some((key, v)) if key.trim() == EXPECT => expected(EXPECT, key, v).map(ConfigLine::Expect),
            Some((key, v)) if key.trim() == EXPECT_DESKTOP => {
                expected(EXPECT_DESKTOP, key, v).map(ConfigLine::ExpectDesktop)
            }
            _ => Err(Error::new(ErrorKind::BadInput, format!("unexpected line in config: {}", quoted(line)))),
        };
        known.and_then(|k| take(line, k)).ctx(|| format!("line {}", n + 1))?;
    }
    Ok(())
}

/// The name in an `expect=NAME` or `expect_desktop=NAME` line (`wanted`), given both sides of the `=`.
///
/// # Errors
/// It can't be a machine's name, or there are spaces before the `=`.
fn expected<'a>(wanted: &str, key: &str, name: &'a str) -> Result<&'a str> {
    let bad = |why: String| Err(Error::new(ErrorKind::BadInput, why));
    if key != wanted {
        return bad(format!("write {wanted}=NAME without spaces"));
    }
    match name.strip_suffix(SUFFIX) {
        Some(short) if safe_name(short) => {
            bad(format!("{} after {wanted}=: leave out the ending {SUFFIX}", quoted(name)))
        }
        _ if safe_name(name) => Ok(name),
        _ => {
            let machine = if wanted == EXPECT { "server" } else { "desktop" };
            bad(format!("{} after {wanted}= is not a {machine} name", quoted(name)))
        }
    }
}

/// Reads the config file.
///
/// # Errors
/// A missing file says to run `stix setup client`; a bad one says what is wrong.
pub fn load_config(paths: &Paths) -> Result<Config> {
    let path = shown(&paths.config);
    let not_yet = |what: &str| Err(Error::new(ErrorKind::Io, format!("{path} {what}")));
    match config::look(&paths.config, Purpose::Read)? {
        Found::File(_, text) => parse_config(&text).ctx(|| path),
        Found::Nothing => not_yet("not found; run `stix setup client` first"),
        Found::EmptyFolder => not_yet("is an empty folder; `stix setup client` puts it right"),
    }
}

/// Copies the hub's vitals files into the cache and reads them back.
///
/// The caller holds [`lock`] for the whole check, so two checks (the dashboard and a
/// cron `stix status`) never share the download folder.
///
/// # Errors
/// Only for local file problems; an unreachable hub is reported in
/// [`Fetched::hub_error`] with the last good cache. The copying ends within the limits; before it,
/// `copies_read` is told that the copies in the cache are read.
pub fn refresh(cfg: &Config, paths: &Paths, now: SystemTime, time: Time, copies_read: &dyn Fn()) -> Result<Fetched> {
    private::dir(&paths.cache)?;
    let incoming = download_folder(&paths.cache)?;
    let known = known_servers(&paths.cache)?;
    copies_read();
    let taken = pull_in(time, cfg, paths, &incoming, &known).and_then(|p| take_in(p, paths, &incoming, now));
    // Whatever happened, nothing downloaded stays behind.
    let cleared = clear_folder(&incoming);
    let fetched = taken?;
    cleared?;
    Ok(fetched)
}

/// The limits of the copying, or why the hub isn't to be asked at all.
pub type Time = std::result::Result<Limits, HubError>;

fn pull_in(time: Time, cfg: &Config, paths: &Paths, incoming: &Path, known: &Known) -> Result<Pulled> {
    match time {
        Ok(limits) => pull(cfg, paths, incoming, &limits, known),
        Err(why) => Ok(Pulled::Failed(why)),
    }
}

/// A machine's newest file that can be read.
#[derive(Debug, Clone)]
pub struct Report {
    pub side: Side,
    pub name: String,
    pub vitals: Vitals,
    /// When it was sent, by this client's clock, in epoch seconds.
    pub sent: i64,
}

/// The newest reports, for a command that only shows something of them: no check. It copies like
/// [`refresh`], under the same locks and limits, but leaves the cache and all its records as they
/// are, so nothing here counts for UNREADABLE, the order of copying or any other rule of a check. A
/// file that didn't come or can't be read is taken from the cache; so are all with the hub
/// unreachable, and then the reason comes too.
///
/// # Errors
/// Local file problems, or another stix that hangs. Those about the desktops' copies only say why
/// there are none of them.
pub fn reports(cfg: &Config, paths: &Paths, limits: &Limits) -> Result<Reports> {
    let servers = lock(paths, limits, &|_| ())?;
    let (mut reports, hub_error) = reports_of(cfg, paths, Ok(*limits))?;
    drop(servers);
    let desktops = cfg.desktops.as_deref().map(|own| {
        let (paths, limits) = (paths.of_desktops(), limits.of_desktops());
        let _lock = lock(&paths, &limits, &|_| ())?;
        reports_of(own, &paths, limits.after(hub_error.as_ref()))
    });
    let desktops_error = match desktops {
        None => None,
        Some(Ok((more, why))) => {
            reports.extend(more);
            why.map(|why| why.reason().to_string())
        }
        Some(Err(e)) => Some(e.to_string()),
    };
    Ok(Reports { reports, hub_error, desktops_error })
}

/// What [`reports`] gives: the servers' first, then the desktops'.
pub struct Reports {
    pub reports: Vec<Report>,
    /// Why nothing came from the hub's folder for the servers.
    pub hub_error: Option<HubError>,
    /// Why nothing came for the desktops.
    pub desktops_error: Option<String>,
}

/// The newest reports of one side.
fn reports_of(cfg: &Config, paths: &Paths, time: Time) -> Result<(Vec<Report>, Option<HubError>)> {
    private::dir(&paths.cache)?;
    let incoming = download_folder(&paths.cache)?;
    let now = SystemTime::now();
    let found = known_servers(&paths.cache)
        .and_then(|known| pull_in(time, cfg, paths, &incoming, &known))
        .and_then(|pulled| newest(pulled, paths, &incoming, now));
    // Whatever happened, nothing downloaded stays behind.
    let cleared = clear_folder(&incoming);
    let found = found?;
    cleared?;
    Ok(found)
}

/// What [`pull`] got, and the cached copy of what it didn't get. Reads only.
fn newest(pulled: Pulled, paths: &Paths, incoming: &Path, now: SystemTime) -> Result<(Vec<Report>, Option<HubError>)> {
    let cache = &paths.cache;
    let (names, offset, hub_error) = match pulled {
        Pulled::Listed { plan, hub_now, .. } => {
            (plan.listed(), hub_now.map_or(0, |h| clock::epoch(h.0) - clock::epoch(now)), None)
        }
        Pulled::Failed(why) => (cached_names(cache)?.into_iter().collect(), 0, Some(why)),
    };
    let read = |name: String| {
        let file = |dir: &Path| {
            let path = dir.join(format!("{name}{SUFFIX}"));
            Some((read_vitals(&path).ok()?, modified(&path).ok()?))
        };
        let (vitals, written) = file(incoming).or_else(|| file(cache))?;
        Some(Report { side: paths.side, name, vitals, sent: clock::epoch(written) - offset })
    };
    Ok((names.into_iter().filter_map(read).collect(), hub_error))
}

/// Turns what [`pull`] got into the cache and the [`Fetched`] result.
pub fn take_in(pulled: Pulled, paths: &Paths, incoming: &Path, now: SystemTime) -> Result<Fetched> {
    let mut warnings = Vec::new();
    let mut listed = None;
    let mut passed_over = Plan::default();
    let mut overdue = BTreeSet::new();
    let mut copied = None;
    let (hub_error, clock_offset) = match pulled {
        Pulled::Listed { plan, hub_now, unfinished } => {
            if !plan.left_out.is_empty() {
                warnings.push(Warning::LeftOut(plan.left_out.len()));
            }
            if plan.cut {
                warnings.push(Warning::ListingCut);
            }
            if unfinished {
                warnings.push(Warning::Unfinished {
                    missing: plan.missing(),
                    of: plan.take.len() + plan.not_reached.len(),
                });
            }
            overdue = integrate(
                incoming,
                &paths.cache,
                &plan,
                clock::epoch(now),
                clock::epoch(hub_now.map_or(now, |h| h.0)),
            )?;
            listed = Some(plan.listed());
            copied = Some(plan.take.iter().filter(|e| e.refused.is_none()).map(|e| e.name.clone()).collect());
            if hub_now.is_none() {
                warnings.push(Warning::ClockUnknown);
            }
            passed_over = plan;
            (None, hub_now.map(|h| clock::epoch(h.0) - clock::epoch(now)))
        }
        Pulled::Failed(why) => (Some(why), None),
    };
    let hub_now = HubTime(clock_offset.map_or(now, |off| shift(now, off)));
    let mut paused = if listed.is_some() {
        let (list, warning) = paused_now(incoming, &passed_over, hub_now);
        warnings.extend(warning);
        list
    } else {
        paused_before(&paths.cache, now)
    };
    let mut servers = load_cache(&paths.cache, hub_now)?;
    future::note(&paths.cache, &mut servers, copied.as_ref(), hub_now, now);
    if listed.is_some() {
        // Both are written in silence, and the 30- and 35-minute rules live on them.
        let blocked = |name: &&str| private::full_folder(&paths.cache.join(name));
        warnings.extend([waits::WAITS, future::FUTURE].into_iter().filter(blocked).map(Warning::NoTimes));
    }
    warnings.extend(listed.as_ref().and_then(|names| no_record(&paths.cache, names)));
    let known: BTreeSet<String> = servers.iter().map(|s| s.name.clone()).collect();
    let blocked = |n: &&String| copy_blocked(&paths.cache, n) && !known.contains(*n);
    let blocked: BTreeSet<&String> = listed.iter().flatten().filter(blocked).collect();
    servers.extend(blocked.iter().map(|name| without_copy(name, paths.side)));
    servers.sort_by(|a, b| a.name.cmp(&b.name));
    for s in &mut servers {
        let not_judged = passed_over.is_passed_over(&s.name) || blocked.contains(&s.name);
        s.left_out = not_judged && !overdue.contains(&s.name);
        // A file that this check took in, or tried to, has its time by now.
        let taken = s.newest.filter(|_| copied.as_ref().is_some_and(|names| names.contains(&s.name)));
        let listed_at = || passed_over.arrived(&s.name, s.newest, clock::epoch(now), clock::epoch(hub_now.0));
        let told = taken.or_else(listed_at);
        s.newest = told.or(s.newest);
        s.newest_asked = listed.is_some() && (told.is_some() || !passed_over.is_passed_over(&s.name));
        // A report that came after the first hour has ended the pause, also for when the hub is away.
        if s.newest.zip(paused.get(&s.name)).is_some_and(|(newest, since)| paused::ended(*since, newest)) {
            paused.remove(&s.name);
        }
    }
    if listed.is_some() {
        let _ = keep_record(&paths.cache.join(paused::INCOMING), &paused::text(&paused));
    }
    Ok(Fetched { servers, hub_error, clock_offset, hub_now, listed, paused, warnings })
}

/// The list of paused servers that came with this fetch, without what doesn't count, and what to say about that.
fn paused_now(incoming: &Path, plan: &Plan, hub_now: HubTime) -> (paused::List, Option<Warning>) {
    let file = incoming.join(paused::INCOMING);
    let size = fs::metadata(&file).map_or(0, |about| about.len());
    let text = if size > MAX_FILE as u64 { Err(()) } else { read_small(&file).map_err(|_| ()) };
    let (false, Ok(text)) = (plan.no_paused, text) else { return (paused::List::new(), Some(Warning::Paused(None))) };
    let (mut list, mut wrong) = paused::parse(&text);
    let all = list.len();
    list.retain(|_, since| !paused::ahead(*since, clock::epoch(hub_now.0)));
    wrong += all - list.len();
    (list, (wrong > 0).then_some(Warning::Paused(Some(wrong))))
}

/// The list of the last fetch that worked, for while the hub is away. Its clock isn't known then, so a time may
/// be a day ahead of the one here before it counts as wrong.
fn paused_before(cache: &Path, now: SystemTime) -> paused::List {
    let (mut list, _) = paused::parse(&read_small(&cache.join(paused::INCOMING)).unwrap_or_default());
    list.retain(|_, since| !paused::ahead(*since, clock::epoch(now).saturating_add(24 * 3600)));
    list
}

/// Where the cache keeps the good copy of the server `name`, and what it notes about it.
fn records(name: &str) -> [String; 4] {
    [
        format!("{name}{SUFFIX}"),
        format!("{BAD}/{name}{COUNT}"),
        format!("{BAD}/{name}{SUFFIX}"),
        format!("{IDS}/{name}"),
    ]
}

/// Whether a folder with something in it is in the place of this server's good copy.
pub fn copy_blocked(cache: &Path, name: &str) -> bool {
    private::full_folder(&cache.join(format!("{name}{SUFFIX}")))
}

/// A server that [`copy_blocked`] keeps stix from knowing.
fn without_copy(name: &str, side: Side) -> Cached {
    Cached {
        name: name.to_string(),
        vitals: None,
        age: Duration::ZERO,
        ahead: Duration::ZERO,
        future: None,
        unreadable: Some(format!(
            "{}{name}{SUFFIX} in this computer's stix cache is a folder; move it away",
            side.in_cache()
        )),
        broken_ago: None,
        newest: None,
        newest_asked: false,
        duplicate: None,
        left_out: false,
    }
}

/// The warning for records of these servers that can't be kept (see [`unless_blocked`]).
fn no_record(cache: &Path, servers: &BTreeSet<String>) -> Option<Warning> {
    let of = |name: &String| records(name).map(|record| (name.clone(), record));
    let mut blocked = servers.iter().flat_map(of).filter(|(_, record)| private::full_folder(&cache.join(record)));
    let (server, record) = blocked.next()?;
    Some(Warning::NoRecord { server, record, more: blocked.count() })
}

/// What became of a change to the record `path` of one server. That a folder with something in
/// it is in its place is no failure: it must not stop the check for all. [`no_record`] tells.
fn unless_blocked(path: &Path, done: Result<()>) -> Result<()> {
    match done {
        Err(_) if private::full_folder(path) => Ok(()),
        done => done,
    }
}

/// A new, empty folder for this check's files. Its name has this process's id: when a stix was
/// killed, its sftp may still be copying for a moment, into the folder of that one.
fn download_folder(cache: &Path) -> Result<PathBuf> {
    // What such a check left behind. One that is still being written to may not go: the next check
    // tries again.
    for entry in fs::read_dir(cache).into_iter().flatten().filter_map(io::Result::ok) {
        if entry.file_name().to_string_lossy().starts_with(INCOMING) {
            let _ = clear_folder(&entry.path());
        }
    }
    let folder = cache.join(format!("{INCOMING}.{}", std::process::id()));
    clear_folder(&folder)?;
    fs::create_dir_all(&folder).ctx(|| format!("creating {}", folder.display()))?;
    Ok(folder)
}

/// Removes a folder and what is in it; one that isn't there is fine.
fn clear_folder(dir: &Path) -> Result<()> {
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::from(e)).ctx(|| format!("clearing {}", dir.display())),
    }
}

/// The time limits of a check, of the servers or of the desktops.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// For the first sftp run, which lists. A hub that hangs doesn't get past it.
    pub listing: Duration,
    /// For both runs together, from the moment that the check has the lock.
    pub copying: Duration,
    /// What a check may take beside its tools: this computer's own disk can be slow.
    pub margin: Duration,
}

/// Those of every check but in tests.
pub const LIMITS: Limits = Limits { listing: cmd::NETWORK, copying: cmd::NETWORK, margin: Duration::from_secs(30) };

impl Limits {
    /// The longest that the tools of a check that is all right can take. Each of its two sftp runs
    /// can take, after its limit, a [`cmd::GRACE`] for what it left behind and one for the kill.
    pub const fn longest_hold(&self) -> Duration {
        self.copying.saturating_add(cmd::GRACE.saturating_mul(2 * 2))
    }

    /// Those of the desktops' part. It gives up at the first sign that the hub hangs: no listing after 15
    /// seconds, of which ssh gives a connection 10. The copying has as long as that of the servers, because
    /// a slow link is no fault of the desktops.
    pub fn of_desktops(&self) -> Self {
        Self { listing: self.listing.min(Duration::from_secs(15)), ..*self }
    }

    /// These, for the desktops' part after a servers' part that ended so.
    pub fn after(self, servers: Option<&HubError>) -> Time {
        match servers {
            Some(why @ HubError::Unreachable(_)) => Err(why.clone()), // It is the same hub.
            _ => Ok(self),
        }
    }

    /// How long one check may hold the lock before the others say that it hangs. A slow link must
    /// never lead to that.
    pub const fn hangs_after(&self) -> Duration {
        self.longest_hold().saturating_add(self.margin)
    }
}

/// Holds the client's check lock until dropped: one check at a time per user. The desktops' part has
/// its own, in their cache.
/// `waiting` is told when another stix has it, and when that is over. As long as others take
/// turns, this one waits for its own; the lock has no queue.
///
/// Every check writes a line of its own into the file, and the wait for it is counted from there.
/// Nothing else begins it again. So a check that hangs before it wrote its line is waited for as
/// long as any other, and one that begins late costs one more wait at most.
///
/// # Errors
/// The lock file can't be created or locked, or one check of another stix holds it for
/// [`Limits::hangs_after`].
pub fn lock(paths: &Paths, limits: &Limits, waiting: &dyn Fn(bool)) -> Result<Lock> {
    lock_file(&paths.cache.join(LOCK), limits.hangs_after(), waiting)
}

/// [`lock`] on this file, which may be held for that long.
pub fn lock_file(file: &Path, hangs_after: Duration, waiting: &dyn Fn(bool)) -> Result<Lock> {
    lock_or(file, hangs_after, waiting, &|process| hangs(process, hangs_after))
}

/// [`lock_file`], with what to say when it is held for longer, by this process if it is known.
pub fn lock_or(
    file: &Path,
    hangs_after: Duration,
    waiting: &dyn Fn(bool),
    held_by: &dyn Fn(Option<u32>) -> Error,
) -> Result<Lock> {
    let mut held: Option<(Vec<u8>, Instant)> = None;
    loop {
        if let Some(lock) = try_lock_file(file)? {
            if held.is_some() {
                waiting(false);
            }
            note_check(&lock.0);
            return Ok(lock);
        }
        let line = checks_line(file);
        if held.is_none() {
            waiting(true);
        }
        match &held {
            Some((same, since)) if *same == line => {
                if since.elapsed() >= hangs_after {
                    return Err(held_by(holder_of(file)));
                }
            }
            _ => held = Some((line, Instant::now())),
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// The length of a check's line in the lock file, in bytes.
const LINE: usize = 32;

/// Writes this check's line into the lock file: its process and its start, which tell it from
/// every other check. All lines are of one length, and one takes the place of another in a single
/// write, so that no half of one is ever seen, and so that it works on a full disk too. Only the
/// first line of a new file can't be written there; checks that take turns then look like one.
fn note_check(lock: &fs::File) {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let line = format!("{:<10} {since:<20}\n", std::process::id());
    let _ = lock.write_all_at(line.as_bytes(), 0).and_then(|()| lock.set_len(LINE as u64));
}

/// The line of the check that has the lock; nothing when it can't be read.
fn checks_line(file: &Path) -> Vec<u8> {
    let mut line = Vec::new();
    let _ = fs::File::open(file).and_then(|f| f.take(LINE as u64).read_to_end(&mut line));
    line
}

/// The process that holds the lock, by the kernel's list: an older stix writes no line. The kernel
/// hands a long list out in pieces, and one that changes meanwhile can lack an entry.
fn holder_of(file: &Path) -> Option<u32> {
    let about = fs::metadata(file).ok()?;
    (0..20).find_map(|n| {
        thread::sleep(Duration::from_millis(10 * u64::from(n > 0)));
        lock_holder(&fs::read_to_string("/proc/locks").unwrap_or_default(), about.dev(), about.ino())
    })
}

fn hangs(process: Option<u32>, after: Duration) -> Error {
    let who = process.map_or("its check".to_string(), |id| format!("the check of process {id}"));
    Error::new(ErrorKind::Timeout, format!("another stix hangs: {who} has not ended in {} s", after.as_secs()))
}

/// The process that holds a lock on the file `inode` of the device `dev`, from the text of
/// `/proc/locks`: `1: FLOCK  ADVISORY  WRITE 1234 fd:10:5678 0 EOF`, the device in hex.
fn lock_holder(locks: &str, dev: u64, inode: u64) -> Option<u32> {
    let major = (dev >> 8) & 0xfff | (dev >> 32) & !0xfff;
    let minor = dev & 0xff | (dev >> 12) & 0xffff_ff00;
    let file = format!("{major:02x}:{minor:02x}:{inode}");
    locks.lines().find_map(|line| match line.split_whitespace().collect::<Vec<_>>()[..] {
        [_, "FLOCK", _, _, id, on, ..] if on == file => id.parse().ok().filter(|id| *id > 0),
        _ => None,
    })
}

/// The check lock if it is free now, `None` if a check holds it: for the dashboard's
/// log Clear, which must not wait behind a slow check.
///
/// # Errors
/// The lock file can't be created or locked for another reason.
pub fn try_lock(paths: &Paths) -> Result<Option<Lock>> {
    try_lock_file(&paths.cache.join(LOCK))
}

/// [`try_lock`] on this file. Its folder is stix's own.
fn try_lock_file(path: &Path) -> Result<Option<Lock>> {
    if let Some(folder) = path.parent() {
        private::dir(folder)?;
    }
    let mut why = "";
    // Things come and go between two looks when many stix start at once, but not for a second.
    for n in 0..100 {
        thread::sleep(Duration::from_millis(10 * u64::from(n > 0)));
        match look_at_lock(path).ctx(|| format!("locking {}", path.display()))? {
            Look::Ours(lock) => return Ok(Some(lock)),
            Look::Theirs => return Ok(None),
            Look::Again => why = "it is replaced all the time",
            Look::FolderHeld => {
                why = "it is no file, and stix can't remove it, because another program locks its folder"
            }
        }
    }
    Err(Error::new(ErrorKind::Io, format!("locking {}: {why}", path.display())))
}

/// A lock on a file or folder, until dropped. It is given back then, and not only closed: a program that this
/// process is starting at that moment has the file open too, until it runs, and would keep the lock that long.
#[derive(Debug)]
pub struct Lock(fs::File);

impl Lock {
    /// The file again when another has the lock on it.
    fn on(file: fs::File) -> io::Result<std::result::Result<Self, fs::File>> {
        match file.try_lock() {
            Ok(()) => Ok(Ok(Self(file))),
            Err(fs::TryLockError::WouldBlock) => Ok(Err(file)),
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// The check lock's file in the cache.
const LOCK: &str = ".lock";

/// What one look at the lock file gives.
enum Look {
    Ours(Lock),
    Theirs,
    /// Something changed meanwhile, or was put right.
    Again,
    /// Something has to go first, and another stix is at it, or a program that locks the folder.
    FolderHeld,
}

/// Takes the lock on this file if it is free, and creates the file if there is none. Never
/// through a link of either kind: a line is written into it, and what a link leads to is someone's
/// file. Until the lock is known to be ours, nothing is written.
///
/// Two stix must never hold it on two files. So the lock counts only on the file that is there
/// after it was taken, and a file that can be a check's lock is removed only by who has its lock.
fn look_at_lock(path: &Path) -> io::Result<Look> {
    let mut how = fs::OpenOptions::new();
    how.write(true).custom_flags(private::O_NONBLOCK);
    let opened = match fs::symlink_metadata(path) {
        // This never follows a link.
        Err(e) if e.kind() == io::ErrorKind::NotFound => how.create_new(true).open(path),
        Err(e) => return Err(e),
        // It may hold someone's data, so it stays.
        Ok(there) if there.is_dir() => return Err(io::Error::other("it is a folder, not a file; move it away")),
        Ok(there) if there.is_file() => how.open(path),
        Ok(_) => return clear_lock_place(path),
    };
    let file = match opened {
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::AlreadyExists) => return Ok(Look::Again),
        file => file?,
    };
    let tried = Lock::on(file)?;
    let file = tried.as_ref().map_or_else(|theirs| theirs, |ours| &ours.0);
    // Before the look below. After it the name here could go, and a second one would pass for the
    // only one.
    let names = file.metadata()?.nlink();
    // A link that came since the look leads to another file, and another stix can have put a new
    // file there.
    if !is_at(path, file) {
        return Ok(Look::Again);
    }
    let Ok(ours) = tried else { return Ok(Look::Theirs) };
    if names > 1 {
        // A hard link: the file has another name, and someone may need what is in it.
        gone(fs::remove_file(path))?;
        return Ok(Look::Again);
    }
    Ok(Look::Ours(ours))
}

/// Whether this is something that makes room for the lock file, such as a link or a pipe.
fn makes_room(there: &fs::Metadata) -> bool {
    !there.is_file() && !there.is_dir()
}

/// Removes what can't be the lock file, such as a link or a pipe. One stix at a time, under a lock
/// on the folder, and after another look: what was a link a moment ago can be the file that
/// another stix made and holds.
fn clear_lock_place(path: &Path) -> io::Result<Look> {
    let folder = fs::File::open(path.parent().unwrap_or(path))?;
    let Ok(_lock) = Lock::on(folder)? else { return Ok(Look::FolderHeld) };
    if fs::symlink_metadata(path).is_ok_and(|there| makes_room(&there)) {
        gone(fs::remove_file(path))?;
    }
    Ok(Look::Again)
}

/// A removal, where it is fine that the file had gone already.
fn gone(removed: io::Result<()>) -> io::Result<()> {
    removed.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// Whether `file` itself is what is at `path`, and not what a link there leads to.
fn is_at(path: &Path, file: &fs::File) -> bool {
    let same = |a: fs::Metadata, b: fs::Metadata| (a.dev(), a.ino()) == (b.dev(), b.ino());
    fs::symlink_metadata(path).is_ok_and(|there| file.metadata().is_ok_and(|open| same(there, open)))
}

/// `t` moved by `secs` seconds.
fn shift(t: SystemTime, secs: i64) -> SystemTime {
    let d = Duration::from_secs(secs.unsigned_abs());
    if secs >= 0 {
        t + d
    } else {
        t.checked_sub(d).unwrap_or(t)
    }
}

/// The ssh options every connection to the hub uses: our key only, the hub's host key
/// only from our own file, no questions.
pub fn ssh_options(key: &Path, known_hosts: &Path) -> Vec<String> {
    [
        "-i".to_string(),
        key.to_string_lossy().into_owned(),
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        "ConnectTimeout=10".into(),
        "-o".into(),
        "StrictHostKeyChecking=yes".into(),
        "-o".into(),
        format!("UserKnownHostsFile=\"{}\"", known_hosts.display()),
        "-o".into(),
        "GlobalKnownHostsFile=/dev/null".into(),
        "-o".into(),
        "IdentitiesOnly=yes".into(),
    ]
    .into()
}

/// Takes in one fetch of the servers in `plan`. A file that parses replaces the cached
/// copy; one that doesn't, was refused, or could not be copied counts a bad fetch and
/// leaves the last good copy; a cached server the hub no longer lists is dropped. Those the
/// time ran out for are noted, for the order next time, and are no bad fetch. Gives the
/// servers that have been missed for so long that they are judged by age again.
///
/// # Errors
/// File-system failures only.
fn integrate(incoming: &Path, cache: &Path, plan: &Plan, now: i64, hub_now: i64) -> Result<BTreeSet<String>> {
    let bad_dir = cache.join(BAD);
    record_folder(&bad_dir)?;
    let arrived = vitals_names(incoming)?;
    for entry in plan.take.iter().filter(|e| !e.is_cut_off()) {
        let name = &entry.name;
        let file = incoming.join(format!("{name}{SUFFIX}"));
        let parsed = if let Some(why) = &entry.refused {
            Err(why.clone())
        } else if arrived.contains(name) {
            read_vitals(&file)
        } else {
            Err("the hub's copy could not be copied (unreadable, or not a regular file)".to_string())
        };
        let [good, counter, bad_copy, ids] = records(name).map(|record| cache.join(record));
        match parsed {
            Ok(v) => {
                if let Some(id) = v.get(key::MACHINE_ID).filter(|id| valid_machine_id(id)) {
                    unless_blocked(&ids, note_machine_id(cache, name, id, clock::epoch(SystemTime::now())))?;
                }
                let _ = fs::remove_dir(&good); // Only an empty one goes.
                unless_blocked(&good, fs::rename(&file, &good).ctx(|| format!("replacing {}", private::shown(&good))))?;
                unless_blocked(&counter, remove_if_there(&counter))?;
                unless_blocked(&bad_copy, remove_if_there(&bad_copy))?;
            }
            Err(why) => {
                let n = read_bad(&counter)?.0 + 1;
                let time = if entry.refused.is_none() && arrived.contains(name) {
                    modified(&file).ok().map(clock::epoch)
                } else {
                    plan.arrived(name, newest_known(cache, name), now, hub_now)
                };
                let time = time.map_or(NO_TIME.to_string(), |t| t.to_string());
                unless_blocked(&counter, write_small(&counter, &format!("{n}\n{why}\n{time}\n")))?;
                if entry.refused.is_some() {
                    // Nothing newer to keep, and an old bad copy can be of any size.
                    unless_blocked(&bad_copy, remove_if_there(&bad_copy))?;
                } else if arrived.contains(name) {
                    // Kept beside the counter for its age, in case no good copy exists.
                    let _ = fs::remove_dir(&bad_copy); // Only an empty one goes.
                    unless_blocked(&bad_copy, fs::rename(&file, &bad_copy).ctx(|| format!("keeping {name}")))?;
                }
            }
        }
    }
    for gone in cached_names(cache)?.iter().filter(|n| plan.is_gone(n)) {
        for f in records(gone).map(|record| cache.join(record)) {
            unless_blocked(&f, remove_if_there(&f))?;
        }
    }
    Ok(waits::note(cache, plan, now))
}

/// The names of every server in the cache, sorted.
///
/// # Errors
/// File-system failures only.
pub fn cached_names(cache: &Path) -> Result<Vec<String>> {
    let bad_dir = cache.join(BAD);
    let mut names = vitals_names(cache)?;
    names.extend(vitals_names(&bad_dir)?);
    // A file the hub lists but that could not be copied leaves only its counter.
    names.extend(names_with_suffix(&bad_dir, COUNT)?);
    names.sort();
    names.dedup();
    Ok(names)
}

/// Every name in the cache: when to copy it, from the last fetch, and whether it has a good
/// copy. A server that was never copied is here too if the time ran out for it.
pub fn known_servers(cache: &Path) -> Result<Known> {
    let mut known: Known = cached_names(cache)?
        .into_iter()
        .map(|name| {
            let (count, why) = read_bad(&cache.join(BAD).join(format!("{name}{COUNT}")))?;
            let turn = if count == 0 { Turn::Usual } else { Turn::after(&why) };
            let good = read_vitals(&cache.join(format!("{name}{SUFFIX}"))).is_ok();
            Ok((name, Past { turn, good, cached: true }))
        })
        .collect::<Result<_>>()?;
    for (name, turn) in waits::read(cache).into_iter().filter_map(|(n, w)| Some((n, w.turn?))) {
        let past = known.entry(name).or_default();
        if past.turn != Turn::TooLarge {
            past.turn = turn;
        }
    }
    Ok(known)
}

/// Every server in the cache, by name; ages against `hub_now`.
///
/// # Errors
/// File-system failures only.
pub fn load_cache(cache: &Path, hub_now: HubTime) -> Result<Vec<Cached>> {
    let now = hub_now.0;
    let bad_dir = cache.join(BAD);
    let mut out = Vec::new();
    for name in cached_names(cache)? {
        let good = cache.join(format!("{name}{SUFFIX}"));
        let vitals = read_vitals(&good).ok();
        let bad_copy = bad_dir.join(format!("{name}{SUFFIX}"));
        // The age comes from the good copy, else the bad copy, else the counter (the
        // hub listed the file at the last check, so it exists now).
        let broken = bad_copy.is_file().then(|| modified(&bad_copy)).transpose()?;
        let (age_from, from_hub) = if vitals.is_some() {
            (good, true)
        } else if broken.is_some() {
            (bad_copy, true)
        } else {
            (bad_dir.join(format!("{name}{COUNT}")), false)
        };
        let (count, why) = read_bad(&bad_dir.join(format!("{name}{COUNT}")))?;
        let unreadable = (count >= UNREADABLE_AFTER).then_some(why);
        let broken_ago = broken.filter(|_| unreadable.is_some()).map(|t| clock::epoch(now) - clock::epoch(t));
        if vitals.is_none() && unreadable.is_none() {
            continue; // one bad fetch and nothing good yet: wait for the next
        }
        // The counter's time is this client's own.
        let ahead = if from_hub { ahead_of(&age_from, now)? } else { Duration::ZERO };
        let age = age_of(&age_from, now)?;
        let duplicate = duplicate_of(cache, &name, clock::epoch(now))?;
        let newest = newest_known(cache, &name);
        out.push(Cached {
            name,
            vitals,
            age,
            ahead,
            future: None,
            unreadable,
            broken_ago,
            newest,
            newest_asked: false,
            duplicate,
            left_out: false,
        });
    }
    Ok(out)
}

/// When the newest file of `name` arrived that this client knows of, readable or not.
fn newest_known(cache: &Path, name: &str) -> Option<i64> {
    let [good, counter, bad_copy, _] = records(name).map(|record| cache.join(record));
    let of = |file: &Path| file.is_file().then(|| modified(file).ok().map(clock::epoch)).flatten();
    let noted = read_small(&counter).unwrap_or_default();
    let bad = match noted.lines().nth(2) {
        None if noted.is_empty() => return of(&good),
        // Noted by an older stix.
        None => of(&bad_copy),
        Some(time) => time.parse().ok(),
    }?;
    Some(of(&good).map_or(bad, |good| good.max(bad)))
}

/// Creates a folder for records in the cache. A link in its place goes: the records are named after
/// servers, and would take the place of files with those names wherever it leads.
fn record_folder(dir: &Path) -> Result<()> {
    if dir.is_symlink() {
        remove_if_there(dir)?;
    }
    fs::create_dir_all(dir).ctx(|| format!("creating {}", dir.display()))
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
    record_folder(&dir)?;
    let path = dir.join(name);
    let mut changes = read_ids(&path)?;
    if changes.last().is_some_and(|(_, last)| last == id) {
        return Ok(());
    }
    changes.push((now, id.to_string()));
    let skip = changes.len().saturating_sub(IDS_KEPT);
    let text: String = changes.iter().skip(skip).map(|(t, i)| format!("{t} {i}\n")).collect();
    write_small(&path, &text)
}

fn read_ids(path: &Path) -> Result<Vec<(i64, String)>> {
    Ok(read_small(path)?
        .lines()
        .filter_map(|l| {
            let (t, id) = l.split_once(' ')?;
            valid_machine_id(id).then(|| Some((t.parse().ok()?, id.to_string())))?
        })
        .collect())
}

/// DUPLICATE when a machine id came back after another one, the last time within
/// [`DUPLICATE_WINDOW`]: two machines take turns writing the file. One change alone
/// is a reinstall, not a duplicate.
///
/// # Errors
/// The record can't be read.
pub fn duplicate_of(cache: &Path, name: &str, now: i64) -> Result<Option<String>> {
    let changes = read_ids(&cache.join(IDS).join(name))?;
    let back = changes
        .iter()
        .enumerate()
        .any(|(j, (t, id))| now - t <= DUPLICATE_WINDOW && changes[..j].iter().any(|(_, old)| old == id));
    if !back {
        return Ok(None);
    }
    let mut ids: Vec<&str> = Vec::new();
    for (_, id) in changes.iter().rev() {
        if !ids.contains(&id.as_str()) {
            ids.push(id);
        }
    }
    let short: Vec<&str> = ids.iter().take(2).map(|i| &i[..8]).collect();
    Ok(Some(format!("two machines report as {name} (machine ids {}…)", short.join("…, "))))
}

/// `.vitals` files directly in `dir` with safe names, without the suffix, sorted.
fn vitals_names(dir: &Path) -> Result<Vec<String>> {
    names_with_suffix(dir, SUFFIX)
}

/// Regular files `<name><suffix>` directly in `dir` with safe names, without the
/// suffix, sorted.
fn names_with_suffix(dir: &Path, suffix: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(Error::from(e)).ctx(|| format!("reading {}", dir.display())),
    };
    for entry in entries.filter_map(std::result::Result::ok) {
        let file = entry.file_name().to_string_lossy().into_owned();
        if let Some(name) = file.strip_suffix(suffix).filter(|n| safe_name(n)) {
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

/// One vitals file, or why it can't be used.
pub fn read_vitals(path: &Path) -> std::result::Result<Vitals, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_string());
    }
    if meta.len() > crate::vitals::MAX_FILE as u64 {
        return Err(ParseError::TooLarge.to_string());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    Vitals::parse(&String::from_utf8_lossy(&bytes)).map_err(|e| e.to_string())
}

/// In a bad-fetch counter, where the time of the file isn't known.
const NO_TIME: &str = "?";

/// A bad-fetch counter: the count and the last reason; no file is (0, ""). The third line is when that file
/// arrived (see [`newest_known`]).
fn read_bad(counter: &Path) -> Result<(u32, String)> {
    let text = read_small(counter)?;
    let mut lines = text.lines();
    // A counter file exists only after a bad fetch, so an unreadable count is 1.
    let n = lines.next().and_then(|l| l.parse().ok()).unwrap_or(if text.is_empty() { 0 } else { 1 });
    Ok((n, lines.next().unwrap_or_default().to_string()))
}

/// How old a cached file is against `now`; a time in the future reads as 0. A file that
/// can't be read is an error, never "fresh".
fn age_of(path: &Path, now: SystemTime) -> Result<Duration> {
    Ok(now.duration_since(modified(path)?).unwrap_or_default())
}

/// How far a cached file is dated after `now`; zero when it isn't.
fn ahead_of(path: &Path, now: SystemTime) -> Result<Duration> {
    Ok(modified(path)?.duration_since(now).unwrap_or_default())
}

fn modified(path: &Path) -> Result<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ctx(|| format!("reading {}", path.display()))
}

/// What [`read_small`] gives for something that is no file: a line that makes no sense to any
/// reader, as in a damaged one. The next write replaces it.
const DAMAGED: &str = "?\n";

/// A small bookkeeping file's text; a missing file is empty. Any other failure is an
/// error, not an answer (Magvault rulebook: a read that fails is never "nothing").
pub fn read_small(path: &Path) -> Result<String> {
    if private::not_a_file(path) {
        return Ok(DAMAGED.to_string());
    }
    match fs::read(path) {
        Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(Error::from(e)).ctx(|| format!("reading {}", path.display())),
    }
}

/// Writes a small bookkeeping file through a temp file and a rename. No temp file is left
/// when that fails, and a folder with something in it is left alone.
pub fn write_small(path: &Path, text: &str) -> Result<()> {
    let tmp = path.with_extension("stix-tmp");
    // An empty folder in its place goes; that is all `remove_dir` can do, and it fails on a file.
    let _ = fs::remove_dir(path);
    // A leftover of any kind: writing into a pipe could wait for ever.
    let _ = fs::remove_file(&tmp);
    let done = fs::write(&tmp, text)
        .ctx(|| format!("writing {}", tmp.display()))
        .and_then(|()| fs::rename(&tmp, path).ctx(|| format!("replacing {}", path.display())));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// Keeps `text` as the record `path`, or no file when there is nothing to note.
pub fn keep_record(path: &Path, text: &str) -> Result<()> {
    if text.is_empty() {
        remove_if_there(path)
    } else {
        write_small(path, text)
    }
}

/// Removes a file, or an empty folder in its place; one that is already gone is fine.
pub fn remove_if_there(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::IsADirectory && fs::remove_dir(path).is_ok() => Ok(()),
        Err(e) => Err(Error::from(e)).ctx(|| format!("removing {}", path.display())),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::listing::Entry;
    use std::cmp::Reverse;
    use std::fs::File;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Barrier;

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

    fn listed(name: &str) -> Entry {
        Entry { name: name.into(), refused: None, turn: Turn::Usual }
    }

    /// Takes in everything that arrived, as if the hub listed exactly that.
    fn take_all(d: &Path) {
        let inc = d.join(INCOMING);
        let take = vitals_names(&inc).unwrap().iter().map(|n| listed(n)).collect();
        integrate(&inc, d, &Plan { take, ..Plan::default() }, 0, 0).unwrap();
    }

    /// Where the client keeps its files under a new home, with the config's folder made.
    fn new_home(tag: &str) -> (PathBuf, Paths) {
        let d = tmp(tag);
        let paths = Paths::under(&d, None, None);
        fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
        (d, paths)
    }

    #[test]
    fn config_parsing() {
        assert_eq!(
            parse_config("hub=10.0.0.1\nuser=vitals\n").unwrap(),
            Config { hub: "10.0.0.1".into(), user: "vitals".into(), expect: BTreeSet::new(), desktops: None }
        );
        assert_eq!(parse_config("# c\nhub=hub.lan\n").unwrap().user, "vitals");
        assert!(parse_config("user=vitals\n").is_err());
        assert!(parse_config("hub=-oProxyCommand=x\n").is_err());
        // Every message says which line.
        let why = |text: &str| parse_config(text).unwrap_err().to_string();
        assert_eq!(why("hub=a\n\nrm -rf /\n"), "line 3: unexpected line in config: \"rm -rf /\"");
        assert_eq!(why("hub=a\nExpect=x\n"), "line 2: unexpected line in config: \"Expect=x\"");
        for (line, text) in [(2, "# c\nhub=-oProxyCommand=x\n"), (1, "hub=\n"), (3, "hub=a\n\nuser=-l root\n")] {
            assert!(why(text).starts_with(&format!("line {line}: ")), "{}", why(text));
        }
        // Setup would stop at such a file too, so it isn't sent there.
        let (d, paths) = new_home("config");
        fs::write(&paths.config, b"hub=a\n# caf\xe9\n").unwrap();
        let why = load_config(&paths).unwrap_err().to_string();
        assert!(why.contains("not plain UTF-8 text") && why.contains("by hand") && !why.contains("setup"), "{why}");
        fs::remove_dir_all(&d).unwrap();
        let expect =
            |text: &str| parse_config(&format!("hub=a\n{text}")).map(|c| c.expect.into_iter().collect::<Vec<_>>());
        assert_eq!(expect("expect=b\nexpect=a.lan\n expect=b \n").unwrap(), ["a.lan", "b"], "twice is once");
        let why = expect("# c\n\nexpect=web01.vitals\n").unwrap_err().to_string();
        assert_eq!(why, "line 4: \"web01.vitals\" after expect=: leave out the ending .vitals");
        assert!(expect("expect =a\n").unwrap_err().to_string().starts_with("line 2: "));
        for bad in ["", "../a", "a b", "-a", ".a", "a/b", "a=b", ".vitals", &"x".repeat(65)] {
            let why = expect(&format!("expect={bad}\n")).unwrap_err().to_string();
            assert!(why.contains("is not a server name"), "{bad}: {why}");
        }
        let desktops = |text: &str| parse_config(&format!("hub=a\n{text}")).unwrap().desktops;
        let read = desktops("expect_desktop=pc1\ndesktop_user=people\nexpect=web01\n").unwrap();
        assert_eq!((read.hub.as_str(), read.user.as_str()), ("a", "people"));
        assert_eq!(read.expect.iter().collect::<Vec<_>>(), ["pc1"]);
        assert!(read.desktops.is_none());
        assert!(desktops("expect_desktop=pc1\n").is_none(), "nothing is read without an account");
        // The desktops' lines are checked alike, and are no servers.
        assert!(expect("desktop_user=vitals-desktops\nexpect_desktop=pc1\n").unwrap().is_empty());
        for (bad, says) in [
            ("desktop_user=-l root", "line 2: "),
            ("expect_desktop=../x", "line 2: \"../x\" after expect_desktop= is not a desktop name"),
            ("expect_desktop = pc1", "line 2: write expect_desktop=NAME without spaces"),
            ("expect_desktops=pc1", "line 2: unexpected line in config"),
        ] {
            let why = expect(bad).unwrap_err().to_string();
            assert!(why.starts_with(says), "{why}");
        }
    }

    #[test]
    fn a_refused_login_is_no_missing_way() {
        let of = |why: &str| HubError::Unreachable(why.into()).is_no_way();
        for why in [
            "ssh: connect to host 10.0.0.1 port 22: Network is unreachable; Connection closed",
            "ssh: connect to host 10.0.0.1 port 22: Connection timed out",
            "ssh: Could not resolve hostname hub: Temporary failure in name resolution",
            "sftp did not finish within 15 s",
            "Connection timed out during banner exchange",
            "client_loop: send disconnect: Broken pipe; Connection closed",
        ] {
            assert!(of(why), "{why}");
        }
        for why in [
            "vitals@10.0.0.1: Permission denied (publickey).; Connection closed",
            "Host key verification failed.; Connection closed",
            "WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!; Host key verification failed.",
            "ssh: connect to host fd00::1 port 22: No route to host; vitals@10.0.0.1: Permission denied (publickey).",
            "Connection closed",
            "sftp exited with exit status: 255",
        ] {
            assert!(!of(why), "{why}");
        }
        assert!(!HubError::FolderUnreadable("timed out".into()).is_no_way());
    }

    /// What isn't a file is not opened: a pipe would hold `stix status` up for ever.
    #[test]
    fn a_config_that_is_no_file_is_refused() {
        let (d, paths) = new_home("config-kind");
        let why = |what: &str| {
            let p = paths.clone();
            let why = soon(what, move || load_config(&p)).unwrap_err().to_string();
            fs::remove_file(&paths.config).unwrap();
            assert!(why.contains(paths.config.to_str().unwrap()) && why.contains("move it away"), "{what}: {why}");
        };
        assert!(std::process::Command::new("mkfifo").arg(&paths.config).status().unwrap().success());
        why("a pipe");
        std::os::unix::fs::symlink("/dev/zero", &paths.config).unwrap();
        why("a link to a device");
        // A folder: setup replaces an empty one, and refuses one with something in it.
        fs::create_dir(&paths.config).unwrap();
        assert!(load_config(&paths).unwrap_err().to_string().contains("`stix setup client` puts it right"));
        fs::write(paths.config.join("mine"), "").unwrap();
        let why = load_config(&paths).unwrap_err().to_string();
        assert!(why.contains("move it away") && !why.contains("setup"), "{why}");
        fs::remove_dir_all(&d).unwrap();
    }

    /// The checks say what setup says about a link, and don't send anyone to setup.
    #[test]
    fn a_config_that_is_a_bad_link_is_named_with_its_target() {
        let (d, paths) = new_home("config-link");
        let path = shown(&paths.config);
        let link = |to: &str| std::os::unix::fs::symlink(to, &paths.config).unwrap();
        let why = || {
            let why = load_config(&paths).unwrap_err().to_string();
            fs::remove_file(&paths.config).unwrap();
            why
        };
        link("gone\u{1b}[2J");
        let says = r#"is a link to "gone\u{1b}[2J", which isn't there; remove the link or fix its target"#;
        assert_eq!(why(), format!("{path} {says}"));
        link("config");
        assert!(why().contains(r#"is a link to "config", which can't be reached"#), "a link to itself");
        if setup::euid().unwrap() != 0 {
            // Root's file is read, though this one is no config.
            link("/etc/passwd");
            assert!(why().starts_with(&format!("{path}: line 1: unexpected line in config: ")));
        }
        fs::write(d.join("mine"), "hub=a\n").unwrap();
        link(d.join("mine").to_str().unwrap());
        assert_eq!(load_config(&paths).unwrap().hub, "a", "the user's own file");
        fs::remove_dir_all(&d).unwrap();
    }

    /// Whole in the file, but no message repeats kilobytes of it, or a path's escape codes.
    #[test]
    fn a_bad_line_is_cut_and_a_path_escaped() {
        let long = "é".repeat(5000);
        for text in ["", "hub=", "user=", "expect="].map(|key| format!("{key}{long}\n")) {
            let why = parse_config(&text).unwrap_err().to_string();
            assert!(why.chars().count() < 160 && why.contains("é…\""), "{why}");
        }
        let why = parse_config(&format!("{}\n", "x".repeat(80))).unwrap_err().to_string();
        assert!(why.ends_with(&format!("\"{}\"", "x".repeat(80))), "80 fit: {why}");
        let (d, mut paths) = new_home("config-shown");
        paths.config = d.join("a\u{1b}[2J\nb");
        for make in
            [|_: &Path| (), |p: &Path| fs::create_dir(p).unwrap(), |p: &Path| fs::write(p.join("x"), "").unwrap()]
        {
            make(&paths.config);
            let why = load_config(&paths).unwrap_err().to_string();
            assert!(why.contains(r"/a\u{1b}[2J\u{a}b ") && !why.contains(crate::vitals::hidden), "{why:?}");
        }
        fs::remove_dir_all(&paths.config).unwrap();
        for text in [&b"\xff"[..], b"x\n"] {
            fs::write(&paths.config, text).unwrap();
            let why = load_config(&paths).unwrap_err().to_string();
            assert!(why.contains(r"/a\u{1b}[2J\u{a}b") && !why.contains(crate::vitals::hidden), "{why:?}");
        }
        fs::remove_dir_all(&d).unwrap();
    }

    /// A pipe that takes the file's place between the look and the opening.
    #[test]
    fn a_config_that_turns_into_a_pipe_never_hangs() {
        let (d, paths) = new_home("config-swap");
        let (file, pipe) = (d.join("file"), d.join("pipe"));
        fs::write(&file, "hub=a\n").unwrap();
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        fs::hard_link(&file, &paths.config).unwrap();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stop, config, tmp) = (done.clone(), paths.config.clone(), d.join("tmp"));
        let swap = std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                for from in [&pipe, &file] {
                    fs::hard_link(from, &tmp).unwrap();
                    fs::rename(&tmp, &config).unwrap();
                }
            }
        });
        let (files, others) = soon("a config that changes", move || {
            let read: Vec<_> = (0..20_000).map(|_| load_config(&paths)).collect();
            let files = read.iter().filter(|r| r.as_ref().is_ok_and(|c| c.hub == "a")).count();
            let says = |e: &Error| e.to_string().contains("not a regular file");
            (files, read.iter().filter(|r| r.as_ref().is_err_and(says)).count())
        });
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        swap.join().unwrap();
        assert!(files > 0 && others > 0 && files + others == 20_000, "{files} files, {others} refused");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_config_of_any_size_is_not_read_whole() {
        let (d, paths) = new_home("config-size");
        let text = |bytes: usize| format!("hub=a\n#{}", "x".repeat(bytes - 7));
        fs::write(&paths.config, text(1024 * 1024)).unwrap();
        assert_eq!(load_config(&paths).unwrap().hub, "a");
        fs::write(&paths.config, text(1024 * 1024 + 1)).unwrap();
        let why = load_config(&paths).unwrap_err().to_string();
        assert!(why.contains("it is larger than 1 MB") && why.contains("move it away"), "{why}");
        // Of no real length, and whose it is counts first: nothing of it is read.
        fs::File::create(&paths.config).unwrap().set_len(1 << 40).unwrap();
        assert!(load_config(&paths).unwrap_err().to_string().contains("larger than 1 MB"));
        fs::remove_dir_all(&d).unwrap();
    }

    /// A link to someone else's file that comes and goes while setup and the checks look.
    #[test]
    fn a_config_that_turns_into_a_link_never_slips_through() {
        use crate::config::{look, Found, Purpose};
        use std::os::unix::fs::MetadataExt;
        const ROOTS: &str = "/etc/passwd";
        let (d, paths) = new_home("config-link-swap");
        let mine = d.join("mine");
        fs::write(&mine, "hub=a\n").unwrap();
        if fs::metadata(ROOTS).unwrap().uid() == fs::metadata(&mine).unwrap().uid() {
            return; // run by root, whose file that is
        }
        fs::hard_link(&mine, &paths.config).unwrap();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stop, config, tmp) = (done.clone(), paths.config.clone(), d.join("tmp"));
        let swap = std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                std::os::unix::fs::symlink(ROOTS, &tmp).unwrap();
                fs::rename(&tmp, &config).unwrap();
                fs::hard_link(&mine, &tmp).unwrap();
                fs::rename(&tmp, &config).unwrap();
            }
        });
        let config = paths.config.clone();
        let own = Found::File(config.clone(), "hub=a\n".to_string());
        // The fault shows in one of some 300,000 looks, so none fewer, however slow the disk is.
        let found = within(Duration::from_secs(120), "a config that changes", move || {
            (0..50_000).filter_map(|_| look(&config, Purpose::Write).ok()).collect::<Vec<_>>()
        });
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        swap.join().unwrap();
        let wrong: Vec<_> = found.iter().filter(|f| **f != own).collect();
        // Without what was read: this goes into build logs.
        assert!(wrong.is_empty() && !found.is_empty(), "{} of {} wrong", wrong.len(), found.len());
        fs::remove_dir_all(&d).unwrap();
    }

    /// Runs `work`; it must end, whatever is in its way. The limit is for what never would, and
    /// leaves room for a busy builder with one core.
    pub fn soon<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
        within(Duration::from_secs(120), what, work)
    }

    fn within<T: Send + 'static>(limit: Duration, what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(work()));
        rx.recv_timeout(limit).unwrap_or_else(|_| panic!("{what} hangs"))
    }

    /// 2 s for the copying, so 6 s for the longest check that is all right, and 7 s until it hangs.
    const SHORT: Limits =
        Limits { listing: Duration::from_secs(2), copying: Duration::from_secs(2), margin: Duration::from_secs(1) };
    /// What a busy builder may be late. A wait that begins again takes 7 s more.
    const SLACK: Duration = Duration::from_secs(5);

    #[test]
    fn no_healthy_check_is_said_to_hang() {
        for limits in [LIMITS, SHORT, LIMITS.of_desktops()] {
            // Both runs of sftp share one limit; each has its leftovers and its kill after that.
            let healthy = limits.copying + 2 * (cmd::GRACE + cmd::GRACE);
            assert_eq!(limits.longest_hold(), healthy);
            assert!(limits.hangs_after() > healthy);
        }
        assert_eq!(LIMITS.copying, cmd::NETWORK);
        assert_eq!(LIMITS.hangs_after(), Duration::from_secs(124));
        // The servers may list for as long as they copy; the desktops' part gives up on a hub that hangs.
        assert_eq!(LIMITS.listing, LIMITS.copying);
        let desktops = LIMITS.of_desktops();
        assert_eq!((desktops.listing, desktops.copying), (Duration::from_secs(15), LIMITS.copying));
        assert_eq!(SHORT.of_desktops().listing, SHORT.listing, "never longer than the servers' part");
    }

    fn with_lock(tag: &str) -> (PathBuf, Paths, Lock) {
        let d = tmp(tag);
        let paths = Paths { cache: d.clone(), ..Paths::under(&d, None, None) };
        let held = lock(&paths, &SHORT, &|_| panic!("free")).unwrap();
        (d, paths, held)
    }

    /// Another check needs nearly all that a check may need: this one waits, and is then made whole.
    #[test]
    fn a_long_check_is_waited_for() {
        let (d, paths, held) = with_lock("lock-long");
        let ends = thread::spawn(move || {
            thread::sleep(SHORT.longest_hold().saturating_sub(Duration::from_secs(1)));
            drop(held);
        });
        let told = std::cell::RefCell::new(Vec::new());
        let cfg = parse_config("hub=host.invalid\n").unwrap(); // Fails without touching the network.
        let start = Instant::now();
        let check = crate::check::run_within(&cfg, &paths, &SHORT, &|now| told.borrow_mut().push(now), &|| ());
        assert!(start.elapsed() > SHORT.copying, "longer than the copying may take, which starts only then");
        assert_eq!(told.take(), [true, false]);
        match check {
            Ok((c, _)) => assert!(c.fetched.hub_error.is_some_and(|e| !e.reason().contains("timed out"))),
            Err(e) => assert_eq!(e.kind(), ErrorKind::Command, "no sftp here: {e}"),
        }
        ends.join().unwrap();
        fs::remove_dir_all(&d).unwrap();
    }

    /// The desktops' part of one check, here one that never ends, holds up no other check's servers, nor
    /// `stix web`'s, nor Clear. Only another desktops' part waits for it, and not for ever.
    #[test]
    fn the_servers_never_wait_for_the_desktops() {
        let (d, paths, held) = with_lock("lock-desktops");
        drop(held);
        let desktops = lock(&paths.of_desktops(), &SHORT, &|_| panic!("free")).unwrap();
        let cfg = parse_config("hub=host.invalid\ndesktop_user=vitals-desktops\n").unwrap();
        let start = Instant::now();
        let check = crate::check::run_within(&cfg, &paths, &SHORT, &|_| panic!("it waits"), &|| ());
        let (_, rest) = match check {
            Ok(found) => found,
            Err(e) => {
                assert_eq!(e.kind(), ErrorKind::Command, "no sftp here: {e}");
                return;
            }
        };
        // What is still to come holds nothing either.
        drop(try_lock(&paths).unwrap().expect("free for the next check"));
        assert!(start.elapsed() < SHORT.hangs_after());
        let e = rest.desktops().unwrap().unwrap_err();
        assert!(e.to_string().starts_with("another stix hangs"), "{e}");
        let found = reports(&cfg, &paths, &SHORT).unwrap();
        assert!(found.desktops_error.is_some_and(|why| why.starts_with("another stix hangs")));
        assert!(start.elapsed() < 2 * SHORT.hangs_after() + 2 * SHORT.longest_hold() + SLACK);
        drop(desktops);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_check_that_hangs_is_named() {
        let (d, paths, held) = with_lock("lock-hangs");
        let start = Instant::now();
        let e = lock(&paths, &SHORT, &|_| ()).unwrap_err();
        assert!(start.elapsed() >= SHORT.hangs_after() && start.elapsed() < SHORT.hangs_after() + SLACK);
        assert_eq!(e.kind(), ErrorKind::Timeout);
        let me = std::process::id();
        assert_eq!(e.to_string(), format!("another stix hangs: the check of process {me} has not ended in 7 s"));
        let unknown = hangs(None, LIMITS.hangs_after()).to_string();
        assert_eq!(unknown, "another stix hangs: its check has not ended in 124 s");
        drop(held);
        fs::remove_dir_all(&d).unwrap();
    }

    /// Two others check in turns, each within its time, and together for longer than one may.
    #[test]
    fn others_that_take_turns_dont_hang() {
        let (d, paths, held) = with_lock("lock-turns");
        let turns = {
            thread::spawn(move || {
                for _ in 0..2 {
                    thread::sleep(Duration::from_secs(4));
                    // The next check, with no moment at which the lock is free.
                    note_check(&held.0);
                }
                thread::sleep(Duration::from_secs(1));
                drop(held);
            })
        };
        let start = Instant::now();
        lock(&paths, &SHORT, &|_| ()).unwrap();
        assert!(start.elapsed() > SHORT.hangs_after());
        turns.join().unwrap();
        fs::remove_dir_all(&d).unwrap();
    }

    /// The kernel hands a long list of locks out in pieces: while others lock files, an entry can
    /// be missing. The wait goes on all the same, and doesn't begin again.
    #[test]
    fn other_locks_dont_prolong_the_wait() {
        let (d, paths, held) = with_lock("lock-busy");
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let others: Vec<_> = (0..10)
            .map(|n| {
                let (done, d) = (done.clone(), d.clone());
                thread::spawn(move || {
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        let file = |i| fs::File::create(d.join(format!("other{n}_{i}"))).unwrap();
                        let many: Vec<_> = (0..40).map(file).collect();
                        many.iter().for_each(|f| f.lock().unwrap());
                        thread::sleep(Duration::from_millis(1));
                    }
                })
            })
            .collect();
        let start = Instant::now();
        let e = lock(&paths, &SHORT, &|_| ()).unwrap_err();
        let took = start.elapsed();
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        others.into_iter().for_each(|o| o.join().unwrap());
        assert!(took < SHORT.hangs_after() + SLACK, "{took:?}");
        assert!(e.to_string().contains(&format!("process {}", std::process::id())), "{e}");
        drop(held);
        fs::remove_dir_all(&d).unwrap();
    }

    /// A holder that never wrote its text, or that is late with it: neither is waited for longer
    /// than one check, or one check after the text.
    #[test]
    fn a_holder_that_writes_late_or_nothing_doesnt_prolong_the_wait() {
        for late in [None, Some(Duration::from_secs(2))] {
            let (d, paths, held) = with_lock(&format!("lock-late-{}", late.is_some()));
            fs::write(paths.cache.join(LOCK), "of the check before").unwrap();
            let start = Instant::now();
            let writes = late.map(|after| {
                let file = paths.cache.join(LOCK);
                thread::spawn(move || {
                    thread::sleep(after);
                    fs::write(file, "its own").unwrap();
                })
            });
            assert_eq!(lock(&paths, &SHORT, &|_| ()).unwrap_err().kind(), ErrorKind::Timeout);
            assert!(start.elapsed() < late.unwrap_or_default() + SHORT.hangs_after() + SLACK);
            writes.map(thread::JoinHandle::join);
            drop(held);
            fs::remove_dir_all(&d).unwrap();
        }
    }

    /// Links in the places that stix writes to. What they lead to is someone's, and stays.
    #[test]
    fn nothing_is_written_through_a_link_in_the_cache() {
        let d = tmp("links");
        let cache = d.join("cache");
        let paths = Paths { cache: cache.clone(), ..Paths::under(&d, None, None) };
        fs::create_dir_all(&cache).unwrap();
        let (mine, folder) = (d.join("mine"), d.join("folder"));
        fs::write(&mine, "precious").unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a"), "precious").unwrap();
        let link = |to: &Path, name: &str| std::os::unix::fs::symlink(to, cache.join(name)).unwrap();
        // The lock, on a file and on nothing.
        for to in [mine.clone(), d.join("gone")] {
            link(&to, LOCK);
            drop(lock(&paths, &SHORT, &|_| ()).unwrap());
            assert!(!cache.join(LOCK).is_symlink());
            fs::remove_file(cache.join(LOCK)).unwrap();
        }
        assert!(!d.join("gone").exists());
        // The records, and the files they are written through.
        for name in [".waits", ".waits.stix-tmp", "b.vitals"] {
            link(&mine, name);
        }
        write_small(&cache.join(".waits"), "x\n").unwrap();
        // The folders of the records, where the file of a server `a` would take the place of `a`.
        link(&folder, IDS);
        link(&folder, BAD);
        let inc = d.join("in");
        fs::create_dir(&inc).unwrap();
        let text = healthy().replace("end=1\n", "machine_id=0123456789abcdef0123456789abcdef\nend=1\n");
        for name in ["a", "b"] {
            drop_file(&inc, name, &text, MIN);
        }
        let plan = Plan { take: vec![listed("a"), listed("b")], ..Plan::default() };
        integrate(&inc, &cache, &plan, 0, 0).unwrap();
        assert!(cache.join(IDS).join("a").is_file() && !cache.join("b.vitals").is_symlink());
        assert_eq!(fs::read_to_string(&mine).unwrap(), "precious");
        assert_eq!(fs::read_to_string(folder.join("a")).unwrap(), "precious");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(&d).unwrap();
    }

    /// The other name of a hard link is someone's file too, and it keeps all that it holds.
    #[test]
    fn a_hard_link_in_the_locks_place_costs_no_file() {
        let d = tmp("hard");
        let paths = Paths { cache: d.join("cache"), ..Paths::under(&d, None, None) };
        fs::create_dir_all(&paths.cache).unwrap();
        let (mine, at) = (d.join("mine"), paths.cache.join(LOCK));
        let text = "precious\n".repeat(150);
        fs::write(&mine, &text).unwrap();
        fs::hard_link(&mine, &at).unwrap();
        drop(lock(&paths, &SHORT, &|_| ()).unwrap());
        assert_eq!(fs::read_to_string(&mine).unwrap(), text);
        assert_eq!(fs::read(&at).unwrap().len(), LINE);
        // A lock that is held stays held when its file gets a second name, as in a backup.
        let held = try_lock(&paths).unwrap().unwrap();
        fs::hard_link(&at, d.join("backup")).unwrap();
        assert!(try_lock(&paths).unwrap().is_none());
        drop(held);
        assert!(try_lock(&paths).unwrap().is_some());
        fs::remove_dir_all(&d).unwrap();
    }

    /// A program that is just being started has every open file of this process for a moment, the lock's too.
    #[test]
    fn a_program_that_starts_does_not_keep_the_lock() {
        let d = tmp("starting");
        let paths = Paths { cache: d.join("cache"), ..Paths::under(&d, None, None) };
        let done = AtomicBool::new(false);
        let kept = thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    while !done.load(Ordering::SeqCst) {
                        assert!(std::process::Command::new("true").status().unwrap().success());
                    }
                });
            }
            let kept = (0..3000).filter(|_| try_lock(&paths).unwrap().is_none()).count();
            done.store(true, Ordering::SeqCst);
            kept
        });
        assert_eq!(kept, 0, "times that the lock was still held after its end");
        fs::remove_dir_all(&d).unwrap();
    }

    /// What keeps stix from its lock for good is named, and stays.
    #[test]
    fn what_is_in_the_locks_way_is_named() {
        let d = tmp("in-the-way");
        let paths = Paths { cache: d.join("cache"), ..Paths::under(&d, None, None) };
        let at = paths.cache.join(LOCK);
        let why = || try_lock(&paths).unwrap_err().to_string();
        fs::create_dir_all(&at).unwrap();
        let folder = format!("locking {}: it is a folder, not a file; move it away", at.display());
        assert_eq!(why(), folder, "an empty one");
        fs::write(at.join("mine"), "").unwrap();
        assert_eq!(why(), folder);
        assert!(at.join("mine").exists());
        fs::remove_dir_all(&at).unwrap();
        // Another program has locked the cache folder, and a link is where the lock belongs.
        std::os::unix::fs::symlink("elsewhere", &at).unwrap();
        let other = Lock::on(fs::File::open(&paths.cache).unwrap()).unwrap().unwrap();
        assert!(why().ends_with("because another program locks its folder"), "{}", why());
        assert!(at.is_symlink());
        drop(other);
        assert!(try_lock(&paths).unwrap().is_some());
        // Without anything in the way, a lock on the folder is no matter.
        let _other = Lock::on(fs::File::open(&paths.cache).unwrap()).unwrap().unwrap();
        assert!(try_lock(&paths).unwrap().is_some());
        fs::remove_dir_all(&d).unwrap();
    }

    /// Many stix start at once where a link is: each gets its turn, and never two of them one.
    #[test]
    fn many_starts_on_a_link_take_turns() {
        const STARTS: usize = 12;
        let d = tmp("starts");
        let paths = Paths { cache: d.join("cache"), ..Paths::under(&d, None, None) };
        fs::create_dir_all(&paths.cache).unwrap();
        let (mine, at) = (d.join("mine"), paths.cache.join(LOCK));
        fs::write(&mine, "precious").unwrap();
        for round in 0..300 {
            let _ = fs::remove_file(&at);
            if round % 3 == 0 {
                fs::hard_link(&mine, &at).unwrap();
            } else {
                std::os::unix::fs::symlink(&mine, &at).unwrap();
            }
            let (inside, together) = (AtomicUsize::new(0), Barrier::new(STARTS));
            thread::scope(|s| {
                for _ in 0..STARTS {
                    s.spawn(|| {
                        together.wait();
                        let lock = loop {
                            if let Some(lock) = try_lock(&paths).unwrap() {
                                break lock;
                            }
                            thread::sleep(Duration::from_millis(1));
                        };
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0, "two have the lock, round {round}");
                        thread::sleep(Duration::from_micros(300));
                        inside.fetch_sub(1, Ordering::SeqCst);
                        drop(lock);
                    });
                }
            });
        }
        assert_eq!(fs::read_to_string(&mine).unwrap(), "precious");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_kernels_list_names_the_locks_holder() {
        let locks = "1: POSIX  ADVISORY  WRITE 7 fd:10:5678 0 EOF\n2: FLOCK  ADVISORY  WRITE 8 fd:01:5678 0 EOF\n\
                     3: FLOCK  ADVISORY  WRITE 1234 fd:10:5678 0 EOF\n4: FLOCK  ADVISORY  WRITE -1 00:23:9 0 EOF\n?\n";
        assert_eq!(lock_holder(locks, 0xfd10, 5678), Some(1234));
        assert_eq!(lock_holder(locks, 0xfd10, 5679), None);
        assert_eq!(lock_holder(locks, 0x23, 9), None, "a process that isn't in sight");
        // A minor number past 255 has its upper part elsewhere in the number.
        assert_eq!(lock_holder("1: FLOCK  ADVISORY  WRITE 5 103:1a2:3 0 EOF", 0x0011_03a2, 3), Some(5));
    }

    /// Opening a pipe waits for its other end, for ever.
    #[test]
    fn a_pipe_in_place_of_a_cache_file_is_a_damaged_one() {
        let d = tmp("pipe");
        let paths = Paths { cache: d.clone(), ..Paths::under(&d, None, None) };
        let pipe = |name: &str| {
            let path = d.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let _ = fs::remove_file(&path);
            assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
            path
        };
        for name in [".waits", ".future", ".bad/a", ".ids/a", ".waits.stix-tmp"] {
            let path = pipe(name);
            let plain = path.clone();
            let wrote = soon(name, move || {
                let _ = read_small(&path);
                write_small(&path, "x\n")
            });
            assert!(wrote.is_ok() && fs::read_to_string(&plain).unwrap() == "x\n", "{name}: a new one takes its place");
        }
        let path = pipe(".waits.stix-tmp").with_file_name(".waits");
        assert!(soon("the temp file", move || write_small(&path, "y\n")).is_ok());
        let path = pipe(".bad/a");
        assert_eq!(soon("bad", move || read_bad(&path)).unwrap().0, 1, "damaged, so a bad fetch was noted");
        let path = pipe(".ids/a");
        assert!(soon("ids", move || read_ids(&path)).unwrap().is_empty());
        let path = pipe("a.vitals");
        assert_eq!(soon("vitals", move || read_vitals(&path)).unwrap_err(), "not a regular file");
        pipe(".lock");
        let paths2 = paths.clone();
        assert!(soon("the lock", move || try_lock(&paths2).map(|l| l.is_some())).unwrap());
        fs::remove_dir_all(&d).unwrap();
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
        take_all(&d);
        let s = load_cache(&d, HubTime(SystemTime::now())).unwrap();
        assert_eq!(s.len(), 1);
        assert!(s[0].vitals.is_some() && s[0].unreadable.is_none());
        assert!(s[0].age >= 3 * MIN && s[0].age < 4 * MIN);
        fs::remove_dir_all(&d).unwrap();
    }

    /// Only against the hub's clock: a client whose clock is behind sees no future files.
    #[test]
    fn a_file_ahead_of_the_hubs_clock_is_noted() {
        let d = tmp("ahead");
        let paths = Paths { cache: d.clone(), ..Paths::under(&d, None, None) };
        let inc = d.join(INCOMING);
        let now = SystemTime::now();
        let ahead = |hub_now| {
            drop_file(&inc, "a", &healthy(), Duration::ZERO);
            let f = File::options().write(true).open(inc.join("a.vitals")).unwrap();
            f.set_modified(now + 12 * MIN).unwrap();
            let plan = Plan { take: vec![listed("a")], ..Plan::default() };
            let pulled = Pulled::Listed { plan, hub_now, unfinished: false };
            let s = take_in(pulled, &paths, &inc, now).unwrap().servers.remove(0);
            (s.age, s.ahead.as_secs().div_ceil(60))
        };
        assert_eq!(ahead(Some(HubTime(now))), (Duration::ZERO, 12));
        assert_eq!(ahead(Some(HubTime(now + 12 * MIN))).1, 0, "this client is behind, not the file ahead");
        assert_eq!(ahead(None).1, 12, "the hub's clock is unknown: this client's is left to go by");
        let away = Pulled::Failed(HubError::Unreachable("x".into()));
        let s = take_in(away, &paths, &inc, now).unwrap().servers.remove(0);
        assert!(s.ahead > 11 * MIN, "only this client's clock is left to go by");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn one_bad_fetch_keeps_the_good_copy_two_make_it_unreadable() {
        let d = tmp("bad");
        let inc = d.join(INCOMING);
        drop_file(&inc, "a", &healthy(), MIN);
        take_all(&d);
        let truncated = healthy().replace("end=1\n", "");
        drop_file(&inc, "a", &truncated, Duration::ZERO);
        take_all(&d);
        let s = load_cache(&d, HubTime(SystemTime::now())).unwrap();
        assert!(s[0].vitals.is_some(), "good copy kept");
        assert!(s[0].unreadable.is_none(), "one bad fetch is not enough");
        assert_eq!(s[0].broken_ago, None);
        let now = SystemTime::now();
        drop_file(&inc, "a", &truncated, 3 * MIN);
        take_all(&d);
        let s = load_cache(&d, HubTime(now)).unwrap();
        assert!(s[0].vitals.is_some());
        assert!((179..=181).contains(&s[0].broken_ago.unwrap()), "of the broken file: {:?}", s[0].broken_ago);
        assert!(s[0].age < 2 * MIN, "of the good copy: {:?}", s[0].age);
        let before = load_cache(&d, HubTime(now - 10 * MIN)).unwrap()[0].broken_ago.unwrap();
        assert!((-421..=-419).contains(&before), "dated ahead of the hub: {before}");
        assert_eq!(s[0].unreadable.as_deref(), Some("last line is not end=1 (incomplete upload)"));
        drop_file(&inc, "a", &healthy(), Duration::ZERO);
        take_all(&d);
        assert!(load_cache(&d, HubTime(SystemTime::now())).unwrap()[0].unreadable.is_none(), "a good file clears it");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_new_server_with_only_bad_files() {
        let d = tmp("newbad");
        let inc = d.join(INCOMING);
        drop_file(&inc, "b", "garbage", MIN);
        take_all(&d);
        assert!(load_cache(&d, HubTime(SystemTime::now())).unwrap().is_empty(), "first bad fetch waits");
        drop_file(&inc, "b", "garbage", MIN);
        take_all(&d);
        let s = load_cache(&d, HubTime(SystemTime::now())).unwrap();
        assert_eq!(s.len(), 1);
        assert!(s[0].vitals.is_none() && s[0].unreadable.is_some() && s[0].broken_ago.is_some());
        // Refused before it was copied: stix knows nothing of when it was written.
        let refused = Entry { refused: Some("too large".into()), ..listed("b") };
        integrate(&inc, &d, &Plan { take: vec![refused], ..Plan::default() }, 0, 0).unwrap();
        let s = load_cache(&d, HubTime(SystemTime::now())).unwrap();
        assert_eq!((s[0].unreadable.as_deref(), s[0].broken_ago), (Some("too large"), None));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn servers_gone_from_the_hub_are_dropped() {
        let d = tmp("gone");
        let inc = d.join(INCOMING);
        drop_file(&inc, "a", &healthy(), MIN);
        drop_file(&inc, "b", &healthy(), MIN);
        take_all(&d);
        drop_file(&inc, "a", &healthy(), MIN);
        take_all(&d);
        let names: Vec<_> = load_cache(&d, HubTime(SystemTime::now())).unwrap().into_iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["a".to_string()]);
        fs::remove_dir_all(&d).unwrap();
    }

    /// Everything in the folder `d` but the download folders: names, contents and times.
    fn state(d: &Path) -> Vec<(PathBuf, Vec<u8>, SystemTime)> {
        let mut out = Vec::new();
        for path in fs::read_dir(d).unwrap().map(|e| e.unwrap().path()) {
            if path.is_dir() && !path.starts_with(d.join(INCOMING)) {
                out.extend(state(&path));
            } else if path.is_file() {
                out.push((path.clone(), fs::read(&path).unwrap(), modified(&path).unwrap()));
            }
        }
        out.sort();
        out
    }

    /// The newest of each, and not a trace of it in the cache: no copy, no bad fetch, no order.
    #[test]
    fn newest_reports_are_read_and_nothing_is_kept() {
        let d = tmp("newest");
        let inc = d.join(INCOMING);
        for n in ["bad", "gone", "late", "new"] {
            drop_file(&inc, n, &healthy(), 60 * MIN);
        }
        take_all(&d);
        let before = state(&d);
        drop_file(&inc, "new", &healthy(), 3 * MIN);
        drop_file(&inc, "first", &healthy(), 3 * MIN);
        drop_file(&inc, "bad", "garbage", MIN);
        drop_file(&inc, "junk", "garbage", MIN);
        let now = SystemTime::now();
        let listing = || Plan {
            take: ["bad", "first", "junk", "new"].map(listed).into(),
            not_reached: vec!["late".into()],
            ..Plan::default()
        };
        let paths = Paths { cache: d.clone(), ..Paths::under(&d, None, None) };
        let minutes = |pulled| {
            let (found, error) = newest(pulled, &paths, &inc, now).unwrap();
            let age = |f: &Report| (f.name.clone(), (clock::epoch(now) - f.sent + 30).div_euclid(60));
            (found.iter().map(age).collect::<Vec<_>>(), error.is_some())
        };
        let want = |ages: &[(&str, i64)]| ages.iter().map(|(n, m)| ((*n).to_string(), *m)).collect::<Vec<_>>();
        let whole = |hub_now| Pulled::Listed { plan: listing(), hub_now, unfinished: true };
        let ages = want(&[("bad", 60), ("first", 3), ("late", 60), ("new", 3)]);
        assert_eq!(minutes(whole(Some(HubTime(now)))), (ages.clone(), false), "a bad or late one from the cache");
        assert_eq!(minutes(whole(None)), (ages, false), "the hub's clock is unknown");
        let (ahead, _) = minutes(whole(Some(HubTime(now + 10 * MIN))));
        assert_eq!(ahead[1], ("first".to_string(), 13), "by this client's clock");
        fs::remove_dir_all(&inc).unwrap();
        let away = Pulled::Failed(HubError::Unreachable("x".into()));
        let all = want(&[("bad", 60), ("gone", 60), ("late", 60), ("new", 60)]);
        assert_eq!(minutes(away), (all, true), "the last reports");
        assert_eq!(state(&d), before);
        fs::remove_dir_all(&d).unwrap();
    }

    /// A killed check's leftovers go at the start, and a check that fails leaves nothing.
    #[test]
    fn a_failed_check_leaves_no_download_behind() {
        let d = tmp("leftovers");
        let paths = Paths { cache: d.clone(), ..Paths::under(&d, None, None) };
        drop_file(&d.join(INCOMING), "a", &"x".repeat(70_000), MIN);
        // Not an address ssh can use, so sftp fails without touching the network.
        let cfg = parse_config("hub=host.invalid\n").unwrap();
        // An error where sftp isn't installed (a package build), an unreachable hub elsewhere.
        assert!(refresh(&cfg, &paths, SystemTime::now(), Ok(LIMITS), &|| ()).map_or(true, |f| f.hub_error.is_some()));
        assert!(!d.join(INCOMING).exists() && !d.join(format!("{INCOMING}.{}", std::process::id())).exists());
        fs::remove_dir_all(&d).unwrap();
    }

    /// The sftp of a stix that was killed still copies into that one's folder.
    #[test]
    fn a_copy_that_still_runs_stops_no_new_check() {
        let d = tmp("still");
        let old = d.join(format!("{INCOMING}.1"));
        fs::create_dir(&old).unwrap();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stop, into) = (done.clone(), old.clone());
        let copies = thread::spawn(move || {
            for i in 0_u64.. {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                let _ = fs::create_dir(&into); // Like a folder that couldn't be removed.
                let _ = fs::write(into.join(format!("s{}.vitals", i % 500)), "x");
            }
        });
        for _ in 0..300 {
            let new = download_folder(&d).unwrap();
            assert!(new != old && fs::read_dir(&new).unwrap().next().is_none());
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        copies.join().unwrap();
        download_folder(&d).unwrap();
        assert!(!old.exists() && !d.join(INCOMING).exists(), "gone at the next check");
        fs::remove_dir_all(&d).unwrap();
    }

    /// Copied before, then listed but too large, left out or late: never dropped.
    #[test]
    fn servers_not_copied_keep_their_good_copy() {
        let d = tmp("kept");
        let inc = d.join(INCOMING);
        for n in ["big", "late", "left", "gone"] {
            drop_file(&inc, n, &healthy(), MIN);
        }
        take_all(&d);
        // A bad copy an older stix kept, of any size.
        drop_file(&d.join(BAD), "big", &"x".repeat(70_000), MIN);
        let refused = |n: &str, why: &str| Entry { refused: Some(why.into()), ..listed(n) };
        let plan = Plan {
            take: vec![refused("big", "file larger than 65536 bytes")],
            left_out: vec!["left".into()],
            not_reached: vec!["late".into()],
            cut: false,
            no_paused: false,
            ..Plan::default()
        };
        let unreadable = || {
            integrate(&inc, &d, &plan, 0, 0).unwrap();
            let s = load_cache(&d, HubTime(SystemTime::now())).unwrap();
            assert!(s.iter().all(|c| c.vitals.is_some()));
            s.into_iter().map(|c| (c.name, c.unreadable)).collect::<Vec<_>>()
        };
        let names = ["big", "late", "left"].map(String::from);
        assert_eq!(unreadable(), names.clone().map(|n| (n, None)), "one bad fetch is not enough");
        assert!(!d.join(BAD).join("big.vitals").exists(), "the oversized copy is gone");
        let [big, late, left] = names.clone();
        assert_eq!(unreadable(), [(big, Some("file larger than 65536 bytes".into())), (late, None), (left, None)]);
        // Listed and copied once, but it never parsed.
        drop_file(&inc, "junk", "garbage", MIN);
        let left_out = vec!["big".into(), "left".into()];
        let plan = Plan {
            take: vec![listed("junk")],
            not_reached: vec!["late".into()],
            left_out,
            cut: false,
            no_paused: false,
            ..Plan::default()
        };
        integrate(&inc, &d, &plan, 0, 0).unwrap();
        let known: Vec<_> = known_servers(&d).unwrap().into_iter().map(|(n, p)| (n, p.turn, p.good)).collect();
        let [big, late, left] = names;
        assert_eq!(
            known,
            [
                (big, Turn::TooLarge, true),
                ("junk".into(), Turn::Bad, false),
                (late, Turn::NotReached(Reverse(3)), true),
                (left, Turn::Usual, true)
            ]
        );
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn unsafe_names_are_ignored() {
        for bad in ["", ".hidden", "-x", "a b", "a/b", "a;b"] {
            assert!(!safe_name(bad), "{bad}");
        }
        assert!(safe_name("node01.local") && safe_name("store01.lan"));
        let d = tmp("names");
        drop_file(&d.join(INCOMING), ".sneaky", &healthy(), MIN);
        assert!(vitals_names(&d.join(INCOMING)).unwrap().is_empty());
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
        assert_eq!(duplicate_of(&d, "gw02", t + 600).unwrap(), None, "one id");
        note_machine_id(&d, "gw02", b, t + 1200).unwrap();
        assert_eq!(duplicate_of(&d, "gw02", t + 1200).unwrap(), None, "a reinstall changes the id once");
        note_machine_id(&d, "gw02", a, t + 1800).unwrap();
        assert_eq!(
            duplicate_of(&d, "gw02", t + 1800).unwrap().as_deref(),
            Some("two machines report as gw02 (machine ids 01234567…, fedcba98…)")
        );
        assert_eq!(duplicate_of(&d, "gw02", t + 1800 + 25 * 3600).unwrap(), None, "clears a day after the last turn");
        assert_eq!(fs::read_to_string(d.join(IDS).join("gw02")).unwrap().lines().count(), 3);
        assert!(!valid_machine_id("0123"));
        assert!(!valid_machine_id("0123456789ABCDEF0123456789ABCDEF"));
        fs::remove_dir_all(&d).unwrap();
    }

    /// What stands in the way of a record: an empty folder goes, one with something in it stays,
    /// and either way no temp file is left.
    #[test]
    fn a_folder_where_a_record_belongs() {
        for name in [".waits", ".future"] {
            let d = std::env::temp_dir().join(format!("stix-record{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            let path = d.join(name);
            fs::create_dir_all(&path).unwrap();
            keep_record(&path, "x\n").unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), "x\n", "an empty folder is replaced");
            fs::remove_file(&path).unwrap();
            fs::create_dir(&path).unwrap();
            fs::write(path.join("kept"), "y").unwrap();
            assert!(keep_record(&path, "x\n").is_err());
            assert!(keep_record(&path, "").is_err());
            assert_eq!(fs::read_to_string(path.join("kept")).unwrap(), "y");
            let left: Vec<_> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name()).collect();
            assert_eq!(left, [name], "no temp file");
            // A link to a folder is a file here: replaced, and the folder untouched.
            let link = d.join(".link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            keep_record(&link, "x\n").unwrap();
            assert!(!link.is_symlink() && path.join("kept").exists());
            fs::remove_dir_all(&d).unwrap();
        }
    }
}
