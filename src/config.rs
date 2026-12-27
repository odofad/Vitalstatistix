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
/// What to do about a link that is of no use.
const FIX_LINK: &str = "remove the link or fix its target";
const ROOT: u32 = 0;

/// What [`look`] found.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Nothing,
    /// Setup may put the file in its place.
    EmptyFolder,
    /// A file: where it is, which is somewhere else behind a link, and what it says.
    File(PathBuf, String),
}

/// What the config is wanted for: setup writes it, everything else only reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Read,
    Write,
}

/// Looks at the client's config. It can be a link to a file elsewhere, see [`refusal`].
///
/// What stands there is asked once, and everything after goes by that answer: whoever can swap it
/// meanwhile must not get a file past the rule.
///
/// # Errors
/// It is a folder with something in it, a pipe or a device, or a link to nothing or to a file
/// that won't do for `purpose`; or it can't be read.
pub fn look(config: &Path, purpose: Purpose) -> Result<Found> {
    let there = match fs::symlink_metadata(config) {
        Ok(there) => there,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Found::Nothing),
        Err(e) => return Err(unreadable(config, &e)),
    };
    let mut path = config.to_path_buf();
    if there.is_symlink() {
        path = config.canonicalize().map_err(|e| {
            let why = match e.kind() {
                io::ErrorKind::NotFound => "isn't there".to_string(),
                _ => format!("can't be reached ({e})"),
            };
            bad_link(config, &fs::read_link(config).unwrap_or_default(), &format!("{why}; {FIX_LINK}"))
        })?;
    }
    let me = setup::euid()?;
    // The rule is for links. A plain file that was swapped since is no longer the one seen.
    let may = |m: &fs::Metadata| {
        let seen = (m.dev(), m.ino()) == (there.dev(), there.ino());
        refusal(m.uid(), me, purpose).filter(|_| !seen).map_or(Ok(()), |why| Err(bad_link(config, &path, &why)))
    };
    match private::open_text(&path) {
        Ok(Some(file)) => {
            may(&file.about)?;
            let text = file.read().map_err(|e| unreadable(config, &e))?;
            Ok(Found::File(path, text))
        }
        Ok(None) => Err(private::refused(config)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Found::Nothing),
        Err(e) if e.kind() != io::ErrorKind::IsADirectory => {
            // Whose it is says more than "Permission denied".
            fs::metadata(&path).map_or(Ok(()), |m| may(&m))?;
            Err(unreadable(config, &e))
        }
        // Only a folder that was there from the start is one. While a link is being replaced, ext4
        // may open the folder that the link is in.
        Err(_) if !there.is_dir() => Err(private::refused(config)),
        Err(_) if private::full_folder(config) => {
            let msg = format!("{} is a folder, not a file, and it isn't empty; move it away first", shown(config));
            Err(Error::new(ErrorKind::BadInput, msg))
        }
        Err(_) => Ok(Found::EmptyFolder),
    }
}

/// Why a file of the user `owner`, behind a link, won't do for the user `me`; `None` when it
/// will. Whoever owns the config says which hub is believed: that may be root, who can change
/// everything anyway, but nobody else. Setup has to write the file, so there it must be one's own.
fn refusal(owner: u32, me: u32, purpose: Purpose) -> Option<String> {
    match (owner, purpose) {
        _ if owner == me => None,
        (ROOT, Purpose::Read) => None,
        (ROOT, Purpose::Write) => {
            Some("belongs to root and is managed elsewhere; setup can't write it, so change it there".to_string())
        }
        _ => Some(format!("isn't your file; {FIX_LINK}")),
    }
}

/// The error for a config that is a link to `to`, which won't do for the reason `why`.
fn bad_link(config: &Path, to: &Path, why: &str) -> Error {
    Error::new(ErrorKind::BadInput, format!("{} is a link to {to:?}, which {why}", shown(config)))
}

/// A config that is there but can't be read. Setup won't replace it either, so nothing here
/// sends the user to it before the file is seen to.
pub fn unreadable(path: &Path, e: &io::Error) -> Error {
    let why = match e.kind() {
        io::ErrorKind::InvalidData => "it is not plain UTF-8 text".to_string(),
        io::ErrorKind::FileTooLarge => "it is larger than 1 MB".to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_file_a_link_may_lead_to() {
        let not_yours = Some("isn't your file; remove the link or fix its target".to_string());
        for purpose in [Purpose::Read, Purpose::Write] {
            assert_eq!(refusal(1000, 1000, purpose), None, "one's own");
            assert_eq!(refusal(0, 0, purpose), None, "root's own");
            assert_eq!(refusal(1001, 1000, purpose), not_yours);
            assert_eq!(refusal(1000, 0, purpose), not_yours, "root is no exception");
        }
        assert_eq!(refusal(0, 1000, Purpose::Read), None, "root's may be read");
        let managed = refusal(0, 1000, Purpose::Write).unwrap();
        assert!(managed.contains("belongs to root") && !managed.contains("remove the link"), "{managed}");
    }
}
