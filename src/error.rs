//! Error type for stix: a kind callers can match on, plus a message for people.
//!
//! Standard library only (rulebook §4). Callers match on [`ErrorKind`], never on
//! the message text. Context is added at boundaries with [`Ctx::ctx`].

use std::fmt;
use std::io;

/// What went wrong, for callers that need to react differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Bad command-line use; the caller should print usage.
    Usage,
    /// The command needs root and was not run as root (or the reverse).
    Privilege,
    /// Input failed validation: an address, user name, key or label.
    BadInput,
    /// An external tool could not start, failed, or was refused.
    Command,
    /// An external tool ran past its time limit.
    Timeout,
    /// A file or terminal operation failed.
    Io,
    /// The operator declined a confirmation.
    Declined,
}

/// An error with its kind and a human-readable message.
#[derive(Debug, Clone)]
pub struct Error {
    kind: ErrorKind,
    msg: String,
}

/// Result alias used throughout stix.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Builds an error of `kind` with message `msg`.
    pub fn new(kind: ErrorKind, msg: impl Into<String>) -> Self {
        Self { kind, msg: msg.into() }
    }

    /// The kind of this error.
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::new(ErrorKind::Io, e.to_string())
    }
}

/// Adds context ("what we were doing") in front of an error's message.
pub trait Ctx<T> {
    /// Prefixes the error message with `what()`, keeping the error's kind.
    ///
    /// # Errors
    /// Returns the original error, with context, when `self` is an error.
    fn ctx(self, what: impl FnOnce() -> String) -> Result<T>;
}

impl<T> Ctx<T> for Result<T> {
    fn ctx(self, what: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|e| Error::new(e.kind, format!("{}: {}", what(), e.msg)))
    }
}

impl<T> Ctx<T> for io::Result<T> {
    fn ctx(self, what: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|e| Error::new(ErrorKind::Io, format!("{}: {e}", what())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctx_keeps_kind_and_prefixes_message() {
        let r: Result<()> = Err(Error::new(ErrorKind::BadInput, "bad label"));
        let e = r.ctx(|| "hub add-key".to_string()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::BadInput);
        assert_eq!(e.to_string(), "hub add-key: bad label");
    }

    #[test]
    fn io_errors_become_io_kind() {
        let r: io::Result<()> = Err(io::Error::new(io::ErrorKind::NotFound, "gone"));
        let e = r.ctx(|| "reading /etc/default/stix".to_string()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Io);
        assert!(e.to_string().starts_with("reading /etc/default/stix: "));
    }
}
