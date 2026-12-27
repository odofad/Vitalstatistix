//! The drawing on the splash: a heartbeat on a line. All of it is here, so another drawing only
//! changes this file.

/// Which drawing the terminal can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    Braille,
    /// For the Linux console, whose fonts have no braille.
    HalfBlocks,
    /// Without UTF-8.
    None,
}

impl Art {
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        Self::choose([&var("LC_ALL"), &var("LC_CTYPE"), &var("LANG")], &var("TERM"))
    }

    /// The first of the three variables that is set names the locale, as for every program.
    fn choose(locale: [&str; 3], term: &str) -> Self {
        let locale = locale.into_iter().find(|l| !l.is_empty()).unwrap_or_default().to_lowercase();
        if !locale.contains("utf-8") && !locale.contains("utf8") {
            Self::None
        } else if term == "linux" {
            Self::HalfBlocks
        } else {
            Self::Braille
        }
    }

    pub fn lines(self) -> &'static [&'static str] {
        match self {
            Self::Braille => &BRAILLE,
            Self::HalfBlocks => &HALF_BLOCKS,
            Self::None => &[],
        }
    }
}

const BRAILLE: [&str; 14] = [
    "                            ⣀",
    "                            ⣿",
    "                           ⢰⢿⡀",
    "                           ⣸⠈⡇",
    "                           ⡏ ⡇",
    "                          ⢠⠇ ⢻",
    "                          ⢸  ⢸            ⣀⣀",
    "                ⣀⣀        ⡟  ⠘⡇        ⢀⣴⠟⠋⠙⠻⣦⡀",
    "             ⣀⣴⠾⠋⠙⠳⣦⣀    ⢠⡇   ⡇     ⣀⣠⡶⠟⠁    ⠈⠻⢶⣄⣀",
    "⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠋⠁    ⠈⠙⠛⠛⠛⢷⣸    ⢻  ⡟⠛⠛⠋⠉          ⠉⠙⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛",
    "                        ⠈⠛    ⢸ ⢸⠃",
    "                         ⠘    ⠸⡆⡞",
    "                               ⣷⠇",
    "                               ⠿",
];

const HALF_BLOCKS: [&str; 13] = [
    "                            █",
    "                           ▄█",
    "                           █▀█",
    "                           █ █",
    "                          ▄█ █",
    "                          █  █",
    "                          █  ▀█        ▄▄▀▀▀▀█▄",
    "             ▄▄█▀▀█▄▄    ▄█   █      ▄█▀      ▀█▄",
    "▀▀▀▀▀▀▀▀▀▀▀▀▀▀      ▀▀▀▀██    █  █▀▀▀▀          ▀▀▀▀▀▀▀▀▀▀▀▀▀▀",
    "                         ▀    █ █▀",
    "                         ▀    ▀██",
    "                               █▀",
    "                               ▀",
];

#[cfg(test)]
mod tests {
    use super::super::widgets::width;
    use super::*;

    #[test]
    fn the_locale_and_the_terminal_choose_the_drawing() {
        use Art::{Braille, HalfBlocks, None};
        for (locale, term, want) in [
            (["", "", "en_ZA.UTF-8"], "xterm-256color", Braille),
            (["", "", "C.utf8"], "tmux-256color", Braille),
            (["", "", "en_ZA.UTF-8"], "linux", HalfBlocks),
            (["C", "", "en_ZA.UTF-8"], "xterm", None),
            (["", "POSIX", "en_ZA.UTF-8"], "xterm", None),
            (["", "en_ZA.UTF-8", "C"], "xterm", Braille),
            (["", "", ""], "xterm", None),
            (["", "", "en_ZA.ISO-8859-1"], "linux", None),
        ] {
            assert_eq!(Art::choose(locale, term), want, "{locale:?} {term}");
        }
    }

    /// Each character takes one column, and each drawing uses only its own.
    #[test]
    fn the_drawings_are_as_wide_as_they_look() {
        for (art, own) in [(Art::Braille, '\u{2800}'..='\u{28ff}'), (Art::HalfBlocks, '\u{2580}'..='\u{2588}')] {
            for line in art.lines() {
                assert_eq!(width(line), line.chars().count(), "{line}");
                assert!(line.chars().all(|c| c == ' ' || own.contains(&c)), "{line}");
            }
        }
    }
}
