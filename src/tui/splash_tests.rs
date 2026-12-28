//! The splash: what it shows, for how long, and that a second start has none. What a key does
//! in a real terminal is in `terminal_tests`.

use std::fs::{self, Permissions};
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::Terminal;

use super::app::App;
use super::look::tests::{allowed, DEPTHS};
use super::look::Depth;
use super::pulse::Art;
use super::splash::{draw, Marker, Splash, LASTS};
use crate::clock::Local;
use crate::fetch::HubError;

const SIZES: [(u16, u16); 2] = [(120, 36), (150, 42)];

/// As at the start: nothing is known yet.
fn starting() -> App {
    App { refreshing: true, ..App::new("10.77.0.1", Local { offset: 0 }, 0) }
}

fn drawn(app: &App, art: Art, w: u16, h: u16) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut splash = Splash::new(art, Instant::now(), LASTS);
    splash.version = "X.Y.Z";
    t.draw(|f| draw(f, app, &splash)).unwrap();
    t.backend().buffer().clone()
}

fn rows(b: &Buffer) -> Vec<String> {
    let row = |y| (0..b.area.width).map(|x| b[(x, y)].symbol()).collect::<String>().trim_end().to_string();
    (0..b.area.height).map(row).collect()
}

pub(super) fn screen(app: &App, art: Art, w: u16, h: u16) -> String {
    rows(&drawn(app, art, w, h)).join("\n")
}

/// The splash as it is once the saved copies are read, and at the end of a quick check.
pub(super) fn asking() -> App {
    let app = starting();
    app.copies_read.store(true, Ordering::Relaxed);
    app
}

/// The steps that are done, and how much of the line under them.
fn progress(app: &App) -> (Vec<String>, usize) {
    let s = screen(app, Art::Braille, 120, 36);
    let steps = s.lines().find(|l| l.contains("settings")).unwrap();
    let done = steps.split("     ").filter_map(|step| step.trim().strip_prefix("✓ ")).map(str::to_string).collect();
    (done, s.matches('━').count())
}

#[test]
fn it_ends_after_three_seconds_whatever_happens() {
    let start = Instant::now();
    let splash = Splash::new(Art::Braille, start, LASTS);
    let after = |ms: u64| splash.left(start + Duration::from_millis(ms));
    assert_eq!(after(0), Some(Duration::from_secs(3)));
    assert_eq!(after(2_999), Some(Duration::from_millis(1)));
    assert_eq!((after(3_000), after(60_000)), (None, None));
}

#[test]
fn a_step_is_ticked_when_it_is_done() {
    let mut app = starting();
    assert_eq!(progress(&app), (vec!["settings".into()], 13));
    app.copies_read.store(true, Ordering::Relaxed);
    assert_eq!(progress(&app), (vec!["settings".into(), "saved copies".into()], 26), "a slow hub");
    app.reached = Some(0);
    let (done, line) = progress(&app);
    assert_eq!((done.len(), line), (3, 40));
}

/// The dashboard tells what went wrong, not the splash.
#[test]
fn a_dead_hub_and_a_failed_check_look_like_a_slow_hub() {
    let slow = screen(&asking(), Art::Braille, 120, 36);
    let hub_error = Some(HubError::Unreachable("No route to host".into()));
    let dead = App { refreshing: false, checked: Some(0), hub_error, ..asking() };
    assert_eq!(screen(&dead, Art::Braille, 120, 36), slow);
    let failed = App { refreshing: false, error: Some("could not check: disk full".into()), ..asking() };
    assert_eq!(screen(&failed, Art::Braille, 120, 36), slow);
}

/// Every line is in the middle, to the column, and the drawing keeps its shape.
#[test]
fn it_stands_in_the_middle_in_both_drawings_and_sizes() {
    for (w, h) in SIZES {
        for art in [Art::Braille, Art::HalfBlocks] {
            let rows = rows(&drawn(&asking(), art, w, h));
            let first = rows.iter().position(|r| !r.is_empty()).unwrap();
            let last = rows.iter().rposition(|r| !r.is_empty()).unwrap();
            assert!(first.abs_diff(usize::from(h) - 1 - last) <= 1, "{first} above, up to {last} of {h}");
            let art_w = art.lines().iter().map(|l| l.chars().count()).max().unwrap();
            let left = (usize::from(w) - art_w) / 2;
            for (row, line) in rows[first..].iter().zip(art.lines()) {
                assert_eq!(*row, format!("{}{line}", " ".repeat(left)).trim_end(), "{art:?} at {w}x{h}");
            }
            for row in &rows[first + art.lines().len()..=last] {
                let text = row.trim_start();
                let (before, len) = (row.chars().count() - text.chars().count(), text.chars().count());
                let after = usize::from(w) - before - len;
                assert!(len == 0 || before.abs_diff(after) <= 1, "{before} and {after}: {row:?}");
            }
            assert!(rows[last].ends_with("X.Y.Z   ·   Painted Dog TV (Pty) Ltd"), "{}", rows[last]);
        }
    }
}

#[test]
fn without_room_or_utf_8_only_the_name_is_there() {
    let s = screen(&asking(), Art::None, 120, 36);
    let text: Vec<_> = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    assert_eq!(text, ["V I T A L S T A T I S T I X", "Exception-only server monitor"]);
    assert!(s.is_ascii());
    let small = screen(&asking(), Art::Braille, 100, 30);
    assert!(small.starts_with("The terminal is 100×30; stix needs at least 120×36."), "{small}");
}

#[test]
fn it_uses_only_the_colours_of_the_terminal() {
    for depth in DEPTHS {
        let app = App { depth, ..asking() };
        let b = drawn(&app, Art::Braille, 120, 36);
        assert!(
            b.content.iter().all(|c| allowed(depth).contains(&c.fg) && allowed(depth).contains(&c.bg)),
            "{depth:?}"
        );
    }
    let plain = App { depth: Depth::NoColour, ..asking() };
    assert_eq!(screen(&plain, Art::Braille, 120, 36), screen(&asking(), Art::Braille, 120, 36));
}

/// A folder as `XDG_RUNTIME_DIR` is, and the user it belongs to.
fn sitting(tag: &str, mode: u32) -> (PathBuf, Option<u32>) {
    let d = std::env::temp_dir().join(format!("stix-splash-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::set_permissions(&d, Permissions::from_mode(mode)).unwrap();
    let me = fs::metadata(&d).unwrap().uid();
    (d, Some(me))
}

/// Whether a start with this folder shows the splash; it leaves its marker, as after the drawing.
fn first_in(folder: &Path, me: Option<u32>) -> bool {
    let marker = Marker::in_folder(folder, me);
    let first = !marker.is_there();
    marker.leave();
    first
}

fn names(d: &PathBuf) -> Vec<String> {
    fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

#[test]
fn a_second_start_shows_none() {
    let (d, me) = sitting("second", 0o700);
    assert!(!Marker::in_folder(&d, me).is_there() && names(&d).is_empty(), "looking leaves none");
    assert!(first_in(&d, me));
    assert!(!first_in(&d, me) && !first_in(&d, me));
    assert_eq!(names(&d), ["stix-splash-shown"]);
    let marker = fs::metadata(d.join("stix-splash-shown")).unwrap();
    assert_eq!((marker.len(), marker.mode() & 0o777), (0, 0o600));
    fs::remove_dir_all(&d).unwrap();
}

/// Nothing is written through a link, and what isn't the marker doesn't hide the splash.
#[test]
fn a_link_in_the_markers_place_is_left_alone() {
    let (d, me) = sitting("link", 0o700);
    let (theirs, new) = (d.join("theirs"), d.join("new"));
    fs::write(&theirs, "text").unwrap();
    for target in [&theirs, &new] {
        symlink(target, d.join("stix-splash-shown")).unwrap();
        assert!(first_in(&d, me) && first_in(&d, me));
        assert_eq!(fs::read_link(d.join("stix-splash-shown")).unwrap(), *target);
        fs::remove_file(d.join("stix-splash-shown")).unwrap();
    }
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "text");
    assert!(!new.exists());
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn nothing_is_written_outside_a_private_folder_of_ones_own() {
    let (d, me) = sitting("open", 0o755);
    assert!(first_in(&d, me) && first_in(&d, me), "others can look in");
    fs::set_permissions(&d, Permissions::from_mode(0o700)).unwrap();
    assert!(first_in(&d, me.map(|id| id + 1)) && first_in(&d, None), "another user's");
    let link = d.with_extension("link");
    let _ = fs::remove_file(&link);
    symlink(&d, &link).unwrap();
    assert!(first_in(&link, me), "a link to one");
    fs::remove_file(&link).unwrap();
    assert!(first_in(&d.join("none"), me) && first_in(&PathBuf::new(), me), "no folder");
    assert!(names(&d).is_empty());
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn it_takes_every_size() {
    for art in [Art::Braille, Art::HalfBlocks, Art::None] {
        for (w, h) in (1..=160).map(|w| (w, 36)).chain((1..=50).map(|h| (120, h))) {
            drawn(&asking(), art, w, h);
        }
    }
}
