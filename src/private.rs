//! Files and folders only this user may read: the cache and the problem log say which servers
//! there are, who logs in to them and what is wrong with them.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use crate::error::{Ctx, Error, ErrorKind, Result};
use crate::vitals;

/// Everything for group and others.
const OTHERS: u32 = 0o077;
/// The most that [`TextFile::read`] takes in, in bytes: far more than any config holds.
pub const TEXT_MAX: u64 = 1024 * 1024;

/// Linux's `O_NONBLOCK`: opening a pipe with it doesn't wait for the other end. The standard
/// library has no name for it. The kernel gives it this value on every architecture but these
/// few old ones, where stix then doesn't compile.
#[cfg(not(any(
    target_arch = "mips",
    target_arch = "mips32r6",
    target_arch = "mips64",
    target_arch = "mips64r6",
    target_arch = "sparc",
    target_arch = "sparc64"
)))]
pub const O_NONBLOCK: i32 = 0o4000;

/// Creates the folder `path` with mode 700, or takes group and others off an existing one.
/// Folders above it are created with the usual mode: they are not only stix's.
///
/// # Errors
/// The folder can't be created.
pub fn dir(path: &Path) -> Result<()> {
    let creating = || format!("creating {}", path.display());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).ctx(creating)?;
    }
    match DirBuilder::new().mode(0o700).create(path) {
        Err(_) if path.is_dir() => {
            close(fs::metadata(path), |p| fs::set_permissions(path, p));
            Ok(())
        }
        made => made.ctx(creating),
    }
}

/// Whether something other than a file is at `path`: a folder, a pipe, a device. Those must not
/// be opened: a pipe waits for its other end, for ever.
pub fn not_a_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| !m.is_file())
}

/// Whether a folder with something in it is at `path`. Such a one is someone's data: only an
/// empty one is ever removed to make room for a file.
pub fn full_folder(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|mut d| d.next().is_some())
}

/// A text file that was opened, and what the system says about the opened file.
pub struct TextFile {
    file: File,
    pub about: fs::Metadata,
}

/// Opens the text file `path`; `None` when something else is there, such as a pipe. What was
/// opened is asked for its kind, so nothing can take its place in between. [`not_a_file`] comes
/// first all the same: opening some devices does something.
///
/// # Errors
/// There is nothing, a folder (`IsADirectory`), or it can't be opened.
pub fn open_text(path: &Path) -> io::Result<Option<TextFile>> {
    if not_a_file(path) && !path.is_dir() {
        return Ok(None);
    }
    let file = OpenOptions::new().read(true).custom_flags(O_NONBLOCK).open(path)?;
    let about = file.metadata()?;
    if about.is_dir() {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    Ok(about.is_file().then_some(TextFile { file, about }))
}

impl TextFile {
    /// The whole text.
    ///
    /// # Errors
    /// It can't be read, is no UTF-8 (`InvalidData`) or is larger than [`TEXT_MAX`]
    /// (`FileTooLarge`), of which no more is read.
    pub fn read(self) -> io::Result<String> {
        let mut bytes = Vec::new();
        self.file.take(TEXT_MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > TEXT_MAX {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

/// A path as a message shows it: what would disturb the screen or start a new line is escaped.
pub fn shown(path: &Path) -> String {
    let escape = |c: char| if vitals::hidden(c) { c.escape_unicode().to_string() } else { c.to_string() };
    path.to_string_lossy().chars().map(escape).collect()
}

/// The error for something [`not_a_file`] at `path`.
pub fn refused(path: &Path) -> Error {
    Error::new(ErrorKind::Io, format!("{} is not a regular file; move it away", shown(path)))
}

/// Opens the file `path` for writing as `how` says, creating it with mode 600, or taking group
/// and others off an existing one before anything is written.
///
/// # Errors
/// The file can't be opened, or is something else than a file.
pub fn open(path: &Path, how: &mut OpenOptions) -> Result<File> {
    if not_a_file(path) {
        return Err(refused(path));
    }
    let f = how.create(true).mode(0o600).open(path).ctx(|| format!("opening {}", path.display()))?;
    close(f.metadata(), |p| f.set_permissions(p));
    Ok(f)
}

/// Takes group and others off the file `path`, if it is there. Nothing is written to it.
pub fn tighten(path: &Path) {
    if not_a_file(path) {
        return;
    }
    if let Ok(f) = File::open(path) {
        close(f.metadata(), |p| f.set_permissions(p));
    }
}

/// Takes group and others off. Where that can't be done (a file system without modes), stix
/// goes on as before: watching the servers matters more.
fn close(meta: io::Result<fs::Metadata>, set: impl Fn(Permissions) -> io::Result<()>) {
    if let Ok(mode) = meta.map(|m| m.permissions().mode()) {
        if mode & OTHERS != 0 {
            let _ = set(Permissions::from_mode(mode & 0o7777 & !OTHERS));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::{try_lock, Paths};
    use crate::problemlog;
    use crate::side::Side;
    use crate::since::Starts;
    use crate::status::{Problem, ProblemKind};
    use std::path::PathBuf;
    use std::time::SystemTime;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o7777
    }

    fn set(path: &Path, mode: u32) {
        fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
    }

    fn home(tag: &str) -> (PathBuf, Paths) {
        let d = std::env::temp_dir().join(format!("stix-private-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let paths = Paths::under(&d, None, None);
        (d, paths)
    }

    #[test]
    fn the_cache_folder_is_private() {
        let (d, paths) = home("cache");
        drop(try_lock(&paths).unwrap());
        assert_eq!(mode(&paths.cache), 0o700, "new");
        for (before, after) in [(0o755, 0o700), (0o775, 0o700), (0o500, 0o500)] {
            set(&paths.cache, before);
            let _ = try_lock(&paths);
            assert_eq!(mode(&paths.cache), after, "was {before:o}");
        }
        set(&paths.cache, 0o700);
        let above = paths.cache.parent().unwrap();
        set(above, 0o755);
        drop(try_lock(&paths).unwrap());
        assert_eq!(mode(above), 0o755, "not only stix's");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_problem_log_is_private() {
        let (d, paths) = home("log");
        let problem = |n: usize| [Problem::new(ProblemKind::Unit, "a", "x.service", format!("{n}"))];
        let now = SystemTime::now();
        problemlog::record(&paths.log, Side::Servers, &problem(0), &Starts::new(), now).unwrap();
        assert_eq!(mode(&paths.log), 0o600, "new");
        set(&paths.log, 0o644);
        problemlog::record(&paths.log, Side::Servers, &[], &Starts::new(), now).unwrap();
        assert_eq!(mode(&paths.log), 0o600, "written to");
        set(&paths.log, 0o644);
        // What a crash left behind has its old mode too.
        let left = paths.log.with_extension("log.stix-tmp");
        fs::write(&left, "a long line that was left behind\n".repeat(9)).unwrap();
        set(&left, 0o644);
        problemlog::clear_keep_open(&paths.log).unwrap();
        assert_eq!(mode(&paths.log), 0o600, "cleared");
        assert!(!fs::read_to_string(&paths.log).unwrap().contains("left behind"));
        fs::remove_dir_all(&d).unwrap();
    }

    /// Also when nothing changed, which is most checks, and only stix's own folder.
    #[test]
    fn every_check_closes_the_log_and_its_folder() {
        let (d, _) = home("logdir");
        let state = d.join("elsewhere");
        let paths = Paths::under(&d, Some(state.clone()), None);
        let now = SystemTime::now();
        let folder = paths.log.parent().unwrap();
        problemlog::record(&paths.log, Side::Servers, &[], &Starts::new(), now).unwrap();
        assert_eq!((mode(folder), mode(&paths.log)), (0o700, 0o600), "new");
        set(folder, 0o755);
        set(&paths.log, 0o664);
        set(&state, 0o755);
        let before = fs::read(&paths.log).unwrap();
        assert!(problemlog::record(&paths.log, Side::Servers, &[], &Starts::new(), now).unwrap().is_empty());
        assert_eq!((mode(folder), mode(&paths.log)), (0o700, 0o600), "nothing to write");
        assert_eq!(fs::read(&paths.log).unwrap(), before);
        assert_eq!(mode(&state), 0o755, "not only stix's");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_where_the_folder_belongs_is_named() {
        let (d, paths) = home("file");
        fs::create_dir_all(paths.cache.parent().unwrap()).unwrap();
        fs::write(&paths.cache, "").unwrap();
        let err = dir(&paths.cache).unwrap_err().to_string();
        assert!(err.contains(&format!("creating {}", paths.cache.display())), "{err}");
        fs::remove_dir_all(&d).unwrap();
    }
}
