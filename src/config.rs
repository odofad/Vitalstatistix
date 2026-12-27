//! What stands where the client's config belongs. Setup and the checks both ask here, before they
//! do anything, so they refuse the same things in the same words.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::error::{Error, ErrorKind, Result};
use crate::private::{self, shown};
use crate::setup;

/// The most characters of a bad line or value that a message repeats.
const QUOTED: usize = 80;

/// What [`look`] found.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Nothing,
    /// Setup may put the file in its place.
    EmptyFolder,
    /// A file: where it is, which is somewhere else behind a link, and what it says.
    File(PathBuf, String),
}

/// Looks at the client's config. It can be a link to a file of the user's own.
///
/// # Errors
/// It is a folder with something in it, a pipe or a device, or a link to anything but the user's
/// own file; or it can't be read.
pub fn look(config: &Path) -> Result<Found> {
    let mut path = config.to_path_buf();
    if config.is_symlink() {
        let gone = |e: &io::Error| match e.kind() {
            io::ErrorKind::NotFound => "isn't there".to_string(),
            _ => format!("can't be reached ({e})"),
        };
        let to = || fs::read_link(config).unwrap_or_default();
        path = config.canonicalize().map_err(|e| bad_link(config, &to(), &gone(&e)))?;
        let meta = fs::metadata(config).map_err(|e| bad_link(config, &to(), &gone(&e)))?;
        if !meta.is_file() {
            return Err(private::refused(config));
        }
        if meta.uid() != setup::euid()? {
            return Err(bad_link(config, &path, "isn't your file"));
        }
    }
    match private::read_text(config) {
        Ok(Some(text)) => Ok(Found::File(path, text)),
        Ok(None) => Err(private::refused(config)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Found::Nothing),
        Err(e) if e.kind() != io::ErrorKind::IsADirectory => Err(unreadable(config, &e)),
        Err(_) if private::full_folder(config) => {
            let msg = format!("{} is a folder, not a file, and it isn't empty; move it away first", shown(config));
            Err(Error::new(ErrorKind::BadInput, msg))
        }
        Err(_) => Ok(Found::EmptyFolder),
    }
}

/// The error for a config that is a link to `to`, which won't do for the reason `why`.
pub fn bad_link(config: &Path, to: &Path, why: &str) -> Error {
    let what = format!("{} is a link to {to:?}, which {why}", shown(config));
    Error::new(ErrorKind::BadInput, format!("{what}; remove the link or fix its target"))
}

/// A config that is there but can't be read. Setup won't replace it either, so nothing here
/// sends the user to it before the file is seen to.
pub fn unreadable(path: &Path, e: &io::Error) -> Error {
    let why = match e.kind() {
        io::ErrorKind::InvalidData => "it is not plain UTF-8 text".to_string(),
        _ => e.to_string(),
    };
    Error::new(ErrorKind::Io, format!("{} can't be read ({why}); correct it by hand, or move it away", shown(path)))
}

/// A line or a value from the config as a message repeats it: in quotes, with anything that
/// would disturb the screen escaped, and a long one cut.
pub fn quoted(text: &str) -> String {
    if text.chars().count() <= QUOTED {
        return format!("{text:?}");
    }
    format!("{:?}", text.chars().take(QUOTED - 1).chain(['…']).collect::<String>())
}
