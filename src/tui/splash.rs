//! The first screen, for about 3 seconds: what stix is, over its real start. The first check runs
//! behind it as it always did, and nothing here waits for it or tells how it failed.

use std::fs::{self, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::app::App;
use super::look;
use super::marks::Mark;
use super::pulse::Art;
use super::view;
use super::widgets::{capital, centered, width};
use crate::about;
use crate::setup;

/// How long it stays, also when everything is done sooner.
pub const LASTS: Duration = Duration::from_secs(3);
/// Between two steps, and how long the line under them is.
const GAP: &str = "     ";
const LINE_W: usize = 40;
/// The marker's name in the folder of this sitting.
const MARKER: &str = "stix-splash-shown";

pub struct Splash {
    art: Art,
    /// The mockups have a stand-in here.
    pub version: &'static str,
    ends: Instant,
}

impl Splash {
    pub fn new(art: Art, now: Instant, lasts: Duration) -> Self {
        Self { art, version: env!("CARGO_PKG_VERSION"), ends: now + lasts }
    }

    /// How long it still stays; `None` once it is over.
    pub fn left(&self, now: Instant) -> Option<Duration> {
        self.ends.checked_duration_since(now).filter(|left| !left.is_zero())
    }
}

pub fn draw(f: &mut Frame, app: &App, splash: &Splash) {
    let area = f.area();
    if !view::fits(area) {
        return view::draw(f, app);
    }
    let lines = lines(app, splash, usize::from(area.width));
    let place = centered(area, area.width, u16::try_from(lines.len()).unwrap_or(u16::MAX));
    f.render_widget(Paragraph::new(lines).centered(), place);
    look::suit(f.buffer_mut(), app.depth);
}

/// The splash from its first line to its last, for a window `w` columns wide.
fn lines(app: &App, splash: &Splash, w: usize) -> Vec<Line<'static>> {
    let art = splash.art.lines();
    let art_w = art.iter().map(|l| width(l)).max().unwrap_or(0);
    let name =
        vec![Line::styled(about::NAME.trim(), look::strong()), Line::styled(capital(about::TAGLINE), look::quiet())];
    if art.is_empty() || art_w > w {
        return name;
    }
    // All as wide as the widest, so that the drawing keeps its shape in the middle.
    let mut lines: Vec<Line> = art.iter().map(|l| Line::styled(format!("{l:<art_w$}"), look::accent())).collect();
    lines.push(Line::raw(""));
    lines.extend(name);
    lines.push(Line::raw(""));
    let steps = steps(app);
    let done = steps.iter().filter(|(_, done)| *done).count();
    let step = |(what, done): &(&str, bool)| if *done { Mark::Good } else { Mark::Now }.with(what);
    lines.push(Line::from(steps.iter().flat_map(|s| [Span::raw(GAP), step(s)]).skip(1).collect::<Vec<_>>()));
    let done = LINE_W * done / steps.len();
    lines.push(Line::from(vec![
        Span::styled("━".repeat(done), look::accent()),
        Span::styled("─".repeat(LINE_W - done), look::line()),
    ]));
    lines.push(Line::raw(""));
    lines.push(Line::styled(format!("{}   ·   {}", splash.version, about::COMPANY), look::quiet()));
    lines
}

/// What happens at the start, and whether it is done. A check that got no answer from the hub
/// leaves the last one as it is: the dashboard says why.
fn steps(app: &App) -> [(&'static str, bool); 3] {
    [
        // Without them there is no splash.
        ("settings", true),
        ("saved copies", app.copies_read.load(Ordering::Relaxed)),
        ("asking the hub", app.reached.is_some()),
    ]
}

/// The note that this user has seen the splash since logging in. Without a place for it, every
/// start shows the splash.
pub struct Marker(Option<PathBuf>);

impl Marker {
    pub fn of_this_sitting() -> Self {
        let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        folder.map_or(Self(None), |f| Self::in_folder(&f, setup::euid().ok()))
    }

    /// The same for the folder `folder` of the user `me`.
    pub(super) fn in_folder(folder: &Path, me: Option<u32>) -> Self {
        let private =
            fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && Some(m.uid()) == me && m.mode() & 0o077 == 0);
        Self((folder.is_absolute() && private).then(|| folder.join(MARKER)))
    }

    pub fn is_there(&self) -> bool {
        self.0.as_ref().is_some_and(|m| fs::symlink_metadata(m).is_ok_and(|m| m.is_file()))
    }

    /// Makes it. Where that fails, the next start shows the splash again, and that is all.
    pub fn leave(&self) {
        if let Some(marker) = &self.0 {
            // `create_new` follows no link and opens nothing that is there.
            let _ = OpenOptions::new().write(true).create_new(true).mode(0o600).open(marker);
        }
    }
}
