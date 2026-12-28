//! The hub's two accounts: one that the servers report to, one for the desktops. Each has a folder
//! and a key list of its own, so that a desktop's key opens nothing of the servers'.

/// An account that machines report to.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Account {
    pub user: &'static str,
    /// Its home, which nothing uses.
    pub home: &'static str,
    /// The folder it is locked into: root's, so that the account can't change what is in it.
    pub chroot: &'static str,
    /// The vitals files in there, on the hub's own disk; the account itself sees `/files`.
    pub files: &'static str,
    /// What one of its machines is called, and what the label of its key starts with.
    pub machine: &'static str,
    pub label: &'static str,
}

pub(super) const SERVERS: Account = Account {
    user: "vitals",
    home: "/var/lib/vitals",
    chroot: "/var/server-status",
    files: "/var/server-status/files",
    machine: "server",
    label: "node-",
};

pub(super) const DESKTOPS: Account = Account {
    user: "vitals-desktops",
    home: "/var/lib/vitals-desktops",
    chroot: "/var/desktop-status",
    files: "/var/desktop-status/files",
    machine: "desktop",
    label: "desktop-",
};

/// Root's key lists, one per account and named after it: no account may own its own.
const KEYS_DIR: &str = "/etc/stix/authorized_keys";

impl Account {
    pub fn keys(&self) -> String {
        format!("{KEYS_DIR}/{}", self.user)
    }

    /// What `stix setup` and `STIX_ROLE=` call such a machine.
    pub fn role(&self) -> &'static str {
        self.label.trim_end_matches('-')
    }

    /// The other of the two.
    pub fn other(&self) -> &'static Account {
        if self.user == SERVERS.user {
            &DESKTOPS
        } else {
            &SERVERS
        }
    }
}
