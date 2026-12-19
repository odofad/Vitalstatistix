//! The dashboard (docs/PLAN.md "Client", docs/mockups/stix.md): `stix` with no
//! arguments.
//!
//! Files: `app` (state and keys), `view` (drawing), `run` (the terminal loop and
//! the background check), `widgets` (helpers shared with Magvault's look), `tests`.

mod app;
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
mod tests;
