//! How long each server has waited for its copy, on a link too slow to copy every file
//! within one check. It decides the order of the next one ([`crate::listing::Turn`]).

use std::collections::BTreeMap;
use std::path::Path;

use crate::fetch::{read_small, remove_if_there, safe_name, write_small};
use crate::listing::{Plan, CUT_OFF};

/// Servers the last fetch ran out of time for, one `<checks> <reached|waiting> <name>` line
/// each: how many checks in a row it wasn't copied, and whether its turn came.
const WAITS: &str = ".waits";
const REACHED: &str = "reached";
const WAITING: &str = "waiting";

/// Notes the servers the time ran out for, so the longest waiting is copied first next time.
/// Only the servers of this fetch are written, so one the hub no longer lists is forgotten.
/// A failure costs the order of the next check and nothing else, so it is ignored.
pub fn note(cache: &Path, plan: &Plan) {
    let old = read(cache);
    let cut_off = plan.take.iter().filter(|e| e.refused.as_deref() == Some(CUT_OFF)).map(|e| (&e.name, REACHED));
    let text: String = cut_off
        .chain(plan.not_reached.iter().map(|n| (n, WAITING)))
        .map(|(name, how)| format!("{} {how} {name}\n", old.get(name).map_or(0, |w| w.checks).saturating_add(1)))
        .collect();
    let path = cache.join(WAITS);
    let _ = if text.is_empty() { remove_if_there(&path) } else { write_small(&path, &text) };
}

/// One line of [`WAITS`].
pub struct Wait {
    /// Checks in a row it wasn't copied.
    pub checks: u32,
    /// Its turn came, but the time ran out while it was being copied.
    pub reached: bool,
}

/// Every server the last fetch ran out of time for. A file that is missing, unreadable or
/// damaged gives none, or the lines that make sense: the order starts afresh.
pub fn read(cache: &Path) -> BTreeMap<String, Wait> {
    let line = |l: &str| {
        let (checks, rest) = l.split_once(' ')?;
        let (how, name) = rest.split_once(' ')?;
        safe_name(name).then_some(())?;
        Some((name.to_string(), Wait { checks: checks.parse().ok()?, reached: how == REACHED }))
    };
    read_small(&cache.join(WAITS)).unwrap_or_default().lines().filter_map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("stix-waits-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn not_reached(names: &[&str]) -> Plan {
        Plan { not_reached: names.iter().map(ToString::to_string).collect(), ..Plan::default() }
    }

    fn checks(d: &Path) -> Vec<(String, u32)> {
        read(d).into_iter().map(|(n, w)| (n, w.checks)).collect()
    }

    #[test]
    fn a_missing_or_damaged_file_only_resets_the_order() {
        let d = folder("damaged");
        assert!(read(&d).is_empty(), "no file");
        fs::write(d.join(WAITS), b"\xff\xfe\n3 waiting\nx waiting a\n2 waiting ../a\n-1 waiting b\n4 waiting c\n")
            .unwrap();
        assert_eq!(checks(&d), [("c".to_string(), 4)]);
        fs::remove_dir_all(&d).unwrap();
    }

    /// A folder in its place can be neither read nor replaced.
    #[test]
    fn a_file_that_cant_be_read_or_written_is_no_error() {
        let d = folder("blocked");
        fs::create_dir_all(d.join(WAITS).join("x")).unwrap();
        note(&d, &not_reached(&["a"]));
        note(&d, &Plan::default());
        assert!(read(&d).is_empty());
        assert!(crate::fetch::known_servers(&d).unwrap().is_empty(), "the check goes on");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn servers_gone_from_the_hub_are_forgotten() {
        let d = folder("gone");
        note(&d, &not_reached(&["a", "b"]));
        note(&d, &not_reached(&["b", "c"]));
        assert_eq!(checks(&d), [("b".to_string(), 2), ("c".to_string(), 1)]);
        note(&d, &Plan::default());
        assert!(!d.join(WAITS).exists());
        fs::remove_dir_all(&d).unwrap();
    }
}
