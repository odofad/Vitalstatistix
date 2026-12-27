//! The dashboard (docs/PLAN.md "Client", docs/mockups/stix.md): `stix` with no
//! arguments.
//!
//! Files: `app` (state), `keys` (one handler per screen), `view` (the dashboard),
//! `pages` (Detail, Log, Help, About and the overlays), `run` (the terminal loop,
//! checks and ping in background threads, the log's Clear and Export), `widgets`
//! (helpers in Magvault's look), `tests`.

mod app;
mod keys;
mod pages;
mod run;
mod view;
mod widgets;

pub use run::run;

use std::time::Duration;

/// The smallest terminal the dashboard draws in, the same as Magvault's.
pub const MIN_W: u16 = 120;
pub const MIN_H: u16 = 36;
/// How often the dashboard checks the hub by itself (docs/PLAN.md: every 10 minutes).
pub const REFRESH: Duration = Duration::from_secs(600);

#[cfg(test)]
mod mockups;
#[cfg(test)]
mod terminal_tests;
#[cfg(test)]
mod tests;
