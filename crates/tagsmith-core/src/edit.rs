//! Writing changes into many files, and undoing them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use halo_tags::{Field, Value};

use crate::dates;
use crate::folder::{ext, Progress};

/// New values for one file.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: PathBuf,
    pub fields: Vec<(Field, Value)>,
}

/// What a save did. `undo` holds the old values of the files that were
/// written: apply it to go back.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub undo: Vec<Change>,
    pub failed: Vec<(PathBuf, String)>,
}

/// ID3v2 picture type of a front cover.
pub const FRONT_COVER: u8 = 3;

/// Can `field` be stored in this kind of file? Narrator and description need
/// MP3 frames of their own, which WAV / AIFF / AAC files don't take.
pub fn supports(path: &Path, field: Field) -> bool {
    !(matches!(field, Field::Narrator | Field::Description)
        && matches!(ext(path).as_str(), "wav" | "aiff" | "aif" | "aac"))
}

/// Why `v` can't go into this file, if it can't. The tag library writes these
/// without complaint, but then drops the value (a series number "2.5" in an
/// MP3) or can't read the file's tags at all any more (a year "7" there).
pub fn check(path: &Path, field: Field, v: &Value) -> Result<(), String> {
    let e = ext(path);
    let id3 = matches!(e.as_str(), "mp3" | "wav" | "aiff" | "aif" | "aac");
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    match (field, v) {
        _ if !supports(path, field) && !is_empty(v) => {
            Err(format!("{} can't be saved in .{e} files.", field.label()))
        }
        (Field::Year, Value::Number(Some(n))) if *n > 9999 || (id3 && *n < 1000) => {
            Err("Year must have 4 digits.".into())
        }
        (Field::Year, _) => Ok(()),
        (_, Value::Number(Some(n))) if *n > u16::MAX.into() => Err(format!("{} is too large.", field.label())),
        (Field::OriginalDate, Value::Text(Some(s))) if id3 => {
            let parts: Vec<&str> = s.split('-').collect();
            let in_range = |s: &str, max: u8| digits(s, 2) && (1..=max).contains(&s.parse().unwrap_or(0));
            let ok = match parts[..] {
                [y] => digits(y, 4),
                [y, m] => digits(y, 4) && in_range(m, 12),
                [y, m, d] => digits(y, 4) && in_range(m, 12) && in_range(d, 31),
                _ => false,
            };
            ok.then_some(()).ok_or("Original date must look like 1999, 1999-05 or 1999-05-12.".into())
        }
        (Field::SeriesPart, Value::Text(Some(s))) if id3 && s.parse::<u16>().is_err() => {
            Err(format!("Series number must be a whole number in .{e} files."))
        }
        _ => Ok(()),
    }
}

/// Write `changes` into their files. One file's failure doesn't stop the rest.
/// Old covers are kept as files in `covers` for the undo.
pub fn apply(changes: &[Change], covers: &Path, progress: &Progress) -> Outcome {
    progress.total.store(changes.len(), Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    let mut out = Outcome::default();
    for c in changes {
        match apply_one(c, covers) {
            Ok(Some(old)) => out.undo.push(old),
            Ok(None) => {}
            Err(e) => out.failed.push((c.path.clone(), e)),
        }
        progress.done.fetch_add(1, Ordering::Relaxed);
    }
    out
}

/// Returns the old values, or `None` when the file already has the new ones.
fn apply_one(c: &Change, covers: &Path) -> Result<Option<Change>, String> {
    let path = c.path.to_str().ok_or("The file name isn't valid text.")?;
    // Checked before anything is written, so a file is never half saved.
    for (f, v) in &c.fields {
        check(&c.path, *f, v)?;
    }
    if std::fs::metadata(&c.path).map_err(|e| e.to_string())?.permissions().readonly() {
        return Err("The file is read-only.".into());
    }
    // The old values come from the file, not from what the list showed.
    let now = dates::reading(path, halo_tags::read)?;
    let mut new = Vec::new();
    let mut old = Vec::new();
    for (f, v) in &c.fields {
        if !supports(&c.path, *f) {
            continue;
        }
        let before = match f {
            Field::Cover => keep_cover(path, covers)?,
            _ => now.get(*f),
        };
        if *f == Field::Cover || before != *v {
            new.push((*f, v.clone()));
            old.push((*f, before));
        }
    }
    if new.is_empty() {
        return Ok(None);
    }
    dates::repair(&c.path)?;
    halo_tags::write(path, &new)?;
    Ok(Some(Change { path: c.path.clone(), fields: old }))
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Text(t) => t.is_none(),
        Value::Number(n) => n.is_none(),
        Value::List(l) => l.is_empty(),
        Value::Pictures(p) => p.is_empty(),
    }
}

/// Copy the file's cover pictures into `dir`, for the undo.
fn keep_cover(path: &str, dir: &Path) -> Result<Value, String> {
    let mut kept = Vec::new();
    for p in dates::reading(path, halo_tags::read_cover)? {
        let file = store(p.data(), dir).map_err(|e| format!("Can't keep the old cover for undo: {e}"))?;
        kept.push((file.to_string_lossy().into_owned(), p.pic_type().as_u8()));
    }
    Ok(Value::Pictures(kept))
}

/// Read a picture the user picked and copy it into `dir`, so it is still there
/// (and has the right extension, which decides its type in the tag) when saved.
pub fn stage_cover(src: &Path, dir: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    let data = std::fs::read(src).map_err(|e| format!("Can't read the picture: {e}"))?;
    if !(data.starts_with(b"\x89PNG") || data.starts_with(&[0xff, 0xd8, 0xff])) {
        return Err("Covers must be JPEG or PNG pictures.".into());
    }
    let file = store(&data, dir).map_err(|e| format!("Can't copy the picture: {e}"))?;
    Ok((file, data))
}

/// Save a picture in `dir`, named by content: an album's shared cover is
/// stored once.
fn store(data: &[u8], dir: &Path) -> std::io::Result<PathBuf> {
    static N: AtomicU64 = AtomicU64::new(0);
    let e = match data {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'G', b'I', b'F', ..] => "gif",
        [b'B', b'M', ..] => "bmp",
        [b'I', b'I', ..] | [b'M', b'M', ..] => "tiff",
        _ => "jpg",
    };
    let file = dir.join(format!("{:016x}-{}.{e}", hash(data), data.len()));
    if std::fs::metadata(&file).map(|m| m.len()).ok() != Some(data.len() as u64) {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("tmp{}", N.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, &file)?;
    }
    Ok(file)
}

pub fn hash(data: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

/// A file's cover, for showing it.
pub fn cover(path: &Path) -> Option<Vec<u8>> {
    let p = dates::reading(path.to_str()?, halo_tags::read_cover).ok()?;
    p.first().map(|p| p.data().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_what_would_break_or_vanish() {
        let ok = |p: &str, f, v: &Value| check(Path::new(p), f, v).is_ok();
        let t = |s: &str| Value::Text(Some(s.into()));
        assert!(ok("a.mp3", Field::Year, &Value::Number(Some(1999))));
        assert!(!ok("a.mp3", Field::Year, &Value::Number(Some(7))));
        assert!(ok("a.mp3", Field::Year, &Value::Number(None)));
        for (d, good) in [("1999", true), ("1999-05", true), ("1999-05-12", true), ("1999-13", false), ("May 1999", false)] {
            assert_eq!(ok("a.mp3", Field::OriginalDate, &t(d)), good, "{d}");
            assert!(ok("a.flac", Field::OriginalDate, &t(d)), "{d}");
        }
        assert!(!ok("a.mp3", Field::SeriesPart, &t("2.5")));
        assert!(ok("a.m4b", Field::SeriesPart, &t("2.5")));
        assert!(!ok("a.m4a", Field::Track, &Value::Number(Some(70_000))));
        assert!(!ok("a.wav", Field::Narrator, &Value::List(vec!["N".into()])));
        assert!(ok("a.wav", Field::Narrator, &Value::List(vec![])));
    }
}
