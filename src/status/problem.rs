//! A problem: its kind, what it is about, and how its line reads.

use std::fmt;

use crate::clock::Local;
use crate::since::Since;

/// Separator between app name and record in an APP problem's subject.
pub(super) const APP_SUBJECT_SEP: char = '|';

/// Declares [`ProblemKind`] and its names in one list, so a new kind can never be
/// left out of reading the log back.
macro_rules! problem_kinds {
    ($($kind:ident => $name:literal),+ $(,)?) => {
        /// Kinds of problem. A list has the serious ones first, each group in this order (see
        /// [`serious_first`]).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum ProblemKind {
            $($kind),+
        }

        impl ProblemKind {
            /// Upper-case name, as in the Problems list and the problem log.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(ProblemKind::$kind => $name),+
                }
            }

            /// The kind for an [`as_str`](Self::as_str) name, for reading the log.
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(ProblemKind::$kind),)+
                    _ => None,
                }
            }
        }

        /// Every kind, in order (for tests).
        #[cfg(test)]
        pub const ALL_KINDS: &[ProblemKind] = &[$(ProblemKind::$kind),+];
    };
}

problem_kinds! {
    Hub => "HUB",
    Offline => "OFFLINE",
    Missing => "MISSING",
    Stale => "STALE",
    Unreadable => "UNREADABLE",
    Duplicate => "DUPLICATE",
    Zfs => "ZFS",
    Smart => "SMART",
    Disk => "DISK",
    Unit => "UNIT",
    Check => "CHECK",
    Apps => "APPS",
    App => "APP",
    Logins => "LOGINS",
    Fail2ban => "FAIL2BAN",
    Clock => "CLOCK",
    Cpu => "CPU",
    Mem => "MEM",
    Gpu => "GPU",
    Paused => "PAUSED",
}

impl ProblemKind {
    /// Whether problems of this kind are serious; the others are warnings. On the screens, ✖ and !. SMART can
    /// be both: see [`is_serious`].
    pub fn is_serious(self) -> bool {
        use ProblemKind::{Disk, Duplicate, Hub, Offline, Smart, Unreadable, Zfs};
        matches!(self, Hub | Offline | Unreadable | Duplicate | Zfs | Smart | Disk)
    }

    /// Whether it is no problem and never listed: it only has the log note when it began and ended.
    pub fn is_note(self) -> bool {
        self == Self::Paused
    }

    /// Whether every problem of this kind is about something named: a unit, a tool, an app's
    /// record. In the log a subject `-` then is that name, not "none".
    pub fn always_has_subject(self) -> bool {
        matches!(self, Self::Unit | Self::Check | Self::App)
    }
}

/// What a SMART problem says when a drive only warns. The drive's own words can follow.
pub const DRIVE_WARNS: &str = "a drive reports a warning";
/// What it says when a drive that was failing isn't there any more.
pub const DRIVE_GONE: &str = "a drive that was failing is gone";
/// What it says when nobody noted which drive was failing, and for 30 days one that is there gave no verdict.
pub const DRIVE_UNSURE: &str = "a listed drive may be failing";

/// Whether a problem of this kind with this text is serious: the one place for its level. It goes by the text,
/// because that is what the problem log keeps.
pub fn is_serious(kind: ProblemKind, detail: &str) -> bool {
    let mild = |text| kind == ProblemKind::Smart && detail.starts_with(text);
    kind.is_serious() && !mild(DRIVE_WARNS) && !mild(DRIVE_GONE) && !mild(DRIVE_UNSURE)
}

/// One current problem. Its identity is kind + server + subject; `detail`
/// holds the changing numbers and is not part of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Problem {
    pub kind: ProblemKind,
    pub server: String,
    /// Stable subject: the unit for UNIT, the tool for CHECK, `home` for that DISK, `app|record` for APP, empty otherwise.
    pub subject: String,
    pub detail: String,
    /// Set when it is open only because nothing newer is known: since when its reading is unknown.
    pub unknown: Option<Since>,
}

impl Problem {
    pub fn new(kind: ProblemKind, server: &str, subject: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { kind, server: server.to_string(), subject: subject.into(), detail: detail.into(), unknown: None }
    }

    pub fn is_serious(&self) -> bool {
        is_serious(self.kind, &self.detail)
    }

    /// What to say after its detail when its reading is unknown.
    pub fn unknown_since(&self, local: Local, now: i64) -> Option<String> {
        self.unknown.map(|since| format!("reading unknown since {}", since.in_words(local, now)))
    }

    /// Its detail, and that its reading is unknown, if so.
    pub fn text(&self, local: Local, now: i64) -> String {
        match self.unknown_since(local, now) {
            Some(unknown) => format!("{}; {unknown}", self.detail),
            None => self.detail.clone(),
        }
    }

    /// The label shown first on a Problems line: the kind, or for APP the app's name.
    pub fn label(&self) -> String {
        match self.kind {
            ProblemKind::App => self.subject.split(APP_SUBJECT_SEP).next().unwrap_or_default().to_ascii_uppercase(),
            other => other.as_str().to_string(),
        }
    }

    /// The identity used by the problem log.
    pub fn identity(&self) -> (ProblemKind, &str, &str) {
        (self.kind, &self.server, &self.subject)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}  {}  {}", self.label(), self.server, self.detail)
    }
}
