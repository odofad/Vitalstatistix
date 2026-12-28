//! The dashboard's colours, all of them, and how many of them a terminal gets. The drawing code
//! names what a colour is for; only this file knows which one that is.
//!
//! Everything is drawn in the exact colours, and [`suit`] then turns the finished screen into what
//! the terminal can show.

use ratatui::buffer::Buffer;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// One colour: the exact one, its number of the 256, and what stands in for it among the 16.
struct Shade {
    exact: Color,
    of_256: Color,
    of_16: Color,
}

const fn shade(red: u8, green: u8, blue: u8, of_256: u8, of_16: Color) -> Shade {
    Shade { exact: Color::Rgb(red, green, blue), of_256: Color::Indexed(of_256), of_16 }
}

/// The whole screen. The 16 colours leave this and the text to the terminal.
const GROUND: Shade = shade(0x14, 0x17, 0x1c, 234, Color::Reset);
/// Values and names.
const TEXT: Shade = shade(0xd6, 0xda, 0xe0, 253, Color::Reset);
/// Labels, hints, units, times and column heads.
const QUIET: Shade = shade(0x8b, 0x93, 0xa0, 246, Color::DarkGray);
/// Borders and rules, never text.
const LINE: Shade = shade(0x3d, 0x45, 0x51, 238, Color::DarkGray);
/// Where you are: the pane in use, what is happening now, the program's name.
const ACCENT: Shade = shade(0x6c, 0xb6, 0xc9, 74, Color::Cyan);
/// Done, safe, checked.
const GOOD: Shade = shade(0x7f, 0xc4, 0x7f, 114, Color::Green);
/// Needs a look.
const LOOK: Shade = shade(0xe5, 0xb4, 0x54, 179, Color::Yellow);
/// Failed or refused.
const STOP: Shade = shade(0xef, 0x6b, 0x73, 203, Color::Red);
/// Behind the selected row. None of the 16 is dark enough; bold and the mark do it there.
const BAR: Shade = shade(0x1d, 0x29, 0x37, 235, Color::Reset);

const ALL: [&Shade; 9] = [&GROUND, &TEXT, &QUIET, &LINE, &ACCENT, &GOOD, &LOOK, &STOP, &BAR];

/// How many colours the terminal shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Exact,
    Of256,
    Of16,
    NoColour,
}

impl Depth {
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        Self::choose(&var("NO_COLOR"), &var("TERM"), &var("COLORTERM"))
    }

    /// The rule, from the values of `NO_COLOR`, `TERM` and `COLORTERM`; empty is the same as not
    /// set. Over ssh only `TERM` arrives, so terminals known for exact colours are told by name.
    /// GNU screen passes `COLORTERM` on, but shows no exact colours.
    fn choose(no_color: &str, term: &str, colorterm: &str) -> Self {
        let named = ["alacritty", "foot", "wezterm", "xterm-ghostty", "xterm-kitty"];
        let exact = matches!(colorterm, "truecolor" | "24bit") || term.ends_with("-direct");
        if !no_color.is_empty() || matches!(term, "" | "dumb") {
            Self::NoColour
        } else if (exact || named.contains(&term)) && !term.starts_with("screen") {
            Self::Exact
        } else if term.contains("256color") {
            Self::Of256
        } else {
            Self::Of16
        }
    }
}

/// Gives every cell the ground and the text colour where nothing else was asked for, and turns
/// all colours into those of `depth`.
pub fn suit(screen: &mut Buffer, depth: Depth) {
    let turn = |asked: Color, otherwise: &Shade| {
        let shade = ALL.into_iter().find(|s| s.exact == asked).unwrap_or(otherwise);
        match depth {
            Depth::Exact => shade.exact,
            Depth::Of256 => shade.of_256,
            Depth::Of16 => shade.of_16,
            Depth::NoColour => Color::Reset,
        }
    };
    for cell in &mut screen.content {
        // The terminal's own ground is no colour to write with.
        let on_chip = depth == Depth::Of16 && cell.fg == GROUND.exact;
        cell.fg = if on_chip { Color::Black } else { turn(cell.fg, &TEXT) };
        cell.bg = turn(cell.bg, &GROUND);
    }
}

/// Values and names: the brightest thing on the screen.
pub fn text() -> Style {
    Style::new().fg(TEXT.exact)
}

/// Headings, and the keys in the last line.
pub fn strong() -> Style {
    text().bold()
}

/// The program's name in the header.
pub fn chip() -> Style {
    Style::new().fg(GROUND.exact).bg(ACCENT.exact).bold()
}

pub fn quiet() -> Style {
    Style::new().fg(QUIET.exact)
}

pub fn line() -> Style {
    Style::new().fg(LINE.exact)
}

pub fn accent() -> Style {
    Style::new().fg(ACCENT.exact)
}

pub fn good() -> Style {
    Style::new().fg(GOOD.exact)
}

pub fn look() -> Style {
    Style::new().fg(LOOK.exact)
}

pub fn stop() -> Style {
    Style::new().fg(STOP.exact)
}

/// `row` as the selected one: bold, on a bar `width` columns wide.
pub fn bar(mut row: Line<'static>, width: usize) -> Line<'static> {
    row.spans.push(Span::raw(" ".repeat(width.saturating_sub(row.width()))));
    let style = Style::new().bg(BAR.exact).bold();
    row.spans = row.spans.into_iter().map(|s| s.patch_style(style)).collect();
    row
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub const DEPTHS: [Depth; 4] = [Depth::Exact, Depth::Of256, Depth::Of16, Depth::NoColour];

    /// The colours that may show at this depth.
    pub fn allowed(depth: Depth) -> Vec<Color> {
        let of = |s: &Shade| match depth {
            Depth::Exact => s.exact,
            Depth::Of256 => s.of_256,
            Depth::Of16 => s.of_16,
            Depth::NoColour => Color::Reset,
        };
        ALL.into_iter().map(of).chain((depth == Depth::Of16).then_some(Color::Black)).collect()
    }

    #[test]
    fn the_terminal_decides_the_colours() {
        use Depth::{Exact, NoColour, Of16, Of256};
        for (no_color, term, colorterm, want) in [
            ("", "xterm-256color", "truecolor", Exact),
            ("", "tmux-256color", "24bit", Exact),
            ("", "xterm-direct", "", Exact),
            ("", "xterm-kitty", "", Exact),
            ("", "xterm-256color", "", Of256),
            ("", "xterm-256color", "yes", Of256),
            ("", "screen-256color", "truecolor", Of256),
            ("", "screen", "truecolor", Of16),
            ("", "xterm", "", Of16),
            ("", "linux", "", Of16),
            ("", "dumb", "truecolor", NoColour),
            ("", "", "truecolor", NoColour),
            ("1", "xterm-256color", "truecolor", NoColour),
            ("0", "xterm-256color", "", NoColour),
        ] {
            assert_eq!(Depth::choose(no_color, term, colorterm), want, "{no_color:?} {term:?} {colorterm:?}");
        }
    }

    #[test]
    fn no_two_colours_are_the_same_where_there_are_enough() {
        for depth in [Depth::Exact, Depth::Of256] {
            let mut colours = allowed(depth);
            colours.sort_by_key(|c| format!("{c:?}"));
            colours.dedup();
            assert_eq!(colours.len(), ALL.len(), "{depth:?}");
        }
    }

    #[test]
    fn a_bar_fills_its_row() {
        let row = bar(Line::from(vec![Span::raw("▶ "), Span::styled("a", good())]), 10);
        assert_eq!(row.width(), 10);
        assert!(row.spans.iter().all(|s| s.style.bg == Some(BAR.exact)));
        assert_eq!(row.spans[1].style.fg, Some(GOOD.exact), "it keeps its colours");
    }
}
