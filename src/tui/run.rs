//! The terminal loop: draw, read keys, and run checks in a background thread so a
//! slow or unreachable hub (up to the fetch's timeout) never freezes the screen.

use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use ratatui::crossterm::event::{self, Event, KeyEventKind};

use super::app::{Action, App};
use super::view::draw;
use super::REFRESH;
use crate::check::{self, Check};
use crate::clock::{self, Local};
use crate::error::{Error, ErrorKind, Result};
use crate::fetch::{self, Config, Paths};

/// `stix`: the dashboard, until `q`.
///
/// # Errors
/// No config (run `stix setup client` first), or the terminal failing.
pub fn run() -> Result<()> {
    let paths = check::paths_from_env()?;
    let cfg = fetch::load_config(&paths)?;
    let mut app = App::new(&cfg.hub, Local { offset: clock::local_offset() }, clock::epoch(SystemTime::now()));
    let mut terminal = ratatui::init();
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

fn event_loop(terminal: &mut ratatui::DefaultTerminal, app: &mut App, cfg: &Config, paths: &Paths) -> Result<()> {
    let mut pending = Some(start(cfg, paths));
    app.refreshing = true;
    let mut last_start = Instant::now();
    loop {
        if let Some(rx) = &pending {
            if let Ok(done) = rx.try_recv() {
                match done {
                    Ok(c) => app.set_check(&c),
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
        app.now = clock::epoch(SystemTime::now());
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
            Some(Action::Refresh) if pending.is_none() => {
                pending = Some(start(cfg, paths));
                app.refreshing = true;
                last_start = Instant::now();
            }
            _ => {}
        }
    }
}
