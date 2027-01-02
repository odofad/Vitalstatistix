//! The dashboard (docs/PLAN.md "Client", docs/mockups/stix.md): `stix` with no
//! arguments.
//!
//! Files: `app` (state) with `desktops` (that of the desktops' page), `keys` (one handler per screen), `frame` (the header and the foot
//! line of every page), `view` (the dashboard) with `servers` (its list of servers or desktops),
//! `server_page` (one server or desktop), `pages` (Log, Help, About and the overlays), `splash` (the first
//! screen) with `pulse` (its drawing), `run` (the
//! terminal loop, checks and ping in background threads, the log's Clear and Export) with `schedule` (when
//! the next check is due),
//! `widgets` (helpers), `look` (the colours), `marks` (✓ and the others), `words` (what the
//! screens say for what is stored), `tests`.

mod app;
mod desktops;
mod frame;
mod keys;
mod look;
mod marks;
mod pages;
mod pulse;
mod run;
mod schedule;
mod server_page;
mod servers;
mod splash;
mod view;
mod widgets;
mod words;

pub use run::run;

use std::time::Duration;

/// The smallest terminal the dashboard draws in, the same as Magvault's.
pub const MIN_W: u16 = 120;
pub const MIN_H: u16 = 36;
/// How often the dashboard checks the hub by itself (docs/PLAN.md: every 10 minutes).
pub const REFRESH: Duration = Duration::from_secs(600);
/// How soon it tries again when the check after a sleep didn't reach the hub: the network may still be
/// coming up.
pub const AGAIN: Duration = Duration::from_secs(60);

#[cfg(test)]
mod dashboard_tests;
#[cfg(test)]
mod desktops_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod look_tests;
#[cfg(test)]
mod mockups;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod splash_tests;
#[cfg(test)]
mod terminal_tests;
#[cfg(test)]
mod tests;
