//! The two kinds of machine that the hub keeps apart: servers, and desktops with an account, a folder
//! and a key list of their own. A server and a desktop can have the same name, so the client keeps
//! them apart too: in its cache, in its log and in everything it shows.

/// Whose reports, copies or problems these are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Servers,
    Desktops,
}

impl Side {
    /// The word for one of these machines.
    pub fn machine(self) -> &'static str {
        match self {
            Self::Servers => "server",
            Self::Desktops => "desktop",
        }
    }

    /// Where the client's cache has their copies and what goes with them: at its top, or in a folder.
    pub fn in_cache(self) -> &'static str {
        match self {
            Self::Servers => "",
            Self::Desktops => "desktops/",
        }
    }

    /// The name for a list that has both.
    pub fn named(self, name: &str) -> String {
        match self {
            Self::Servers => name.to_string(),
            Self::Desktops => format!("{name} (desktop)"),
        }
    }
}
