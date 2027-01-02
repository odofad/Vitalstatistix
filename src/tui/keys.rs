//! Keys, one handler per screen (README "Keys", the same as Magvault's: Esc back,
//! q quit on the main screen only, F1 or ? help). Ctrl-C quits from everywhere; `run` sees to that.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::app::{Action, App, Message, Pane, Screen};
use super::marks::Mark;
use crate::side::Side;

/// Rows a PgUp / PgDn moves.
const PAGE: usize = 20;

impl App {
    /// Handles one key press.
    pub fn on_key(&mut self, k: KeyEvent) -> Option<Action> {
        self.message = None;
        // The ping overlay sits on top of everything: any key closes it.
        if self.ping.is_some() {
            self.ping = None;
            return None;
        }
        if self.confirm_clear {
            self.confirm_clear = false;
            return matches!(k.code, KeyCode::Char('y' | 'Y')).then_some(Action::ClearLog);
        }
        if matches!(k.code, KeyCode::F(1) | KeyCode::Char('?')) && self.screen != Screen::Help {
            if self.screen != Screen::About {
                self.help_back = self.screen;
            }
            self.open(Screen::Help);
            return None;
        }
        match self.screen {
            Screen::Dashboard => self.dashboard_key(k),
            Screen::Detail => self.page_key(k, Screen::Dashboard),
            Screen::Help => {
                if k.code == KeyCode::Char('a') {
                    self.open(Screen::About);
                    return None;
                }
                self.page_key(k, self.help_back)
            }
            Screen::About => self.page_key(k, Screen::Help),
            Screen::Log => match k.code {
                KeyCode::Char('c') => {
                    self.confirm_clear = true;
                    None
                }
                KeyCode::Char('e') => Some(Action::ExportLog),
                KeyCode::Char(c @ ('1' | '2')) => {
                    self.open_side(c);
                    None
                }
                _ => self.page_key(k, Screen::Dashboard),
            },
        }
    }

    /// Opens a screen at its top.
    pub fn open(&mut self, s: Screen) {
        self.screen = s;
        self.scroll = 0;
        self.message = None;
    }

    fn dashboard_key(&mut self, k: KeyEvent) -> Option<Action> {
        match k.code {
            KeyCode::Char('q') => Some(Action::Quit),
            KeyCode::Char('r') => Some(Action::Refresh),
            KeyCode::Tab | KeyCode::Left | KeyCode::Right | KeyCode::BackTab => {
                self.switch_pane();
                None
            }
            KeyCode::Up => {
                self.select(self.selection(self.pane()).saturating_sub(1));
                None
            }
            KeyCode::Down => {
                self.select(self.selection(self.pane()) + 1);
                None
            }
            KeyCode::Home => {
                self.select(0);
                None
            }
            KeyCode::Enter | KeyCode::Char('d') => {
                if let Some(name) = self.selected_machine() {
                    self.detail = Some(name);
                    self.open(Screen::Detail);
                }
                None
            }
            KeyCode::Char('p') if self.pane() == Pane::Servers => self.ping_selected(),
            KeyCode::Char('l' | 'L') => {
                self.open(Screen::Log);
                Some(Action::LoadLog)
            }
            KeyCode::Char(c @ ('1' | '2')) => {
                self.open_side(c);
                None
            }
            _ => None,
        }
    }

    /// `1` and `2`: the servers' and the desktops' page, for a client that reads both.
    fn open_side(&mut self, key: char) {
        if self.desktops.is_some() {
            self.side = if key == '1' { Side::Servers } else { Side::Desktops };
            self.open(Screen::Dashboard);
        }
    }

    /// Scrolling and Esc on a page; `back` is where Esc goes.
    fn page_key(&mut self, k: KeyEvent, back: Screen) -> Option<Action> {
        match k.code {
            KeyCode::Esc => self.open(back),
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down => self.scroll += 1,
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(PAGE),
            KeyCode::PageDown => self.scroll += PAGE,
            KeyCode::Home => self.scroll = 0,
            KeyCode::End => self.scroll = usize::MAX / 2,
            KeyCode::Char('r') => return Some(Action::Refresh),
            KeyCode::Char('p') if self.screen == Screen::Detail => return self.ping_selected(),
            _ => {}
        }
        None
    }

    /// The machine under the cursor. For one without a file there is nothing to open or ping, and
    /// the last line says so.
    fn selected_machine(&mut self) -> Option<String> {
        let name = self.selected()?.to_string();
        let nothing = match self.desktops_open() {
            Some(d) => d.never.contains(&name).then(|| Message::new(Mark::NotYet, format!("{name} never reported"))),
            None => (self.no_file.contains(&name)).then(|| {
                let mark = if self.off_since(&name).is_some() { Mark::NotYet } else { Mark::Look };
                Message::new(mark, format!("{name} has no file on the hub"))
            }),
        };
        self.message = nothing;
        self.has_file(&name).then_some(name)
    }

    /// Ping the selected machine's first address.
    fn ping_selected(&mut self) -> Option<Action> {
        let name = if self.screen == Screen::Detail { self.detail.clone()? } else { self.selected_machine()? };
        if !self.has_file(&name) {
            return None;
        }
        let Some(ip) = self.address(&name) else {
            self.message = Some(Message::new(Mark::Look, format!("{name} reports no address to ping")));
            return None;
        };
        self.ping = Some(super::app::Ping { target: format!("{name} {ip}"), lines: Vec::new(), done: false });
        Some(Action::Ping(ip))
    }
}
