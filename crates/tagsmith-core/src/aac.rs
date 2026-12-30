//! Healthy AAC files the tag library (lofty 0.21) refuses: it looks for the
//! next frame inside the sound of the last one, and when chance has put
//! something like a frame's start there, the file counts as damaged.
//!
//! Such a file goes to the library with its sound blanked, in a temporary
//! copy. When saving, only the tags are taken from there.

use std::fs::File;
use std::io::{BufReader, BufWriter, Error, Read, Result, Seek, SeekFrom, Write};
use std::path::Path;

use halo_tags::{Field, Value};

use crate::folder::ext;
use crate::storage::{self, Beside};

/// Run `f`, which reads, on a blanked copy of `file`; `None` when `path`
/// isn't an AAC file whose frames follow each other.
pub fn reading<T>(path: &str, file: &mut File, f: impl Fn(&str) -> std::result::Result<T, String>) -> Option<std::result::Result<T, String>> {
    if ext(Path::new(path)) != "aac" {
        return None;
    }
    let (tmp, _) = blanked(file).ok()??;
    Some(f(tmp.path().to_str()?))
}

/// `halo_tags::write`, for a file on the disk.
pub fn write(path: &str, fields: &[(Field, Value)]) -> std::result::Result<(), String> {
    if ext(Path::new(path)) == "aac" && halo_tags::read(path).is_err() {
        let blank = File::open(path).and_then(|mut f| blanked(&mut f)).map_err(|e| e.to_string())?;
        if let Some((tmp, sound)) = blank {
            halo_tags::write(tmp.path().to_str().ok_or("The temporary folder's name isn't valid text.")?, fields)?;
            return join(Path::new(path), tmp.path(), sound).map_err(|e| format!("Can't write the file: {e}."));
        }
    }
    halo_tags::write(path, fields)
}

/// Put the tags of `blank` around the sound of the file at `path`.
fn join(path: &Path, blank: &Path, (start, end): (u64, u64)) -> Result<()> {
    let (mut old, mut tags) = (File::open(path)?, File::open(blank)?);
    let sound = crate::glance::id3(&mut tags)?;
    let mut first = [[0; 7]; 2];
    for (f, at, h) in [(&mut old, start, 0), (&mut tags, sound, 1)] {
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut first[h])?;
    }
    if first[0] != first[1] || tags.metadata()?.len() < sound + (end - start) {
        return Err(Error::other("the sound isn't where it should be"));
    }
    let mut new = Beside::new(path, ".tagsmith")?;
    tags.rewind()?;
    std::io::copy(&mut (&mut tags).take(sound), new.file())?;
    old.seek(SeekFrom::Start(start))?;
    if std::io::copy(&mut (&mut old).take(end - start), new.file())? != end - start {
        return Err(Error::other("the file changed while it was being saved"));
    }
    storage::copy_from(&mut tags, sound + (end - start), new.file())?;
    new.replace(path)
}

/// A copy with nothing but zeros in the frames, and where those are.
fn blanked(file: &mut File) -> Result<Option<(tempfile::NamedTempFile, (u64, u64))>> {
    let len = file.seek(SeekFrom::End(0))?;
    let start = crate::glance::id3(file)?;
    if start >= len {
        return Ok(None);
    }
    let tmp = storage::temp_file(&tempfile::env::temp_dir(), ".aac")?;
    let mut to = BufWriter::new(tmp.as_file());
    file.rewind()?;
    std::io::copy(&mut (&mut *file).take(start), &mut to)?;
    let mut from = BufReader::with_capacity(64 * 1024, &mut *file);
    let (mut at, mut frames) = (start, 0);
    let mut h = [0; 7];
    while at + 7 <= len {
        from.read_exact(&mut h)?;
        let Some(size) = crate::mend::adts_length(&h) else { break };
        // The last one can be cut short.
        let size = (size as u64).min(len - at);
        to.write_all(&h)?;
        std::io::copy(&mut std::io::repeat(0).take(size - 7), &mut to)?;
        from.seek_relative(size as i64 - 7)?;
        at += size;
        frames += 1;
    }
    // One alone can be chance.
    if frames < 2 {
        return Ok(None);
    }
    storage::copy_from(file, at, &mut to)?;
    to.flush()?;
    drop(to);
    Ok(Some((tmp, (start, at))))
}
