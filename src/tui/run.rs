//! The terminal loop: draw, take keys, and run checks. Keys are read and checks run in
//! background threads, so neither half a key sequence nor a slow or unreachable hub (up to the
//! fetch's timeout) freezes the screen.

use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use std::{io, panic};

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;

use super::app::{Action, App, Message};
use super::desktops::DesktopsPage;
use super::look::Depth;
use super::marks::Mark;
use super::pages;
use super::pulse::Art;
use super::schedule::{slept, Jump, Now, Schedule};
use super::splash::{self, Marker, Splash};
use super::view::{draw, fits};
use super::{AGAIN, REFRESH};
use crate::check::{self, Check};
use crate::clock::{self, Local};
use crate::desktops::Desktops;
use crate::error::{Error, ErrorKind, Result};
use crate::fetch::{self, Config, Paths};
use crate::signals::Signals;
use crate::{cmd, problemlog, setup, vitals};

/// `stix`: the dashboard, until `q` or Ctrl-C.
///
/// # Errors
/// No config (run `stix setup client` first), or the terminal failing.
pub fn run() -> Result<()> {
    let paths = check::paths_from_env()?;
    let cfg = fetch::load_config(&paths)?;
    let mut app = App::new(&cfg.hub, Local { offset: clock::local_offset() }, clock::epoch(SystemTime::now()));
    app.depth = Depth::from_env();
    app.desktops = cfg.desktops.is_some().then(DesktopsPage::default);
    // Without a usable name the header leaves it out.
    app.machine = setup::short_hostname().unwrap_or_default();
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(Error::new(
            ErrorKind::Command,
            "the dashboard needs a terminal; `stix status` gives the same answer as text",
        ));
    }
    let marker = Marker::of_this_sitting();
    let splash = (!marker.is_there()).then(|| (Art::from_env(), splash::LASTS, marker));
    dashboard(&mut app, &cfg, &paths, REFRESH, splash)
}

/// The splash, if there is one: which drawing, for how long, and where to note that it was seen.
pub(super) type First = Option<(Art, Duration, Marker)>;

/// The dashboard in its terminal, which is as before at the end, also when a signal ends stix.
pub(super) fn dashboard(app: &mut App, cfg: &Config, paths: &Paths, every: Duration, splash: First) -> Result<()> {
    let signals = Signals::listen()?;
    let done = in_terminal(|terminal| event_loop(terminal, app, cfg, paths, every, splash, &signals));
    // A check or a ping may still be at work.
    cmd::stop_all();
    signals.follow();
    done
}

/// Takes the terminal for `show`, and gives it back after it, also when it panics.
pub(super) fn in_terminal(show: impl FnOnce(&mut ratatui::DefaultTerminal) -> Result<()>) -> Result<()> {
    let mut terminal = ratatui::try_init().map_err(|e| term_err(&e))?;
    keep_the_screen_when_a_thread_stops();
    let res = show(&mut terminal);
    // `ratatui::restore` prints its error, and so does dropping `terminal`. With the terminal
    // gone, that print panics.
    let back = ratatui::try_restore().map_err(|e| term_err(&e));
    if back.is_err() {
        std::mem::forget(terminal);
    }
    res.and(back)
}

fn term_err(e: &io::Error) -> Error {
    Error::new(ErrorKind::Io, format!("terminal: {e}"))
}

/// ratatui gives the terminal back when any thread panics. In a background thread that would
/// wreck a dashboard that goes on, so only the calling thread's panics do that and are printed;
/// the dashboard says itself when a check or a ping was lost. What the thread's panic said is
/// kept in [`LAST_WORDS`] for that.
fn keep_the_screen_when_a_thread_stops() {
    let screen = thread::current().id();
    let hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if thread::current().id() == screen {
            hook(info);
            return;
        }
        let what = info.payload();
        let what = what.downcast_ref::<String>().map(String::as_str).or_else(|| what.downcast_ref::<&str>().copied());
        let place = info.location().map_or(String::new(), |l| place(l.file(), l.line()));
        LAST_WORDS.set(last_words(&place, what.unwrap_or_default()));
    }));
}

thread_local! {
    /// What this thread's panic said, and where.
    static LAST_WORDS: Cell<String> = const { Cell::new(String::new()) };
}

/// `src/pull.rs:7`. Of a long path, like one into a crate, the last three parts.
fn place(file: &str, line: u32) -> String {
    let parts: Vec<&str> = file.split('/').collect();
    format!("{}:{line}", parts[parts.len().saturating_sub(3)..].join("/"))
}

/// Stands in for a panic without a text.
const NO_MESSAGE: &str = "no message";

/// One line for the screen. A panic can quote anything, a server's text included, so it is
/// cleaned and cut like a value from a file.
fn last_words(place: &str, what: &str) -> String {
    let what = vitals::clean_value(&what.replace('\n', " "));
    let what = match what.trim() {
        "" => NO_MESSAGE,
        said => said,
    };
    format!("({place}): {}", what.chars().take(vitals::MAX_RECORD_CHARS).collect::<String>())
}

/// Why a thread sends no more: it has ended by itself.
const NOTHING_MORE: &str = "without an answer";

/// What a background thread did: its answer, or why it stopped without one.
type Answer<T> = std::result::Result<T, String>;

/// Runs `work` in a thread of its own. What it tells is sent, and so is the panic that ended it; the
/// receiver is cut off when it is done.
fn background<T: Send + 'static>(work: impl FnOnce(&dyn Fn(T)) + Send + 'static) -> Receiver<Answer<T>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let tell = |answer| _ = tx.send(Ok(answer));
        if panic::catch_unwind(panic::AssertUnwindSafe(|| work(&tell))).is_err() {
            let _ = tx.send(Err(LAST_WORDS.take()));
        }
    });
    rx
}

/// What a check found, in the order in which it comes.
enum Found {
    Servers(Box<Check>),
    /// The hub wasn't reached, and there is another try.
    NotReached,
    /// Or why this computer could not do that part.
    Desktops(Result<Box<Desktops>>),
}

/// A check on its way.
type Checking = Receiver<Answer<Result<Found>>>;

/// A check. It tells of the servers as soon as they are known, and goes on with the desktops. Another one
/// follows soon if it doesn't reach the hub and the computer `just_woke`, or sleeps while it runs.
fn start(app: &mut App, cfg: &Config, paths: &Paths, just_woke: bool) -> Checking {
    app.check_started();
    let (cfg, paths) = (cfg.clone(), paths.clone());
    let (waits, read) = (app.waits_for_other.clone(), app.copies_read.clone());
    background(move |tell| {
        let waiting = |now| waits.store(now, Ordering::Relaxed);
        let from = Now::read();
        let another = || just_woke || slept(from, Now::read());
        let copies_read = || read.store(true, Ordering::Relaxed);
        match check::one_try(&cfg, &paths, &fetch::LIMITS, &waiting, &copies_read, &another) {
            Ok(None) => tell(Ok(Found::NotReached)),
            Ok(Some((check, rest))) => {
                tell(Ok(Found::Servers(Box::new(check))));
                if let Some(found) = rest.desktops() {
                    tell(Ok(Found::Desktops(found.map(Box::new))));
                }
            }
            Err(e) => tell(Err(e)),
        }
    })
}

/// `ping` in the background: 4 packets, 2 s each at most; its output, or why it failed.
fn start_ping(ip: std::net::IpAddr) -> Receiver<Answer<Vec<String>>> {
    background(move |tell| {
        let ip = ip.to_string();
        tell(match cmd::capture("ping", &["-n", "-c", "4", "-W", "2", &ip], None, cmd::SHORT) {
            Ok(r) => {
                let text = if r.stdout.trim().is_empty() { r.stderr } else { r.stdout };
                text.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect()
            }
            Err(e) => vec![format!("ping could not run: {e}")],
        });
    })
}

/// Export: the log as shown, to `~/stix-log-<date>-<time>.txt` (local time), never
/// over an existing file: the second one of a minute has `-2` after the time, and so on.
/// Gives the name it got.
fn export_log(app: &App) -> Result<String> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .ok_or_else(|| Error::new(ErrorKind::Io, "HOME is not set"))?;
    let stamp: String = app.local.date_time(app.now).chars().filter(char::is_ascii_digit).collect();
    let name = format!("stix-log-{}-{}", &stamp[..8.min(stamp.len())], &stamp[8.min(stamp.len())..]);
    write_new(Path::new(&home), &name, &pages::log_text(app)).map(|name| format!("~/{name}"))
}

/// How many exports of one minute there can be.
const EXPORTS: u32 = 99;

/// Writes `text` to a new file `<name>.txt` in `folder`, or `<name>-2.txt` and so on when that is
/// there. Gives the name it got.
fn write_new(folder: &Path, name: &str, text: &str) -> Result<String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut nth = 1;
    loop {
        let file = if nth == 1 { format!("{name}.txt") } else { format!("{name}-{nth}.txt") };
        let path = folder.join(&file);
        let failed = |e: io::Error| Error::new(ErrorKind::Io, format!("{}: {e}", path.display()));
        // `create_new` follows no link and opens nothing that is there.
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path) {
            Ok(mut f) => return f.write_all(text.as_bytes()).map(|()| file).map_err(failed),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && nth < EXPORTS => nth += 1,
            Err(e) => return Err(failed(e)),
        }
    }
}

/// Reads the log for the log page; a log that can't be read says why instead of
/// looking empty.
fn load_log(app: &mut App, paths: &Paths) {
    match problemlog::entries(&paths.log) {
        Ok(l) => app.log = l,
        Err(e) => {
            app.log.clear();
            app.message = Some(Message::new(Mark::Stop, format!("can't read the log: {e}")).about_check());
        }
    }
}

/// Does what a key asked for that needs files or tools.
fn perform(app: &mut App, paths: &Paths, a: Action, ping: &mut Option<Receiver<Answer<Vec<String>>>>) {
    match a {
        Action::LoadLog => load_log(app, paths),
        Action::ClearLog => {
            app.message = Some(match fetch::try_lock(paths) {
                Ok(None) => Message::new(Mark::Look, "a check is running; press c again in a moment").about_check(),
                Err(e) => Message::new(Mark::Stop, format!("could not clear the log: {e}")),
                Ok(Some(_lock)) => match problemlog::clear_keep_open(&paths.log) {
                    Ok(n) => Message::new(Mark::Good, format!("log cleared; {n} open problem(s) kept")),
                    Err(e) => Message::new(Mark::Stop, format!("could not clear the log: {e}")),
                },
            });
            load_log(app, paths);
            app.scroll = 0;
        }
        Action::ExportLog => {
            app.message = Some(match export_log(app) {
                Ok(p) => Message::new(Mark::Good, format!("exported to {p}")),
                Err(e) => Message::new(Mark::Stop, format!("could not export: {e}")),
            });
        }
        Action::Ping(ip) => *ping = Some(start_ping(ip)),
        Action::Quit | Action::Refresh => {}
    }
}

/// What a [`background`] thread sent; `None` while it works. The receiver is gone once the thread stopped.
fn sent<T>(rx: &mut Option<Receiver<Answer<T>>>) -> Option<Answer<T>> {
    match rx.as_ref()?.try_recv() {
        Ok(sent) => {
            if sent.is_err() {
                *rx = None;
            }
            Some(sent)
        }
        Err(TryRecvError::Disconnected) => {
            *rx = None;
            Some(Err(NOTHING_MORE.to_string()))
        }
        Err(TryRecvError::Empty) => None,
    }
}

/// Shows what the check found, or one line saying why there is nothing. After the servers it goes on with
/// the desktops; until that is done, the next one can't start.
///
/// Gives whether another one has to follow soon.
fn take_check(app: &mut App, paths: &Paths, pending: &mut Option<Checking>) -> bool {
    let Some(said) = sent(pending) else { return false };
    let again = matches!(said, Ok(Ok(Found::NotReached)));
    if app.refreshing {
        app.refreshing = false;
        app.local = Local { offset: clock::local_offset() };
        match said {
            Ok(Ok(Found::Servers(c))) => app.set_check(&c),
            Ok(Ok(Found::NotReached)) => {
                app.trying_again = true;
                // That it slept may not have been noticed here yet.
                app.asleep_since = app.asleep_since.or(Some(app.now));
                *pending = None;
            }
            Ok(Ok(Found::Desktops(_))) => {}
            Ok(Err(e)) => {
                app.sleep_is_over();
                app.error = Some(format!("could not check: {e}"));
                *pending = None;
            }
            Err(why) => {
                app.sleep_is_over();
                app.error = Some(format!("the check stopped {why}"));
            }
        }
    } else {
        match said {
            Ok(Ok(Found::Desktops(Ok(found)))) => app.set_desktops(&found),
            Ok(Ok(Found::Desktops(Err(e))) | Err(e)) => desktops_failed(app, &e.to_string()),
            Ok(Ok(Found::Servers(_) | Found::NotReached)) => {}
            // What it had to tell is there: only its end, or the panic that ended it, comes after.
            Err(why) if why == NOTHING_MORE => {}
            Err(why) => desktops_failed(app, &format!("the check stopped {why}")),
        }
    }
    if app.screen == super::app::Screen::Log {
        load_log(app, paths);
    }
    again
}

/// The desktops' part ended without an answer, for a reason on this computer. Their page goes on saying
/// so; the message is for who has the servers' page open.
fn desktops_failed(app: &mut App, why: &str) {
    let text = format!("desktops could not be read: {why}");
    app.message = Some(Message::new(Mark::Stop, text.clone()).about_check());
    if let Some(page) = &mut app.desktops {
        page.error = Some(text);
    }
}

/// Shows what ping printed.
fn take_ping(app: &mut App, ping: &mut Option<Receiver<Answer<Vec<String>>>>) {
    let Some(done) = sent(ping) else { return };
    *ping = None;
    if let Some(p) = &mut app.ping {
        p.lines = done.unwrap_or_else(|why| vec![format!("ping stopped {why}")]);
        p.done = true;
    }
}

/// How long the screen stays as it is when no key comes: the clock and a check that ended show
/// within that time.
const TICK: Duration = Duration::from_millis(250);
/// How many keys wait while the screen is drawn; more wait in the terminal.
const KEYS: usize = 64;

/// Reads the terminal in a thread of its own, the only one that may: `event::poll` and
/// `event::read` hold on to it until a whole event is there. After half a key sequence, or one
/// they don't know, that takes until the next key, whatever time limit they were given.
/// (`Terminal::clear` asks the terminal too, for its cursor, and would wait for this thread.)
///
/// The thread ends with the first error, which it sends, or when nobody listens any more. It may
/// still wait for a key when stix ends; nothing waits for it.
pub(super) fn read_keys() -> Receiver<io::Result<Event>> {
    let (tx, rx) = mpsc::sync_channel(KEYS);
    thread::spawn(move || loop {
        let read = event::read();
        let failed = read.is_err();
        if tx.send(read).is_err() || failed {
            return;
        }
    });
    rx
}

/// The next thing that the terminal sent; `None` after `wait` without one.
fn next_event(keys: &Receiver<io::Result<Event>>, wait: Duration) -> Result<Option<Event>> {
    match keys.recv_timeout(wait) {
        Ok(read) => read.map(Some).map_err(|e| term_err(&e)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => {
            Err(Error::new(ErrorKind::Io, "terminal: the keys can't be read any more"))
        }
    }
}

/// Whether `k` ends stix whatever is open: Ctrl-C does, and `q` where only the message about the
/// window's size shows, which says so.
fn quits(k: KeyEvent, area: Rect) -> bool {
    match k.code {
        KeyCode::Char('c') => k.modifiers.contains(KeyModifiers::CONTROL),
        KeyCode::Char('q') => !fits(area),
        _ => false,
    }
}

/// The time goes on. When the computer sleeps while the servers are being checked, or until a check is due or
/// nearly so, the machines stay as they were before it until that check has an answer. Not while only the
/// desktops are still being read: nothing that follows soon would end it.
///
/// Gives how long until the next check is due.
fn look_at_the_clock(app: &mut App, schedule: &mut Schedule, now: Now) -> Duration {
    let (left, jump) = schedule.left(now);
    match jump {
        Jump::Slept if app.refreshing || left <= AGAIN => app.asleep_since = app.asleep_since.or(Some(app.now)),
        Jump::Undone if !app.trying_again => app.sleep_is_over(),
        _ => {}
    }
    app.set_now(clock::epoch(now.clock));
    app.next_check = Some(clock::epoch(now.clock + left));
    left
}

/// Draws, takes keys and starts a check `every` so often, until `q`, Ctrl-C or a signal. Before the
/// dashboard comes the splash.
fn event_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    cfg: &Config,
    paths: &Paths,
    every: Duration,
    splash: First,
    signals: &Signals,
) -> Result<()> {
    let keys = read_keys();
    let mut ping: Option<Receiver<Answer<Vec<String>>>> = None;
    let mut pending = Some(start(app, cfg, paths, false));
    let mut schedule = Schedule::after(Now::read(), every);
    let (mut splash, mut unseen) =
        splash.map(|(art, lasts, marker)| (Splash::new(art, Instant::now(), lasts), marker)).unzip();
    loop {
        if take_check(app, paths, &mut pending) {
            schedule = Schedule::once_more(Now::read(), AGAIN);
        }
        take_ping(app, &mut ping);
        look_at_the_clock(app, &mut schedule, Now::read());
        let size = terminal.size().map_err(|e| term_err(&e))?;
        let area = Rect::new(0, 0, size.width, size.height);
        app.scroll = app.scroll.min(pages::max_scroll(app, area));
        let left = splash.as_ref().and_then(|s| s.left(Instant::now()));
        splash = splash.filter(|_| left.is_some());
        let drawn = terminal.draw(|f| match &splash {
            Some(s) => splash::draw(f, app, s),
            None => draw(f, app),
        });
        let drawn = drawn.map_err(|e| term_err(&e))?.area;
        if splash.is_some() && fits(drawn) {
            unseen.take().iter().for_each(Marker::leave);
        }
        let input = next_event(&keys, left.map_or(TICK, |left| left.min(TICK)))?;
        if signals.came().is_some() {
            return Ok(());
        }
        // Here, so that it can't take away a message that a key set and nobody saw yet.
        let now = Now::read();
        let due = look_at_the_clock(app, &mut schedule, now).is_zero();
        if pending.is_none() && due {
            pending = Some(start(app, cfg, paths, schedule.just_woke(now, AGAIN)));
            schedule = Schedule::after(Now::read(), every);
        }
        let Some(Event::Key(k)) = input else { continue };
        if k.kind != KeyEventKind::Press {
            continue;
        }
        if quits(k, area) {
            return Ok(());
        }
        // The keys act on what shows, and there that is only the message about the window's size.
        if !fits(area) {
            continue;
        }
        // The key that skips the splash does nothing else.
        if splash.take().is_some() {
            continue;
        }
        match app.on_key(k) {
            Some(Action::Quit) => return Ok(()),
            Some(Action::Refresh) => {
                if pending.is_none() {
                    pending = Some(start(app, cfg, paths, false));
                    schedule = Schedule::after(Now::read(), every);
                } else if !app.refreshing {
                    let text = "the desktops are still being read; press r again in a moment";
                    app.message = Some(Message::new(Mark::Now, text).about_check());
                }
            }
            Some(a) => perform(app, paths, a, &mut ping),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::app::Ping;
    use super::*;

    #[test]
    fn what_quits_from_everywhere() {
        let (whole, small) = (Rect::new(0, 0, 120, 36), Rect::new(0, 0, 119, 36));
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        for area in [whole, small] {
            assert!(quits(ctrl('c'), area));
            assert!([ctrl('d'), key(KeyCode::Char('c')), key(KeyCode::Esc)].into_iter().all(|k| !quits(k, area)));
        }
        assert!(quits(key(KeyCode::Char('q')), small) && !quits(key(KeyCode::Char('q')), whole));
    }

    /// A second export within a minute gets a name of its own, and nothing that is there changes.
    #[test]
    fn exports_never_overwrite() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let d = std::env::temp_dir().join(format!("stix-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(write_new(&d, "log", "one").unwrap(), "log.txt");
        assert_eq!(write_new(&d, "log", "two").unwrap(), "log-2.txt");
        symlink(d.join("elsewhere"), d.join("log-3.txt")).unwrap();
        assert_eq!(write_new(&d, "log", "three").unwrap(), "log-4.txt");
        for (file, text) in [("log.txt", "one"), ("log-2.txt", "two"), ("log-4.txt", "three")] {
            assert_eq!(std::fs::read_to_string(d.join(file)).unwrap(), text);
            assert_eq!(std::fs::metadata(d.join(file)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(!d.join("elsewhere").exists(), "nothing is written through a link");
        for n in 5..=EXPORTS {
            std::fs::write(d.join(format!("log-{n}.txt")), "").unwrap();
        }
        std::fs::remove_file(d.join("log-3.txt")).unwrap();
        assert_eq!(write_new(&d, "log", "last").unwrap(), "log-3.txt");
        let full = write_new(&d, "log", "none").unwrap_err().to_string();
        assert!(full.contains("log-99.txt") && full.contains("exists"), "{full}");
        assert!(write_new(&d.join("none"), "log", "").is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn dashboard() -> (App, Paths) {
        let paths = Paths::under(&std::env::temp_dir().join("stix-run-none"), None, None);
        (App { refreshing: true, ..App::new("10.0.0.1", Local { offset: 0 }, 0) }, paths)
    }

    /// The check's thread died: "refreshing" must not stay for ever and keep the next check away.
    #[test]
    fn a_lost_check_makes_room_for_the_next() {
        let (mut app, paths) = dashboard();
        let (tx, rx) = mpsc::channel::<Answer<Result<Found>>>();
        let mut pending = Some(rx);
        take_check(&mut app, &paths, &mut pending);
        assert!(pending.is_some() && app.refreshing && app.error.is_none(), "still working");
        drop(tx);
        take_check(&mut app, &paths, &mut pending);
        assert!(pending.is_none() && !app.refreshing);
        assert_eq!(app.error.as_deref(), Some("the check stopped without an answer"));
    }

    #[test]
    fn last_words_are_cleaned_and_cut() {
        assert_eq!(place("src/tui/run.rs", 7), "src/tui/run.rs:7");
        assert_eq!(place("/home/x/.cargo/registry/a-1.0/src/lib.rs", 7), "a-1.0/src/lib.rs:7");
        assert_eq!(last_words("a.rs:7", "one\ntwo\u{1b}[31m\u{202e}"), "(a.rs:7): one two[31m");
        assert_eq!(last_words("a.rs:7", &format!("{}left == right\n", "\n \t".repeat(200))), "(a.rs:7): left == right");
        assert_eq!(last_words("a.rs:7", "\n"), "(a.rs:7): no message");
        assert_eq!(last_words("a.rs:7", &"é".repeat(500)).chars().count(), 10 + vitals::MAX_RECORD_CHARS);
    }

    const HOOK_TEST: &str = "STIX_HOOK_TEST";

    /// The hook belongs to the whole process, so this test runs in one of its own: itself again,
    /// with [`HOOK_TEST`] set.
    #[test]
    fn a_threads_panic_is_shown_and_leaves_the_screen_alone() {
        if std::env::var_os(HOOK_TEST).is_none() {
            let me = "tui::run::tests::a_threads_panic_is_shown_and_leaves_the_screen_alone";
            let exe = std::env::current_exe().unwrap();
            let out = std::process::Command::new(exe)
                .args(["--exact", me, "--nocapture"])
                .env(HOOK_TEST, "1")
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && text.contains("1 passed"),
                "{text}{}",
                String::from_utf8_lossy(&out.stderr)
            );
            return;
        }
        // Stands in for ratatui's hook, which gives the terminal back.
        static GIVEN_BACK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let given_back = || GIVEN_BACK.load(std::sync::atomic::Ordering::SeqCst);
        panic::set_hook(Box::new(|_| {
            GIVEN_BACK.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        keep_the_screen_when_a_thread_stops();
        let (mut app, paths) = dashboard();
        let mut pending = Some(background(|_| panic!("no {} here", "disk")));
        while pending.is_some() {
            take_check(&mut app, &paths, &mut pending);
            thread::sleep(Duration::from_millis(5));
        }
        let error = app.error.unwrap();
        assert!(
            error.starts_with("the check stopped (src/tui/run.rs:") && error.ends_with("): no disk here"),
            "{error}"
        );
        assert_eq!(given_back(), 0, "the dashboard goes on");
        assert!(panic::catch_unwind(|| panic!("the screen's own")).is_err());
        assert_eq!(given_back(), 1);
    }

    #[test]
    fn a_failed_check_says_why() {
        let (mut app, paths) = dashboard();
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Err(Error::new(ErrorKind::Io, "disk full")))).unwrap();
        let mut pending = Some(rx);
        take_check(&mut app, &paths, &mut pending);
        assert!(pending.is_none() && !app.refreshing);
        assert!(app.error.unwrap().starts_with("could not check: "));
    }

    /// The computer slept for eight hours, and the check after that doesn't reach the hub at first.
    #[test]
    fn a_check_that_has_another_try_leaves_all_as_it_was() {
        const EVERY: Duration = Duration::from_secs(600);
        const SLEPT: Duration = Duration::from_secs(8 * 3600);
        let (mut app, paths) = dashboard();
        let check = crate::tui::mockups::sample();
        let mut now = Now { clock: check.at, awake: Instant::now() };
        let mut schedule = Schedule::after(now, EVERY);
        look_at_the_clock(&mut app, &mut schedule, now);
        app.set_check(&check);
        let states = |a: &App| a.servers.iter().map(|s| a.condition(s)).collect::<Vec<_>>();
        let before = states(&app);
        let fresh = before.iter().filter(|(_, word)| *word == "fresh").count();
        assert!(fresh > 0);
        now.clock += SLEPT;
        assert!(look_at_the_clock(&mut app, &mut schedule, now).is_zero() && schedule.just_woke(now, AGAIN));
        // Nobody knows better yet, and nothing says that it is so now.
        let kept: Vec<_> =
            before.iter().map(|s| if s.1 == "fresh" { (Mark::NotYet, "was fresh") } else { *s }).collect();
        assert_eq!(states(&app), kept);

        app.check_started();
        let (tx, rx) = mpsc::channel();
        let mut pending = Some(rx);
        tx.send(Ok(Ok(Found::NotReached))).unwrap();
        assert!(take_check(&mut app, &paths, &mut pending));
        assert!(pending.is_none() && !app.refreshing && app.trying_again && app.hub_error.is_none());
        let mut schedule = Schedule::once_more(now, AGAIN);
        assert_eq!(look_at_the_clock(&mut app, &mut schedule, now), AGAIN);
        assert_eq!((states(&app), app.problems.len()), (kept, check.problems.len()));

        // Whatever the other try finds is the answer.
        let (tx, rx) = mpsc::channel();
        let mut pending = Some(rx);
        app.check_started();
        let gone = crate::fetch::HubError::Unreachable("no route".into());
        let fetched = fetch::Fetched { hub_error: Some(gone), ..check.fetched };
        let later = Check { fetched, at: now.clock, ..crate::tui::mockups::sample() };
        tx.send(Ok(Ok(Found::Servers(Box::new(later))))).unwrap();
        take_check(&mut app, &paths, &mut pending);
        assert!(!app.trying_again && app.asleep_since.is_none() && app.hub_error.is_some());
        assert_eq!(app.judged_at(), app.now);
    }

    /// A sleep that falls into a check counts for it, noticed by the screen first or not. A short one that is
    /// over long before the next check holds nothing up, and nor does a clock that was set ahead and back.
    #[test]
    fn which_sleeps_keep_the_page_as_it_was() {
        const EVERY: Duration = Duration::from_secs(600);
        let (mut app, paths) = dashboard();
        let mut now = Now::read();
        let mut schedule = Schedule::after(now, EVERY);
        look_at_the_clock(&mut app, &mut schedule, now);
        let asleep = app.now;
        // The servers are known, and the desktops are still being read.
        let (tx, rx) = mpsc::channel();
        let mut pending = Some(rx);
        app.check_started();
        tx.send(Ok(Ok(Found::Servers(Box::new(crate::tui::mockups::sample()))))).unwrap();
        take_check(&mut app, &paths, &mut pending);
        assert!(pending.is_some() && !app.refreshing);
        now.clock += Duration::from_secs(120);
        look_at_the_clock(&mut app, &mut schedule, now);
        assert_eq!(app.asleep_since, None);
        app.check_started();
        now.clock += Duration::from_secs(120);
        look_at_the_clock(&mut app, &mut schedule, now);
        assert_eq!(app.asleep_since, Some(asleep + 120));
        now.clock -= Duration::from_secs(240);
        look_at_the_clock(&mut app, &mut schedule, now);
        assert_eq!((app.asleep_since, app.now), (None, asleep), "it was none");

        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Ok(Found::NotReached))).unwrap();
        assert!(take_check(&mut app, &paths, &mut Some(rx)));
        assert_eq!(app.asleep_since, Some(asleep));
    }

    /// The servers are shown as soon as they are known. The check goes on with the desktops, and only
    /// its end makes room for the next one.
    #[test]
    fn the_servers_are_shown_before_the_desktops_are_read() {
        for (end, says) in [(None, None), (Some("(here): oops"), Some("desktops could not be read: the check stopped"))]
        {
            let (mut app, paths) = dashboard();
            let (tx, rx) = mpsc::channel();
            let mut pending = Some(rx);
            tx.send(Ok(Ok(Found::Servers(Box::new(crate::tui::mockups::sample()))))).unwrap();
            take_check(&mut app, &paths, &mut pending);
            assert!(!app.refreshing && !app.servers.is_empty() && app.error.is_none());
            take_check(&mut app, &paths, &mut pending);
            assert!(pending.is_some() && app.message.is_none(), "still busy with the desktops");
            if let Some(why) = end {
                tx.send(Err(why.to_string())).unwrap();
            }
            drop(tx);
            take_check(&mut app, &paths, &mut pending);
            assert!(pending.is_none() && app.error.is_none(), "what is known of the servers stands");
            let message = app.message.map(|m| m.text);
            assert_eq!(message.is_some(), says.is_some());
            assert!(message.unwrap_or_default().starts_with(says.unwrap_or_default()));
        }
    }

    /// What comes of the desktops after the servers goes to their page: the answer, or why there is none.
    #[test]
    fn the_desktops_come_after_the_servers() {
        let (mut app, paths) = dashboard();
        app.desktops = Some(DesktopsPage::default());
        let (tx, rx) = mpsc::channel();
        let mut pending = Some(rx);
        let servers = || Ok(Ok(Found::Servers(Box::new(crate::tui::mockups::sample()))));
        tx.send(servers()).unwrap();
        take_check(&mut app, &paths, &mut pending);
        assert!(app.desktops.as_ref().is_some_and(|d| !d.answered));
        tx.send(Ok(Ok(Found::Desktops(Ok(Box::new(crate::tui::mockups::sample_desktops())))))).unwrap();
        take_check(&mut app, &paths, &mut pending);
        assert_eq!(app.desktops.as_ref().unwrap().rows.len(), 5);
        assert!(pending.is_some(), "until its end");
        app.refreshing = true;
        tx.send(servers()).unwrap();
        tx.send(Ok(Ok(Found::Desktops(Err(Error::new(ErrorKind::Io, "disk full")))))).unwrap();
        take_check(&mut app, &paths, &mut pending);
        take_check(&mut app, &paths, &mut pending);
        let page = app.desktops.unwrap();
        assert_eq!(page.error.as_deref(), Some("desktops could not be read: disk full"));
        assert_eq!((page.rows.len(), app.message.unwrap().text), (5, page.error.unwrap()));
    }

    #[test]
    fn keys_that_can_no_longer_be_read_end_the_dashboard() {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Event::FocusGained)).unwrap();
        tx.send(Err(io::Error::other("gone"))).unwrap();
        assert_eq!(next_event(&rx, TICK).unwrap(), Some(Event::FocusGained));
        assert_eq!(next_event(&rx, TICK).unwrap_err().to_string(), "terminal: gone");
        assert_eq!(next_event(&rx, TICK).unwrap(), None, "none yet");
        drop(tx);
        assert!(next_event(&rx, TICK).unwrap_err().to_string().contains("can't be read"));
    }

    #[test]
    fn a_lost_ping_ends_too() {
        let (mut app, _) = dashboard();
        app.ping = Some(Ping { target: "a".into(), lines: Vec::new(), done: false });
        let (tx, rx) = mpsc::channel();
        drop(tx);
        let mut ping = Some(rx);
        take_ping(&mut app, &mut ping);
        let p = app.ping.unwrap();
        assert!(ping.is_none() && p.done);
        assert_eq!(p.lines, ["ping stopped without an answer"]);
    }
}
