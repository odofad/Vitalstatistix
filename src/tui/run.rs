//! The terminal loop: draw, read keys, and run checks in a background thread so a
//! slow or unreachable hub (up to the fetch's timeout) never freezes the screen.

use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use ratatui::crossterm::event::{self, Event, KeyEventKind};

use super::app::{Action, App};
use super::pages;
use super::view::draw;
use super::REFRESH;
use crate::check::{self, Check};
use crate::clock::{self, Local};
use crate::error::{Error, ErrorKind, Result};
use crate::fetch::{self, Config, Paths};
use crate::{cmd, problemlog};

/// `stix`: the dashboard, until `q`.
///
/// # Errors
/// No config (run `stix setup client` first), or the terminal failing.
pub fn run() -> Result<()> {
    let paths = check::paths_from_env()?;
    let cfg = fetch::load_config(&paths)?;
    let mut app = App::new(&cfg.hub, Local { offset: clock::local_offset() }, clock::epoch(SystemTime::now()));
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(Error::new(
            ErrorKind::Command,
            "the dashboard needs a terminal; `stix status` gives the same answer as text",
        ));
    }
    let mut terminal = ratatui::try_init().map_err(|e| term_err(&e))?;
    let res = event_loop(&mut terminal, &mut app, &cfg, &paths);
    ratatui::restore();
    res
}

fn term_err(e: &std::io::Error) -> Error {
    Error::new(ErrorKind::Io, format!("terminal: {e}"))
}

fn start(cfg: &Config, paths: &Paths) -> Receiver<Result<Check>> {
    let (tx, rx) = mpsc::channel();
    let (cfg, paths) = (cfg.clone(), paths.clone());
    thread::spawn(move || {
        let _ = tx.send(check::run(&cfg, &paths));
    });
    rx
}

/// `ping` in the background: 4 packets, 2 s each at most; its output, or why it failed.
fn start_ping(ip: std::net::IpAddr) -> Receiver<Vec<String>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let ip = ip.to_string();
        let lines = match cmd::capture("ping", &["-n", "-c", "4", "-W", "2", &ip], None, cmd::SHORT) {
            Ok(r) => {
                let text = if r.stdout.trim().is_empty() { r.stderr } else { r.stdout };
                text.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect()
            }
            Err(e) => vec![format!("ping could not run: {e}")],
        };
        let _ = tx.send(lines);
    });
    rx
}

/// Export: the log as shown, to `~/stix-log-<date>-<time>.txt` (local time), never
/// over an existing file.
fn export_log(app: &App) -> Result<String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .ok_or_else(|| Error::new(ErrorKind::Io, "HOME is not set"))?;
    let stamp: String = app.local.date_time(app.now).chars().filter(char::is_ascii_digit).collect();
    let name = format!("stix-log-{}-{}.txt", &stamp[..8.min(stamp.len())], &stamp[8.min(stamp.len())..]);
    let path = std::path::Path::new(&home).join(&name);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| Error::new(ErrorKind::Io, format!("{}: {e}", path.display())))?;
    f.write_all(pages::log_text(app).as_bytes())
        .map_err(|e| Error::new(ErrorKind::Io, format!("{}: {e}", path.display())))?;
    Ok(format!("~/{name}"))
}

/// Reads the log for the log page; a log that can't be read says why instead of
/// looking empty.
fn load_log(app: &mut App, paths: &Paths) {
    match problemlog::entries(&paths.log) {
        Ok(l) => app.log = l,
        Err(e) => {
            app.log.clear();
            app.message = Some(format!("can't read the log: {e}"));
        }
    }
}

/// Does what a key asked for that needs files or tools.
fn perform(app: &mut App, paths: &Paths, a: Action, ping: &mut Option<Receiver<Vec<String>>>) {
    match a {
        Action::LoadLog => load_log(app, paths),
        Action::ClearLog => {
            app.message = Some(match fetch::try_lock(paths) {
                Ok(None) => "a check is running; press c again in a moment".to_string(),
                Err(e) => format!("could not clear the log: {e}"),
                Ok(Some(_lock)) => match problemlog::clear_keep_open(&paths.log) {
                    Ok(n) => format!("log cleared; {n} open problem(s) kept"),
                    Err(e) => format!("could not clear the log: {e}"),
                },
            });
            load_log(app, paths);
            app.scroll = 0;
        }
        Action::ExportLog => {
            app.message = Some(match export_log(app) {
                Ok(p) => format!("exported to {p}"),
                Err(e) => format!("could not export: {e}"),
            });
        }
        Action::Ping(ip) => *ping = Some(start_ping(ip)),
        Action::Quit | Action::Refresh => {}
    }
}

fn event_loop(terminal: &mut ratatui::DefaultTerminal, app: &mut App, cfg: &Config, paths: &Paths) -> Result<()> {
    let mut ping: Option<Receiver<Vec<String>>> = None;
    let mut pending = Some(start(cfg, paths));
    app.refreshing = true;
    let mut last_start = Instant::now();
    loop {
        if let Some(rx) = &pending {
            if let Ok(done) = rx.try_recv() {
                match done {
                    Ok(c) => {
                        app.set_check(&c);
                        if app.screen == super::app::Screen::Log {
                            load_log(app, paths);
                        }
                    }
                    Err(e) => app.error = Some(format!("could not check: {e}")),
                }
                app.local = Local { offset: clock::local_offset() };
                app.refreshing = false;
                pending = None;
            }
        }
        if pending.is_none() && last_start.elapsed() >= REFRESH {
            pending = Some(start(cfg, paths));
            app.refreshing = true;
            last_start = Instant::now();
        }
        if let Some(rx) = &ping {
            if let Ok(lines) = rx.try_recv() {
                if let Some(p) = &mut app.ping {
                    p.lines = lines;
                    p.done = true;
                }
                ping = None;
            }
        }
        app.now = clock::epoch(SystemTime::now());
        let size = terminal.size().map_err(|e| term_err(&e))?;
        app.scroll = app.scroll.min(pages::max_scroll(app, ratatui::layout::Rect::new(0, 0, size.width, size.height)));
        terminal.draw(|f| draw(f, app)).map_err(|e| term_err(&e))?;
        if !event::poll(Duration::from_millis(250)).map_err(|e| term_err(&e))? {
            continue;
        }
        let Event::Key(k) = event::read().map_err(|e| term_err(&e))? else { continue };
        if k.kind != KeyEventKind::Press {
            continue;
        }
        match app.on_key(k) {
            Some(Action::Quit) => return Ok(()),
            Some(Action::Refresh) => {
                if pending.is_none() {
                    pending = Some(start(cfg, paths));
                    app.refreshing = true;
                    last_start = Instant::now();
                }
            }
            Some(a) => perform(app, paths, a, &mut ping),
            None => {}
        }
    }
}
