//! How the user's files are reached: listed, opened, swapped, renamed.
//!
//! On a desktop a path is enough, and that is what every path here is unless
//! an app says otherwise ([`Disk`]). Android gives an app no paths, only a
//! folder the user picked: there the app writes a [`Storage`] on top of what
//! the system offers and [`mount`]s it under a made-up folder
//! ("/picked/1"). Everything in this crate then takes paths below it like any
//! other ("/picked/1/Album/song.mp3").
//!
//! Only the user's files go through here. The app's own (kept covers,
//! journals, temporary files) are always on the disk.

use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    pub len: u64,
    pub modified: Option<SystemTime>,
    pub readonly: bool,
}

/// Something in a folder.
#[derive(Debug, Clone)]
pub struct Item {
    pub path: PathBuf,
    pub folder: bool,
    /// When the listing tells it anyway; asked for otherwise.
    pub meta: Option<Meta>,
}

/// A place files are kept in. All paths are whole ones, below the folder it
/// is mounted under. Called from several threads at once.
pub trait Storage: Send + Sync {
    /// What is in this one folder.
    fn list(&self, folder: &Path) -> Result<Vec<Item>>;

    /// `ErrorKind::NotFound` when there is no such file.
    fn meta(&self, path: &Path) -> Result<Meta>;

    /// An existing file, at its start; `write` = for reading and writing. It
    /// must allow seeking (on Android: a file descriptor opened "r" or "rw").
    fn open(&self, path: &Path, write: bool) -> Result<File>;

    /// A new, empty file in `folder`, for reading and writing, with a name no
    /// other has that starts with `prefix`.
    fn create(&self, folder: &Path, prefix: &str) -> Result<(PathBuf, File)>;

    /// `new` takes the place and the name of `old`. When this takes several
    /// steps, `new` must be there under one of the two names after each.
    fn swap_in(&self, new: &Path, old: &Path) -> Result<()>;

    /// Within a folder. Never onto an existing file.
    fn rename(&self, from: &Path, to: &Path) -> Result<()>;

    fn remove(&self, path: &Path) -> Result<()>;

    /// `ErrorKind::Unsupported` when it can't be told.
    fn free_space(&self, folder: &Path) -> Result<u64>;

    /// Is the name taken?
    fn exists(&self, path: &Path) -> bool {
        self.meta(path).is_ok()
    }

    /// All files below `root`, without hidden ones and hidden folders. Folders
    /// below it that can't be opened are left out. `found` counts them.
    fn files(&self, root: &Path, found: &AtomicUsize) -> Result<Vec<Item>> {
        let mut out = Vec::new();
        let mut todo = self.list(root)?;
        while let Some(i) = todo.pop() {
            if i.path.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.')) {
                continue;
            }
            match i.folder {
                true => todo.extend(self.list(&i.path).unwrap_or_default()),
                false => {
                    found.fetch_add(1, Ordering::Relaxed);
                    out.push(i);
                }
            }
        }
        Ok(out)
    }

    /// The file itself when `path` is a link to it.
    fn resolve(&self, path: &Path) -> Result<PathBuf> {
        Ok(path.to_path_buf())
    }

    /// Whether any program can open these paths.
    fn on_disk(&self) -> bool {
        false
    }
}

// ── The disk ──────────────────────────────────────────────────────────────────

pub struct Disk;

impl From<std::fs::Metadata> for Meta {
    fn from(m: std::fs::Metadata) -> Meta {
        Meta { len: m.len(), modified: m.modified().ok(), readonly: m.permissions().readonly() }
    }
}

impl Storage for Disk {
    fn list(&self, folder: &Path) -> Result<Vec<Item>> {
        let all = std::fs::read_dir(folder)?.flatten();
        Ok(all.map(|e| Item { path: e.path(), folder: e.file_type().is_ok_and(|t| t.is_dir()), meta: None }).collect())
    }

    fn meta(&self, path: &Path) -> Result<Meta> {
        std::fs::metadata(path).map(Meta::from)
    }

    fn open(&self, path: &Path, write: bool) -> Result<File> {
        File::options().read(true).write(write).open(path)
    }

    fn create(&self, folder: &Path, prefix: &str) -> Result<(PathBuf, File)> {
        let (file, path) = tempfile::Builder::new().prefix(prefix).tempfile_in(folder)?.keep().map_err(|e| e.error)?;
        Ok((path, file))
    }

    fn swap_in(&self, new: &Path, old: &Path) -> Result<()> {
        std::fs::set_permissions(new, std::fs::metadata(old)?.permissions())?;
        std::fs::rename(new, old)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        std::fs::rename(from, to)
    }

    fn remove(&self, path: &Path) -> Result<()> {
        std::fs::remove_file(path)
    }

    fn free_space(&self, _folder: &Path) -> Result<u64> {
        #[cfg(feature = "desktop")]
        return fs4::available_space(_folder);
        #[cfg(not(feature = "desktop"))]
        Err(ErrorKind::Unsupported.into())
    }

    /// A link counts, even when what it points to is gone.
    fn exists(&self, path: &Path) -> bool {
        path.symlink_metadata().is_ok()
    }

    /// Through links as well.
    fn files(&self, root: &Path, found: &AtomicUsize) -> Result<Vec<Item>> {
        std::fs::read_dir(root)?;
        let visible = |e: &walkdir::DirEntry| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.');
        let all = walkdir::WalkDir::new(root).follow_links(true).into_iter().filter_entry(visible).flatten();
        let files = all.filter(|e| e.file_type().is_file()).inspect(|_| {
            found.fetch_add(1, Ordering::Relaxed);
        });
        Ok(files.map(|e| Item { path: e.into_path(), folder: false, meta: None }).collect())
    }

    fn resolve(&self, path: &Path) -> Result<PathBuf> {
        path.canonicalize()
    }

    fn on_disk(&self) -> bool {
        true
    }
}

// ── Mounting ──────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct Mounted {
    under: PathBuf,
    storage: Arc<dyn Storage>,
    /// Where swaps under way are noted.
    notes: PathBuf,
    /// Copies that are the only one left of their file: a cut-off swap that
    /// couldn't be finished yet.
    waiting: Vec<PathBuf>,
}

static MOUNTED: RwLock<Vec<Mounted>> = RwLock::new(Vec::new());

/// From now on `storage` has everything below `under` (which should be no real
/// folder). Swaps that were cut off there, when the app was killed say, are
/// finished first; so do this before [`crate::video::recover`]. `notes` is a
/// folder of the app's own for them, a different one for each `under`, and the
/// same at every start.
pub fn mount(under: &Path, storage: Arc<dyn Storage>, notes: &Path) {
    let waiting = finish_swaps(&*storage, notes);
    let mut all = MOUNTED.write().unwrap_or_else(|e| e.into_inner());
    all.retain(|m| m.under != under);
    all.push(Mounted { under: under.to_path_buf(), storage, notes: notes.to_path_buf(), waiting });
    // "/a/b" before "/a".
    all.sort_by_key(|m| std::cmp::Reverse(m.under.components().count()));
}

pub fn unmount(under: &Path) {
    MOUNTED.write().unwrap_or_else(|e| e.into_inner()).retain(|m| m.under != under);
}

/// Where this crate makes its temporary files, for a system without a common
/// folder for them (Android: the app's cache folder). Once, at the start.
pub fn set_temp_dir(dir: &Path) -> std::result::Result<(), PathBuf> {
    tempfile::env::override_temp_dir(dir)
}

fn mounted(path: &Path) -> Option<Mounted> {
    let all = MOUNTED.read().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|m| path.starts_with(&m.under)).cloned()
}

/// The storage that has `path`.
pub(crate) fn of(path: &Path) -> Arc<dyn Storage> {
    mounted(path).map_or_else(|| Arc::new(Disk) as Arc<dyn Storage>, |m| m.storage)
}

pub(crate) fn open(path: &Path) -> Result<File> {
    of(path).open(path, false)
}

pub(crate) fn open_to_write(path: &Path) -> Result<File> {
    of(path).open(path, true)
}

pub(crate) fn meta(path: &Path) -> Result<Meta> {
    of(path).meta(path)
}

pub(crate) fn exists(path: &Path) -> bool {
    of(path).exists(path)
}

/// Is this copy all that is left of its file?
pub(crate) fn is_waiting(copy: &Path) -> bool {
    mounted(copy).is_some_and(|m| m.waiting.iter().any(|w| w == copy))
}

fn finish_swaps(storage: &dyn Storage, notes: &Path) -> Vec<PathBuf> {
    let mut waiting = Vec::new();
    for note in std::fs::read_dir(notes).into_iter().flatten().flatten().map(|e| e.path()) {
        if note.extension().is_none_or(|e| e != "swap") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&note) else { continue };
        // Cut short while it was written: the swap hadn't begun.
        let parts: Vec<&str> = text.split('\0').collect();
        if let [new, old, "end"] = parts[..] {
            let (new, old) = (Path::new(new), Path::new(old));
            let gone = |p: &Path| storage.meta(p).is_err_and(|e| e.kind() == ErrorKind::NotFound);
            // Only when it is sure what is there. (The folder may be out of
            // reach just now.)
            let over = match (gone(new), gone(old)) {
                (true, _) => true,
                (false, true) => storage.rename(new, old).is_ok(),
                (false, false) => storage.meta(old).is_ok() && storage.remove(new).is_ok(),
            };
            if !over {
                waiting.push(new.to_path_buf());
                continue;
            }
        }
        let _ = std::fs::remove_file(&note);
    }
    waiting
}

// ── A new version of a file ───────────────────────────────────────────────────

/// A file being written next to the one it will replace. Removed when dropped
/// before that.
pub(crate) struct Beside {
    storage: Arc<dyn Storage>,
    notes: Option<PathBuf>,
    pub path: PathBuf,
    file: Option<File>,
    keep: bool,
}

impl Beside {
    pub fn new(original: &Path, prefix: &str) -> Result<Beside> {
        let notes = mounted(original).map(|m| m.notes);
        let storage = of(original);
        let folder = original.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let (path, file) = storage.create(folder, prefix)?;
        Ok(Beside { storage, notes, path, file: Some(file), keep: false })
    }

    pub fn file(&mut self) -> &mut File {
        self.file.as_mut().expect("open until it is swapped in")
    }

    /// Put it in the place of `original`.
    pub fn replace(mut self, original: &Path) -> Result<()> {
        self.file().sync_all()?;
        self.file = None;
        let note = match &self.notes {
            None => None,
            Some(dir) => {
                let (Some(new), Some(old)) = (self.path.to_str(), original.to_str()) else {
                    return Err(Error::other("the file name isn't valid text"));
                };
                std::fs::create_dir_all(dir)?;
                let mut f = tempfile::Builder::new().suffix(".swap").tempfile_in(dir)?;
                f.write_all(format!("{new}\0{old}\0end").as_bytes())?;
                f.as_file().sync_all()?;
                Some(f.into_temp_path())
            }
        };
        let mut result = self.storage.swap_in(&self.path, original);
        if result.is_err() && self.storage.meta(original).is_err() {
            // The old one is gone already: this is the only one now.
            result = self.storage.rename(&self.path, original);
            if let Err(e) = &result {
                self.keep = true;
                let _ = note.map(|n| n.keep());
                let name = self.path.file_name().unwrap_or_default().to_string_lossy();
                return Err(Error::other(format!("{e}. The file is now called {name}")));
            }
        }
        self.keep = result.is_ok();
        result
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        // Closed first: Windows doesn't delete open files.
        self.file = None;
        if !self.keep {
            let _ = self.storage.remove(&self.path);
        }
    }
}

// ── For the tag library, which only takes paths ───────────────────────────────

/// Run `f` on a path the tag library can open: `path` itself, or a copy when
/// it isn't on the disk.
pub(crate) fn with_path<T>(path: &str, f: impl FnOnce(&str) -> std::result::Result<T, String>) -> std::result::Result<T, String> {
    if of(Path::new(path)).on_disk() {
        return f(path);
    }
    let tmp = private_copy(Path::new(path)).map_err(|e| e.to_string())?;
    f(tmp.path().to_str().ok_or("The temporary folder's name isn't valid text.")?)
}

/// The same for `f` that reads tags: the copy has little of the sound.
pub(crate) fn with_tags<T>(path: &str, f: impl Fn(&str) -> std::result::Result<T, String>) -> std::result::Result<T, String> {
    let p = Path::new(path);
    // Opened once for everything: that is slow on Android.
    let file = &mut open(p).map_err(|e| e.to_string())?;
    if !of(p).on_disk() {
        let mut tmp = copy_for(p).map_err(|e| e.to_string())?;
        // (Damaged tags need the whole file: what belongs to them may be anywhere.)
        let some = crate::glance::copy(file, &crate::folder::ext(p), tmp.as_file_mut()).is_ok_and(|done| done);
        if some && halo_tags::healthy(tmp.path()) {
            if let Some(Ok(t)) = tmp.path().to_str().map(&f) {
                return Ok(t);
            }
        }
        // (What is wrong with a file is said about the whole of it.)
        let mut whole = || -> Result<()> {
            tmp.as_file().set_len(0)?;
            tmp.rewind()?;
            file.rewind()?;
            std::io::copy(file, &mut tmp).map(|_| ())
        };
        whole().map_err(|e| e.to_string())?;
        return f(tmp.path().to_str().ok_or("The temporary folder's name isn't valid text.")?);
    }
    f(path)
}

/// The same for `f` that writes: the changed copy then replaces the file.
pub(crate) fn changing(path: &str, f: impl FnOnce(&str) -> std::result::Result<(), String>) -> std::result::Result<(), String> {
    let original = Path::new(path);
    if of(original).on_disk() {
        return f(path);
    }
    let before = meta(original).map_err(|e| e.to_string())?;
    let tmp = private_copy(original).map_err(|e| e.to_string())?;
    f(tmp.path().to_str().ok_or("The temporary folder's name isn't valid text.")?)?;
    let run = || -> Result<()> {
        let mut new = Beside::new(original, ".tagsmith")?;
        // Opened anew: the library may have replaced the file.
        std::io::copy(&mut File::open(tmp.path())?, new.file())?;
        let now = meta(original)?;
        if (now.len, now.modified) != (before.len, before.modified) {
            return Err(Error::other("the file changed while it was being saved"));
        }
        new.replace(original)
    };
    run().map_err(|e| format!("Can't write the file: {e}."))
}

/// Empty, with the extension of `path`: the tag library goes by it.
fn copy_for(path: &Path) -> Result<tempfile::NamedTempFile> {
    let suffix = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    temp_file(&tempfile::env::temp_dir(), &suffix)
}

fn private_copy(path: &Path) -> Result<tempfile::NamedTempFile> {
    let mut tmp = copy_for(path)?;
    std::io::copy(&mut open(path)?, &mut tmp)?;
    Ok(tmp)
}

/// Everything from `from` on.
pub(crate) fn copy_from(file: &mut File, from: u64, to: &mut impl Write) -> Result<u64> {
    file.seek(SeekFrom::Start(from))?;
    std::io::copy(&mut Read::by_ref(file), to)
}

/// In `dir`, usually `tempfile::env::temp_dir()`, which Android empties when
/// space runs low.
pub(crate) fn temp_file(dir: &Path, suffix: &str) -> Result<tempfile::NamedTempFile> {
    std::fs::create_dir_all(dir)?;
    tempfile::Builder::new().prefix("tagsmith").suffix(suffix).tempfile_in(dir)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cache_folder_that_was_emptied() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("cache");
        let f = super::temp_file(&gone, ".mp3").unwrap();
        assert!(f.path().starts_with(&gone) && f.path().extension().unwrap() == "mp3");
    }
}
