//! The marks in front of a state's word, all of them. A mark never stands without its word (or,
//! for [`Mark::NoValue`], its label), so a screen without colours says the same.

use ratatui::style::Style;
use ratatui::text::Span;

use super::look;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Done or checked.
    Good,
    /// Happening now.
    Now,
    /// Connected now: the only one that shares its sign, as what it says is good and is now.
    Live,
    NotYet,
    /// Needs a look.
    Look,
    /// Failed or refused.
    Stop,
    /// The selected row.
    Selected,
    NoValue,
}

/// The columns that a mark and the space after it take.
pub const WIDTH: usize = 2;

impl Mark {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Good => "✓",
            Self::Now | Self::Live => "●",
            Self::NotYet => "○",
            Self::Look => "!",
            Self::Stop => "✖",
            Self::Selected => "▶",
            Self::NoValue => "—",
        }
    }

    pub fn style(self) -> Style {
        match self {
            Self::Good | Self::Live => look::good(),
            Self::Now => look::accent(),
            Self::NotYet | Self::NoValue => look::quiet(),
            Self::Look => look::look(),
            Self::Stop => look::stop(),
            Self::Selected => look::text(),
        }
    }

    /// The mark and its word, in the mark's colour.
    pub fn with(self, word: &str) -> Span<'static> {
        Span::styled(format!("{} {word}", self.symbol()), self.style())
    }

    /// More of a text that began with the mark, on the next line: under the word.
    pub fn goes_on(self, text: &str) -> Span<'static> {
        Span::styled(format!("{}{text}", " ".repeat(WIDTH)), self.style())
    }

    /// The mark alone, where a label says what it is about.
    pub fn alone(self) -> Span<'static> {
        Span::styled(self.symbol(), self.style())
    }
}

/// How much of `text` is a mark and its space: the next line of the same text starts under its
/// word.
pub fn mark_len(text: &str) -> usize {
    use Mark::{Good, Look, NoValue, NotYet, Now, Stop};
    let starts = |m: Mark| text.strip_prefix(m.symbol()).is_some_and(|rest| rest.starts_with(' '));
    [Good, Look, NoValue, NotYet, Now, Stop].into_iter().find(|m| starts(*m)).map_or(0, |m| m.symbol().len() + 1)
}

/// What stands in front of a row of a list.
pub fn selected(on: bool) -> Span<'static> {
    if on {
        Mark::Selected.with("")
    } else {
        Span::raw(" ".repeat(WIDTH))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub const ALL: [Mark; 8] =
        [Mark::Good, Mark::Now, Mark::Live, Mark::NotYet, Mark::Look, Mark::Stop, Mark::Selected, Mark::NoValue];

    #[test]
    fn every_mark_is_one_column_wide() {
        for m in ALL {
            assert_eq!(Span::raw(m.symbol()).width(), WIDTH - 1, "{m:?}");
        }
        assert_eq!((selected(true).width(), selected(false).width()), (WIDTH, WIDTH));
    }
}
