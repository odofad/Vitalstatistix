//! The hub's folder listing (`sftp`'s `ls -ln`): which files are there, and which of
//! them a check may copy.
//!
//! File names on the hub are untrusted: anyone with a key can choose them. sftp draws
//! each line itself from the file's attributes, so the size is not the server's text, but
//! a name's newline is printed raw. A name can't hold a `/`, so a line without one is the
//! rest of a name, and the entry above it is dropped with it.

use crate::fetch::{safe_name, MAX_SERVERS, SUFFIX};
use crate::vitals::{ParseError, MAX_FILE};

/// Fields before the path on an `ls -ln` line: mode, links, owner, group, size, month,
/// day, and time or year.
const FIELDS: usize = 8;
const MODE: usize = 0;
const SIZE: usize = 4;

/// One server's file as the hub lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Why it must not be copied (too large, not a regular file, no size given).
    pub refused: Option<String>,
}

/// What one check does with the hub's folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The servers this check takes in, by name.
    pub take: Vec<Entry>,
    /// Servers on the hub beyond [`MAX_SERVERS`]: not copied, but not gone either.
    pub left_out: Vec<String>,
    /// The listing was too long to read whole, so a server missing from it may still be there.
    pub cut: bool,
}

impl Plan {
    /// The plan for what `ls -ln <dir>` printed; `cut` when its start was lost.
    pub fn new(stdout: &str, dir: &str, cut: bool) -> Self {
        let mut take = entries(stdout, dir, cut);
        let left_out = take.split_off(take.len().min(MAX_SERVERS)).into_iter().map(|e| e.name).collect();
        Self { take, left_out, cut }
    }

    /// The names to copy, in order.
    pub fn wanted(&self) -> impl Iterator<Item = &str> {
        self.take.iter().filter(|e| e.refused.is_none()).map(|e| e.name.as_str())
    }

    /// Whether the hub no longer has `name`'s file, as far as this listing can tell.
    pub fn is_gone(&self, name: &str) -> bool {
        !self.cut && !self.take.iter().any(|e| e.name == name) && !self.left_out.iter().any(|n| n == name)
    }
}

/// The `<dir>/<name>.vitals` entries with safe names, sorted by name.
fn entries(stdout: &str, dir: &str, cut: bool) -> Vec<Entry> {
    let path = format!(" {dir}/");
    // The start of a cut listing is part of a line.
    let stdout = if cut { stdout.split_once('\n').map_or("", |(_, rest)| rest) } else { stdout };
    let mut out: Vec<Option<Entry>> = Vec::new();
    // Not `lines()`: it would drop a carriage return that belongs to the name.
    for line in stdout.strip_suffix('\n').unwrap_or(stdout).split('\n') {
        if !line.contains('/') {
            if let Some(last) = out.last_mut() {
                *last = None;
            }
            continue;
        }
        out.push(line.split_once(&path).and_then(|(attributes, file)| entry(attributes, file)));
    }
    let mut out: Vec<Entry> = out.into_iter().flatten().collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn entry(attributes: &str, file: &str) -> Option<Entry> {
    let name = file.strip_suffix(SUFFIX).filter(|n| safe_name(n))?;
    let f: Vec<&str> = attributes.split_whitespace().collect();
    // An echoed command (`sftp> ls -ln …`) is not an entry; its first word is not a mode.
    let mode = f.get(MODE)?;
    if *mode == "sftp>" {
        return None;
    }
    let size = f.get(SIZE).filter(|_| f.len() == FIELDS).and_then(|s| s.parse::<u64>().ok());
    let refused = match size {
        _ if !mode.starts_with('-') => Some("the hub's copy is not a regular file".to_string()),
        Some(s) if s <= MAX_FILE as u64 => None,
        Some(_) => Some(ParseError::TooLarge.to_string()),
        // Never treated as gone: an unexpected line format must not empty the cache.
        None => Some("the hub's listing gives no size for this file".to_string()),
    };
    Some(Entry { name: name.to_string(), refused })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(mode: &str, size: u64, name: &str) -> String {
        format!("{mode}    ? vitals   vitals   {size:>8} Dec 27 00:58 /files/{name}\n")
    }

    fn plan(listing: &str) -> Plan {
        Plan::new(
            &format!("sftp> ls -ln /files\n{listing}sftp> -put \"/home/u/.probe\" /files/.clock-a\n"),
            "/files",
            false,
        )
    }

    fn refusal(p: &Plan, name: &str) -> Option<String> {
        p.take.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("{name} is listed")).refused.clone()
    }

    #[test]
    fn only_small_regular_files_are_wanted() {
        let p = plan(
            &[
                line("-rw-r-----", 65_536, "atlimit.vitals"),
                line("-rw-r-----", 65_537, "big.vitals"),
                line("drwxr-xr-x", 40, "dir.vitals"),
                line("-rw-r-----", 3000, "good.vitals"),
                line("-rw-r-----", 5_368_709_120, "huge.vitals"),
                line("lrwxrwxrwx", 11, "link.vitals"),
                line("-rw-r-----", 3000, "notes.txt"),
            ]
            .concat(),
        );
        assert_eq!(p.wanted().collect::<Vec<_>>(), ["atlimit", "good"]);
        assert_eq!(refusal(&p, "big").as_deref(), Some("file larger than 65536 bytes"));
        assert_eq!(refusal(&p, "huge").as_deref(), Some("file larger than 65536 bytes"));
        assert_eq!(refusal(&p, "dir").as_deref(), Some("the hub's copy is not a regular file"));
        assert_eq!(refusal(&p, "link").as_deref(), Some("the hub's copy is not a regular file"));
        assert_eq!(p.take.len(), 6, "the text file is not a server");
    }

    #[test]
    fn unsafe_names_are_not_servers() {
        for name in [
            "-dash.vitals",
            ".hidden.vitals",
            "with space.vitals",
            "good.vitals ",
            "good.vitals\r",
            "tab\tname.vitals",
            r"ctl\007.vitals",
            "-rw-r--r-- 1 0 0 5 Dec 27 00:00 size.vitals",
        ] {
            assert!(plan(&line("-rw-r-----", 5, name)).take.is_empty(), "{name:?}");
        }
    }

    /// sftp prints a newline in a name raw, so one entry can fill two lines.
    #[test]
    fn a_newline_in_a_name_fakes_nothing() {
        let fake = "-rw-r--r--    ? vitals   vitals   10 Dec 27 00:00 fake.vitals";
        let listing = [
            line("-rw-r-----", 9_999_999, "real.vitals"),
            line("-rw-r-----", 5, "real.vitals\n"),
            line("-rw-r-----", 5, &format!("real.vitals\n{fake}")),
            line("-rw-r-----", 5, "ghost.vitals\nsftp> "),
        ]
        .concat();
        let p = plan(&listing);
        assert_eq!(p.take.len(), 1, "{:?}", p.take);
        assert!(refusal(&p, "real").is_some(), "the real entry's size stands");
    }

    #[test]
    fn a_line_without_a_readable_size_is_refused_not_gone() {
        let p = plan("-rw-r-----    ? two words   vitals   3000 Dec 27 00:58 /files/a.vitals\n");
        assert_eq!(refusal(&p, "a").as_deref(), Some("the hub's listing gives no size for this file"));
        assert!(!p.is_gone("a"));
    }

    #[test]
    fn the_first_500_by_name_are_taken_and_the_rest_are_not_gone() {
        let listing: String =
            (0..=MAX_SERVERS).rev().map(|i| line("-rw-r-----", 10, &format!("s{i:03}.vitals"))).collect();
        let p = plan(&listing);
        assert_eq!(p.take.len(), MAX_SERVERS);
        assert_eq!(p.take[0].name, "s000");
        assert_eq!(p.left_out, ["s500"]);
        assert!(!p.is_gone("s500") && p.is_gone("other"));
    }

    #[test]
    fn a_cut_listing_drops_its_first_line_and_calls_nothing_gone() {
        let p = Plan::new(
            &format!("5 Dec 27 00:58 /files/a.vitals\n{}", line("-rw-r-----", 5, "b.vitals")),
            "/files",
            true,
        );
        assert_eq!(p.wanted().collect::<Vec<_>>(), ["b"]);
        assert!(!p.is_gone("a") && !p.is_gone("other"));
    }
}
