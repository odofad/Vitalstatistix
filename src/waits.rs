//! How long each server has waited for its copy, on a link too slow to copy every file
//! within one check. It decides the order of the next one ([`crate::listing::Turn`]).

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::Result;
use crate::fetch::{read_small, remove_if_there, safe_name, write_small};
use crate::listing::{Plan, CUT_OFF};

/// Servers the last fetch ran out of time for, one `<checks> <reached|waiting> <name>` line
/// each: how many checks in a row it wasn't copied, and whether its turn came.
const WAITS: &str = ".waits";
const REACHED: &str = "reached";
const WAITING: &str = "waiting";

/// Notes the servers the time ran out for, so the longest waiting is copied first next time.
///
/// # Errors
/// File-system failures only.
pub fn note(cache: &Path, plan: &Plan) -> Result<()> {
    let old = read(cache)?;
    let cut_off = plan.take.iter().filter(|e| e.refused.as_deref() == Some(CUT_OFF)).map(|e| (&e.name, REACHED));
    let text: String = cut_off
        .chain(plan.not_reached.iter().map(|n| (n, WAITING)))
        .map(|(name, how)| format!("{} {how} {name}\n", old.get(name).map_or(0, |w| w.checks).saturating_add(1)))
        .collect();
    let path = cache.join(WAITS);
    if text.is_empty() {
        remove_if_there(&path)
    } else {
        write_small(&path, &text)
    }
}

/// One line of [`WAITS`].
pub struct Wait {
    /// Checks in a row it wasn't copied.
    pub checks: u32,
    /// Its turn came, but the time ran out while it was being copied.
    pub reached: bool,
}

/// Every server the last fetch ran out of time for.
///
/// # Errors
/// The file can't be read.
pub fn read(cache: &Path) -> Result<BTreeMap<String, Wait>> {
    let line = |l: &str| {
        let (checks, rest) = l.split_once(' ')?;
        let (how, name) = rest.split_once(' ')?;
        safe_name(name).then_some(())?;
        Some((name.to_string(), Wait { checks: checks.parse().ok()?, reached: how == REACHED }))
    };
    Ok(read_small(&cache.join(WAITS))?.lines().filter_map(line).collect())
}
