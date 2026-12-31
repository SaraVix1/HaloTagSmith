//! A folder the user picked, as the Android app reaches it: written in Kotlin
//! (ContentResolver, DocumentsContract), used by core as its storage.

use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use tagsmith_core::storage::{Item, Meta, Storage};

#[derive(Debug, Clone, uniffi::Record)]
pub struct FileInfo {
    pub size: u64,
    /// Milliseconds since 1970, as Android tells it; none = unknown.
    pub modified: Option<i64>,
    pub read_only: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FolderItem {
    /// Its name in the folder, not the whole path.
    pub name: String,
    pub is_folder: bool,
    pub info: Option<FileInfo>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NewFile {
    pub name: String,
    pub fd: i32,
}

#[derive(Debug, uniffi::Error)]
pub enum AccessError {
    NotFound,
    /// The system can't tell or do this.
    Unsupported,
    Other { why: String },
}

impl std::fmt::Display for AccessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AccessError::NotFound => f.write_str("the file isn't there"),
            AccessError::Unsupported => f.write_str("not supported"),
            AccessError::Other { why } => f.write_str(why),
        }
    }
}

impl std::error::Error for AccessError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for AccessError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> AccessError {
        AccessError::Other { why: e.reason }
    }
}

impl From<AccessError> for Error {
    fn from(e: AccessError) -> Error {
        match e {
            AccessError::NotFound => ErrorKind::NotFound.into(),
            AccessError::Unsupported => ErrorKind::Unsupported.into(),
            AccessError::Other { why } => Error::other(why),
        }
    }
}

/// See [`Storage`], which says what each has to do. Paths are whole ones below
/// the folder this is mounted under. File descriptors are handed over
/// (`detachFd()`): this side closes them. Called from several threads at once.
#[uniffi::export(with_foreign)]
pub trait FolderAccess: Send + Sync {
    fn list(&self, folder: String) -> std::result::Result<Vec<FolderItem>, AccessError>;
    fn info(&self, path: String) -> std::result::Result<FileInfo, AccessError>;
    /// Opened "r", or "rw" to write.
    fn open(&self, path: String, write: bool) -> std::result::Result<i32, AccessError>;
    /// A new empty file whose name starts with `prefix`, opened "rw".
    fn create(&self, folder: String, prefix: String) -> std::result::Result<NewFile, AccessError>;
    /// Delete `old`, then give `new` its name. Core notes this first and
    /// finishes it at the next start if the app is closed in between.
    fn swap_in(&self, new: String, old: String) -> std::result::Result<(), AccessError>;
    /// Must fail, not pick another name, when `to` is taken.
    fn rename(&self, from: String, to: String) -> std::result::Result<(), AccessError>;
    fn remove(&self, path: String) -> std::result::Result<(), AccessError>;
    fn free_space(&self, folder: String) -> std::result::Result<u64, AccessError>;
}

pub(crate) struct Picked(pub Arc<dyn FolderAccess>);

fn text(p: &Path) -> Result<String> {
    p.to_str().map(String::from).ok_or_else(|| Error::other("the file name isn't valid text"))
}

fn meta(i: FileInfo) -> Meta {
    let modified = i.modified.and_then(|m| u64::try_from(m).ok()).map(|m| UNIX_EPOCH + Duration::from_millis(m));
    Meta { len: i.size, modified, readonly: i.read_only }
}

#[cfg(unix)]
fn file(fd: i32) -> Result<File> {
    use std::os::fd::FromRawFd;
    if fd < 0 {
        return Err(Error::other("the file couldn't be opened"));
    }
    // SAFETY: the other side hands the descriptor over and doesn't use it any
    // more (see `FolderAccess`), so this is its only owner.
    Ok(unsafe { File::from_raw_fd(fd) })
}

#[cfg(not(unix))]
fn file(_: i32) -> Result<File> {
    Err(ErrorKind::Unsupported.into())
}

impl Storage for Picked {
    fn list(&self, folder: &Path) -> Result<Vec<Item>> {
        let all = self.0.list(text(folder)?)?;
        Ok(all.into_iter().map(|i| Item { path: folder.join(i.name), folder: i.is_folder, meta: i.info.map(meta) }).collect())
    }

    fn meta(&self, path: &Path) -> Result<Meta> {
        Ok(meta(self.0.info(text(path)?)?))
    }

    fn open(&self, path: &Path, write: bool) -> Result<File> {
        file(self.0.open(text(path)?, write)?)
    }

    fn create(&self, folder: &Path, prefix: &str) -> Result<(PathBuf, File)> {
        let new = self.0.create(text(folder)?, prefix.to_string())?;
        Ok((folder.join(new.name), file(new.fd)?))
    }

    fn swap_in(&self, new: &Path, old: &Path) -> Result<()> {
        Ok(self.0.swap_in(text(new)?, text(old)?)?)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        Ok(self.0.rename(text(from)?, text(to)?)?)
    }

    fn remove(&self, path: &Path) -> Result<()> {
        Ok(self.0.remove(text(path)?)?)
    }

    fn free_space(&self, folder: &Path) -> Result<u64> {
        Ok(self.0.free_space(text(folder)?)?)
    }
}
