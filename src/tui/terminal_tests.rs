//! The dashboard in a real terminal: `script` gives this test program one, in which it runs
//! itself again with [`ROLE`] set, as the dashboard. A stand-in for `sftp` counts the checks.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{fs, thread};

use super::app::{App, Screen};
use super::pulse::Art;
use super::run;
use super::splash::Marker;
use super::tests::screen;
use crate::clock::Local;
use crate::fetch::{self, Config, Paths};
use crate::{setup, signals};

const ROLE: &str = "STIX_TERMINAL_TEST";
/// In place of the 10 minutes between two checks.
const EVERY: Duration = Duration::from_secs(3);
/// For what never comes; a busy builder with one core needs a while for the rest.
const WAIT: Duration = Duration::from_secs(60);
const COLS: usize = 120;
const ROWS: usize = 36;

/// The terminal as one sees it: enough of the escape sequences for what ratatui writes.
struct Seen {
    cells: Vec<Vec<char>>,
    at: (usize, usize),
    /// Text of which the end is still to come.
    rest: Vec<u8>,
    /// A program has its own screen, over the one with the shell's lines; and the cursor shows.
    own_screen: bool,
    cursor: bool,
}

impl Seen {
    fn new() -> Self {
        Self { cells: vec![vec![' '; COLS]; ROWS], at: (0, 0), rest: Vec::new(), own_screen: false, cursor: true }
    }

    fn take(&mut self, bytes: &[u8]) {
        self.rest.extend_from_slice(bytes);
        let whole = match std::str::from_utf8(&self.rest) {
            Ok(t) => t.len(),
            Err(e) => e.valid_up_to(),
        };
        let text: Vec<char> = String::from_utf8(self.rest[..whole].to_vec()).unwrap().chars().collect();
        let mut i = 0;
        while i < text.len() {
            if text[i] != '\u{1b}' {
                let (row, col) = self.at;
                if text[i] >= ' ' && row < ROWS && col < COLS {
                    self.cells[row][col] = text[i];
                    self.at.1 += 1;
                }
                i += 1;
                continue;
            }
            let Some(end) = (i + 2..text.len()).find(|&n| text[n].is_ascii_alphabetic()) else { break };
            let args: String = text[i + 2..end].iter().collect();
            match text[end] {
                'H' => {
                    let mut n = args.split(';').map(|n| n.parse().unwrap_or(1_usize) - 1);
                    self.at = (n.next().unwrap_or(0), n.next().unwrap_or(0));
                }
                'J' => self.cells = vec![vec![' '; COLS]; ROWS],
                'h' if args == "?1049" => (self.cells, self.own_screen) = (vec![vec![' '; COLS]; ROWS], true),
                'l' if args == "?1049" => self.own_screen = false,
                end @ ('h' | 'l') if args == "?25" => self.cursor = end == 'h',
                _ => {}
            }
            i = end + 1;
        }
        let done: usize = text[..i].iter().map(|c| c.len_utf8()).sum();
        self.rest.drain(..done);
    }

    fn text(&self) -> String {
        self.cells.iter().map(|l| l.iter().collect::<String>() + "\n").collect()
    }
}

/// The dashboard in its terminal, and the one who sits there.
struct Sitting {
    dir: PathBuf,
    script: Child,
    keys: ChildStdin,
    seen: Arc<Mutex<Seen>>,
    /// The terminal takes no more output while this is set.
    blocked: Arc<AtomicBool>,
}

impl Sitting {
    /// Starts the test program as `role`; `before` is what its shell does first.
    fn down(tag: &str, role: &str, before: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("stix-terminal-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let sftp = dir.join("sftp");
        fs::write(&sftp, "#!/bin/sh\necho $$ >> \"$STIX_TEST_DIR/checks\"; sleep 2; exit 255\n").unwrap();
        fs::set_permissions(&sftp, fs::Permissions::from_mode(0o755)).unwrap();
        let exe = std::env::current_exe().unwrap();
        let line = format!(
            "tty > tty; ulimit -c 0; stty rows {ROWS} cols {COLS}; {before} stty -g > before; '{}' --exact {} --nocapture; \
             echo $? > code; stty -g > after",
            exe.display(),
            "tui::terminal_tests::the_dashboard_itself",
        );
        let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
        let mut script = Command::new("script")
            .args(["-qfec", &line, "/dev/null"])
            .current_dir(&dir)
            .envs([("SHELL", "/bin/sh"), ("TERM", "xterm-256color"), (ROLE, role), ("PATH", path.as_str())])
            .env("STIX_TEST_DIR", &dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (keys, mut out) = (script.stdin.take().unwrap(), script.stdout.take().unwrap());
        let seen = Arc::new(Mutex::new(Seen::new()));
        let blocked = Arc::new(AtomicBool::new(false));
        let (screen, wait) = (seen.clone(), blocked.clone());
        thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n @ 1..) = out.read(&mut buf) {
                screen.lock().unwrap().take(&buf[..n]);
                while wait.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(5));
                }
            }
        });
        Self { dir, script, keys, seen, blocked }
    }

    fn press(&mut self, keys: &[u8]) {
        self.keys.write_all(keys).unwrap();
        self.keys.flush().unwrap();
    }

    /// Sends the dashboard itself a signal.
    fn signal(&self, name: &str) {
        let id = fs::read_to_string(self.dir.join("pid")).unwrap();
        assert!(Command::new("kill").args([&format!("-{name}"), &id]).status().unwrap().success());
    }

    /// Makes the window whole again, after a `before` that made it small.
    fn enlarge(&self) {
        let tty = fs::read_to_string(self.dir.join("tty")).unwrap();
        let rows = ROWS.to_string();
        assert!(Command::new("stty").args(["-F", tty.trim(), "rows", &rows]).status().unwrap().success());
    }

    /// Whether stix noted that the splash was seen.
    fn marked(&self) -> bool {
        self.dir.join("stix-splash-shown").exists()
    }

    fn screen(&self) -> String {
        self.seen.lock().unwrap().text()
    }

    fn checks(&self) -> usize {
        fs::read_to_string(self.dir.join("checks")).map_or(0, |t| t.lines().count())
    }

    /// The process of the last copying that began.
    fn copying(&self) -> Option<String> {
        fs::read_to_string(self.dir.join("checks")).ok()?.lines().last().map(str::to_string)
    }

    /// Waits until `there`; the screen is shown when that takes too long.
    fn until(&self, what: &str, there: impl Fn(&Self) -> bool) {
        let from = Instant::now();
        while !there(self) {
            assert!(from.elapsed() < WAIT, "{what}: not within {WAIT:?}\n{}", self.screen());
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// How the dashboard ended, once it did, with the terminal as it was before.
    fn end(mut self) -> String {
        self.until("the end", |s| fs::read_to_string(s.dir.join("after")).is_ok_and(|t| t.ends_with('\n')));
        let file = |name: &str| fs::read_to_string(self.dir.join(name)).unwrap();
        assert_eq!(file("before"), file("after"), "the terminal's settings");
        let code = file("code").trim().to_string();
        self.script.wait().unwrap();
        code
    }
}

/// A test that fails leaves nothing behind either.
impl Drop for Sitting {
    fn drop(&mut self) {
        // The dashboard's own process, should it live on without its terminal.
        let id = fs::read_to_string(self.dir.join("pid")).unwrap_or_default();
        if !id.is_empty() && !self.dir.join("code").exists() {
            let _ = Command::new("kill").args(["-KILL", &id]).stderr(Stdio::null()).status();
        }
        let _ = self.script.kill();
        let _ = self.script.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Not a test of its own: what the others run in their terminal.
#[test]
fn the_dashboard_itself() {
    let Ok(role) = std::env::var(ROLE) else { return };
    let dir = PathBuf::from(std::env::var_os("STIX_TEST_DIR").unwrap());
    fs::write(dir.join("pid"), std::process::id().to_string()).unwrap();
    // Should even the one that runs the test be killed, this doesn't stay for long.
    thread::spawn(|| {
        thread::sleep(5 * WAIT);
        std::process::exit(9);
    });
    let expect = ["web03".to_string()].into();
    let cfg = Config { hub: "10.77.0.1".into(), user: "vitals".into(), expect, desktops: None };
    let mut app = App::new(&cfg.hub, Local { offset: 0 }, 0);
    let paths = Paths::under(&dir, None, None);
    // Stands in for another stix that is checking.
    let _other = (role == "waits").then(|| fetch::lock(&paths, &fetch::LIMITS, &|_| ()).unwrap());
    if role == "crash" {
        let _ = run::in_terminal(|_| {
            let _keys = run::read_keys();
            fs::write(dir.join("ready"), "").unwrap();
            wait_for(&dir.join("typed"));
            thread::sleep(Duration::from_millis(300));
            panic!("on purpose");
        });
    }
    if role == "stuck" || role == "blocked" {
        let _signals = signals::Signals::listen().unwrap();
        let _ = run::in_terminal(|_| {
            fs::write(dir.join("ready"), "").unwrap();
            // Until the terminal takes no more; then this waits with the output locked.
            let filling = if role == "blocked" { usize::MAX } else { 0 };
            for _ in 0..filling {
                let _ = std::io::stdout().lock().write_all(&[b'x'; 1000]);
                fs::write(dir.join("wrote"), "").unwrap();
            }
            thread::sleep(WAIT);
            Ok(())
        });
    }
    let marker = Marker::in_folder(&dir, setup::euid().ok());
    // Only the tests of the splash have one: longer than any of them waits, or gone soon.
    let splash = match role.as_str() {
        "splash" => Some((Art::Braille, 5 * WAIT, marker)),
        "brief" => Some((Art::Braille, Duration::from_millis(500), marker)),
        _ => None,
    };
    let ended = run::dashboard(&mut app, &cfg, &paths, EVERY, splash);
    if let Err(e) = ended {
        fs::write(dir.join("error"), e.to_string()).unwrap();
        std::process::exit(3);
    }
    std::process::exit(0);
}

fn wait_for(file: &Path) {
    let from = Instant::now();
    while !file.exists() {
        assert!(from.elapsed() < WAIT, "{}: not within {WAIT:?}", file.display());
        thread::sleep(Duration::from_millis(10));
    }
}

/// Half a key sequence, or one that nobody knows: the library that reads the keys then waits for
/// the next byte. The dashboard must not wait with it: the running check would stay on the screen
/// for as long as nobody pressed a key, and no other would start.
#[test]
fn half_a_key_holds_up_only_the_keys() {
    let sit = |(tag, half): (&str, &'static [u8])| {
        let mut s = Sitting::down(tag, "dashboard", "");
        s.until("the first check's end", |s| s.screen().contains("   next "));
        s.press(b"r");
        s.until("a check", |s| s.checks() == 2 && s.screen().contains("● checking"));
        s.press(half);
        s.until("that check's end", |s| s.screen().contains("   next "));
        s.until("two more checks, by themselves", |s| s.checks() >= 4);
        // The first ends what was begun, whatever that was; the next is read as always.
        s.press(b"~");
        thread::sleep(Duration::from_millis(300));
        s.press(b"q");
        assert_eq!(s.end(), "0", "{tag}");
    };
    let halves: [(&str, &[u8]); 3] = [("alt-bracket", b"\x1b["), ("alt-o", b"\x1bO"), ("unknown", b"\x1b[99~")];
    let all: Vec<_> = halves.into_iter().map(|h| thread::spawn(move || sit(h))).collect();
    for one in all {
        one.join().unwrap();
    }
}

#[test]
fn a_crash_gives_the_terminal_back_while_half_a_key_waits() {
    let mut s = Sitting::down("crash", "crash", "");
    wait_for(&s.dir.join("ready"));
    s.press(b"\x1b[");
    fs::write(s.dir.join("typed"), "").unwrap();
    assert_eq!(s.end(), "101");
}

/// Many keys at once are all taken, in their order.
#[test]
fn no_key_is_lost() {
    let mut s = Sitting::down("many", "dashboard", "");
    s.until("the dashboard", |s| s.screen().contains("   next "));
    // What the screen shows, line for line, says how many keys were taken; only its first line
    // also shows the checks.
    let mut help = App { screen: Screen::Help, ..App::new("10.77.0.1", Local { offset: 0 }, 0) };
    let mut down = |s: &Sitting, n: usize| {
        help.scroll = n;
        let want = screen(&help, COLS as u16, ROWS as u16);
        s.until(&format!("{n} lines down"), |s| s.screen().lines().skip(1).map(str::trim_end).eq(want.lines().skip(1)));
    };
    let (up, dn) = (&b"\x1b[A"[..], &b"\x1b[B"[..]);
    s.press(b"?");
    down(&s, 0);
    // More at once than wait while the screen is drawn (`KEYS`).
    s.press(&dn.repeat(150));
    down(&s, 150);
    s.press(&[up.repeat(90), dn.repeat(50)].concat());
    down(&s, 110);
    s.press(&up.repeat(109));
    down(&s, 1);
    s.press(b"\x1b");
    s.until("the dashboard again", |s| s.screen().contains("╭─ Servers "));
    s.press(b"q");
    assert_eq!(s.end(), "0");
}

/// The key that skips the splash is used up, `q` and F1 (three bytes) too: the dashboard opens,
/// and the next key is its first. The check began behind the splash.
#[test]
fn any_key_skips_the_splash_and_does_nothing_else() {
    let sit = |(tag, key): (&str, &'static [u8])| {
        let mut s = Sitting::down(tag, "splash", "");
        s.until("the splash", |s| s.screen().contains("● asking the hub"));
        s.until("the first check", |s| s.checks() == 1 && s.screen().contains("✓ saved copies"));
        s.press(key);
        s.until("the dashboard", |s| s.screen().contains("╭─ Servers "));
        s.until("the check's end", |s| s.screen().contains("   next "));
        assert!(!s.screen().contains("Servers > "), "{tag}\n{}", s.screen());
        s.press(b"q");
        assert_eq!(s.end(), "0", "{tag}");
    };
    let keys: [(&str, &[u8]); 3] = [("skip-q", b"q"), ("skip-f1", b"\x1bOP"), ("skip-r", b"r")];
    let all: Vec<_> = keys.into_iter().map(|k| thread::spawn(move || sit(k))).collect();
    for one in all {
        one.join().unwrap();
    }
}

/// Without a key it ends by itself, and doesn't wait for the hub.
#[test]
fn the_splash_makes_way_for_the_running_check() {
    let mut s = Sitting::down("brief", "brief", "");
    s.until("the dashboard, checking", |s| s.screen().contains("╭─ Servers ") && s.screen().contains("● checking"));
    s.press(b"q");
    assert_eq!(s.end(), "0");
}

/// Ctrl-C ends stix from everywhere, as `q` does on the dashboard: the terminal is as it was, and
/// the copying that runs is stopped.
#[test]
fn ctrl_c_quits_from_everywhere() {
    // How stix is started, the keys before it, and what shows then.
    let sit = |(tag, role, keys, shows): (&str, &str, &'static [u8], &str)| {
        let mut s = Sitting::down(tag, role, "");
        let waits = role == "waits";
        s.until("the start", |s| {
            let begun = if waits { s.screen().contains("waiting for another stix") } else { s.checks() == 1 };
            begun && s.screen().contains(if role == "splash" { "asking the hub" } else { "╭─ Servers " })
        });
        s.press(keys);
        s.until(shows, |s| s.screen().contains(shows));
        s.press(b"\x03");
        let copying = s.copying();
        assert_eq!(s.end(), "0", "{tag}");
        assert_eq!(copying.is_none(), waits, "{tag}");
        assert!(copying.is_none_or(|id| !Path::new(&format!("/proc/{id}")).exists()), "{tag}: sftp goes on");
    };
    let all: [(&str, &str, &[u8], &str); 6] = [
        ("c-splash", "splash", b"", "asking the hub"),
        ("c-dashboard", "dashboard", b"", "╭─ Servers "),
        ("c-page", "dashboard", b"?", "Servers > Help"),
        ("c-log", "dashboard", b"l", "Servers > Problem log"),
        ("c-window", "dashboard", b"lc", "Clear the problem log?"),
        ("c-waits", "waits", b"", "waiting for another stix"),
    ];
    let all: Vec<_> = all.into_iter().map(|one| thread::spawn(move || sit(one))).collect();
    for one in all {
        one.join().unwrap();
    }
}

/// Whether this test was started to ignore a signal, as in a job in the background: then what it
/// starts ignores that too.
fn ignores(signal: i32) -> bool {
    signals::ignored(&fs::read_to_string("/proc/self/status").unwrap(), signal)
}

/// `kill`, a session that ends, and the like, on the splash and on the dashboard: the terminal is
/// as before, the copying that ran is stopped, and the shell sees which signal it was.
#[test]
fn a_signal_gives_the_terminal_back() {
    let sit = |(name, number, role): (&str, i32, &str)| {
        let s = Sitting::down(&format!("{role}-{name}"), role, "");
        s.until("the start", |s| {
            s.checks() == 1 && s.screen().contains(if role == "splash" { "asking the hub" } else { "● checking" })
        });
        let copying = s.copying().unwrap();
        s.signal(name);
        assert_eq!(s.end(), (128 + number).to_string(), "{role}, {name}");
        assert!(!Path::new(&format!("/proc/{copying}")).exists(), "{role}, {name}: sftp goes on");
    };
    let all = [("TERM", 15), ("HUP", 1), ("INT", 2), ("QUIT", 3)].into_iter().filter(|s| !ignores(s.1));
    let all = all.flat_map(|(name, number)| ["splash", "dashboard"].map(|role| (name, number, role)));
    let all: Vec<_> = all.map(|one| thread::spawn(move || sit(one))).collect();
    for one in all {
        one.join().unwrap();
    }
}

/// Two signals close together are one end: the dashboard still has the time to give the terminal back.
#[test]
fn a_second_signal_soon_after_changes_nothing() {
    let sit = |(gap, (first, number), second): (u64, (&str, i32), &str)| {
        let tag = format!("{first}-{second}-{gap}");
        let s = Sitting::down(&tag, "dashboard", "");
        s.until("the start", |s| s.checks() == 1 && s.screen().contains("● checking"));
        let copying = s.copying().unwrap();
        let from = Instant::now();
        s.signal(first);
        thread::sleep(Duration::from_millis(gap));
        // It may have ended already.
        let id = fs::read_to_string(s.dir.join("pid")).unwrap();
        let _ = Command::new("kill").args([&format!("-{second}"), &id]).stderr(Stdio::null()).status();
        // On a very busy builder it can come so late that it counts.
        let soon = from.elapsed() < Duration::from_secs(1);
        let code = s.end();
        assert!(code == (128 + number).to_string() || !soon, "{tag}: {code}");
        assert!(!Path::new(&format!("/proc/{copying}")).exists(), "{tag}: sftp goes on");
    };
    let hup = if ignores(1) { ("TERM", 15) } else { ("HUP", 1) };
    let gaps = [10, 30, 60, 100, 150, 200, 300];
    let all = gaps.into_iter().flat_map(|gap| [(gap, ("TERM", 15), "TERM"), (gap, hup, "TERM")]);
    let all: Vec<_> = all.map(|one| thread::spawn(move || sit(one))).collect();
    for one in all {
        one.join().unwrap();
    }
}

/// Where stix can't end by itself, a second signal ends it at once, whichever it is, and without
/// one it takes a few seconds. The terminal is as before also then, and where it takes no more
/// output at least its settings are.
#[test]
fn a_signal_ends_a_stix_that_is_stuck() {
    let sit = |role: &'static str, second: Option<(&str, i32)>| {
        let tag = format!("{role}-{}", second.map_or("one", |_| "two"));
        let s = Sitting::down(&tag, role, "");
        wait_for(&s.dir.join("ready"));
        if role == "blocked" {
            s.blocked.store(true, Ordering::SeqCst);
            let written = || fs::metadata(s.dir.join("wrote")).and_then(|m| m.modified()).ok();
            s.until("the terminal to be full", |_| {
                let before = written();
                thread::sleep(Duration::from_millis(500));
                before.is_some() && before == written()
            });
        }
        let from = Instant::now();
        s.signal("TERM");
        thread::sleep(Duration::from_millis(1500));
        assert!(!s.dir.join("code").exists(), "{tag}: the first alone doesn't end it");
        if let Some((name, _)) = second {
            s.signal(name);
        }
        let id = fs::read_to_string(s.dir.join("pid")).unwrap();
        s.until("stix's end", |_| !Path::new(&format!("/proc/{id}")).exists());
        // The shell also has something to say about it.
        s.blocked.store(false, Ordering::SeqCst);
        let seen = s.seen.clone();
        assert_eq!(s.end(), (128 + second.map_or(15, |s| s.1)).to_string(), "{tag}");
        let took = from.elapsed();
        if role == "stuck" {
            let old = || seen.lock().map(|s| !s.own_screen && s.cursor).unwrap();
            while !old() {
                assert!(from.elapsed() < WAIT, "{tag}: the shell's screen isn't back");
                thread::sleep(Duration::from_millis(20));
            }
        }
        assert!(second.is_some() || took >= Duration::from_secs(5), "{tag}: {took:?}");
    };
    // How it ended says that it was the second.
    let second = if ignores(1) { ("TERM", 15) } else { ("HUP", 1) };
    let all = ["stuck", "blocked"].into_iter().flat_map(|role| [(role, None), (role, Some(second))]);
    let all: Vec<_> = all.map(|(role, second)| thread::spawn(move || sit(role, second))).collect();
    for one in all {
        one.join().unwrap();
    }
}

/// The terminal's window is closed: the shell in it ends, and the system tells stix so.
#[test]
fn it_ends_with_its_terminal() {
    if ignores(1) {
        return;
    }
    let mut s = Sitting::down("closed", "dashboard", "");
    s.until("the start", |s| s.checks() == 1 && s.screen().contains("● checking"));
    let copying = s.copying().unwrap();
    s.script.kill().unwrap();
    s.script.wait().unwrap();
    let id = fs::read_to_string(s.dir.join("pid")).unwrap();
    s.until("the end", |_| !Path::new(&format!("/proc/{id}")).exists());
    assert!(!Path::new(&format!("/proc/{copying}")).exists(), "sftp goes on");
}

/// In a window that is too small only the message about it shows, and `q` does what it says.
#[test]
fn q_quits_where_the_window_is_too_small() {
    let mut s = Sitting::down("small", "dashboard", "stty rows 10;");
    let says = |s: &Sitting| s.screen().contains("press q to quit");
    s.until("the message", says);
    s.press(b"q");
    assert_eq!(s.end(), "0");
}

/// Every other key is ignored there: once the window is large enough, the dashboard is as it was,
/// and a splash that nobody could see is still to come.
#[test]
fn the_keys_do_nothing_where_the_window_is_too_small() {
    let sit = |(tag, role, shows): (&str, &str, &str)| {
        let mut s = Sitting::down(tag, role, "stty rows 10;");
        s.until("the message", |s| s.screen().contains("press q to quit"));
        s.press(b"lc");
        thread::sleep(Duration::from_millis(600));
        assert!(!s.marked(), "{tag}: nobody saw it");
        s.enlarge();
        s.until(shows, |s| s.screen().contains(shows));
        assert!(!s.screen().contains("Problem log"), "{tag}\n{}", s.screen());
        if role == "splash" {
            s.until("the note that it was seen", Sitting::marked);
            s.press(b"l");
            s.until("the dashboard", |s| s.screen().contains("╭─ Servers "));
        }
        assert_eq!(s.marked(), role == "splash", "{tag}");
        s.press(b"q");
        assert_eq!(s.end(), "0", "{tag}");
    };
    let all = [("small-keys", "dashboard", "╭─ Servers "), ("small-splash", "splash", "asking the hub")];
    let all: Vec<_> = all.into_iter().map(|one| thread::spawn(move || sit(one))).collect();
    for one in all {
        one.join().unwrap();
    }
}

/// Another stix is checking, and this one waits for it: the keys work, and `q` ends it at once.
#[test]
fn a_dashboard_that_waits_for_another_stix_can_be_left() {
    let mut s = Sitting::down("waits", "waits", "");
    s.until("the wait", |s| s.screen().contains("waiting for another stix"));
    s.press(b"?");
    s.until("the help", |s| s.screen().contains("Servers > Help"));
    s.press(b"\x1b");
    s.until("the wait again", |s| {
        s.screen().contains("╭─ Servers ") && s.screen().contains("waiting for another stix")
    });
    assert_eq!(s.checks(), 0, "nothing is copied meanwhile");
    let from = Instant::now();
    s.press(b"q");
    assert_eq!(s.end(), "0");
    assert!(from.elapsed() < Duration::from_secs(40), "{:?}", from.elapsed());
}

/// The terminal's window was closed, and nothing told stix (`nohup`).
#[test]
fn it_ends_when_the_terminal_is_gone() {
    let mut s = Sitting::down("gone", "dashboard", "trap '' HUP;");
    s.until("the dashboard", |s| s.screen().contains("   next "));
    s.script.kill().unwrap();
    s.script.wait().unwrap();
    s.until("the end", |s| s.dir.join("after").exists());
    assert_eq!(fs::read_to_string(s.dir.join("code")).unwrap(), "3\n", "with an error, and no panic");
    let why = fs::read_to_string(s.dir.join("error")).unwrap();
    assert!(why.starts_with("terminal: ") || why.contains("terminal"), "{why}");
}
