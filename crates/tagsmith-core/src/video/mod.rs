//! Tags and track names of video files, without touching picture or sound.
//!
//! A format module ([`mp4`], [`mkv`]) works out a [`Plan`]: which bytes of the
//! file to replace. Video and audio data never move and are never part of a
//! plan ([`Plan::check`]). The plan is then carried out either on a copy that
//! replaces the original once it is proven good, or in the file itself with
//! the old bytes kept in a journal until the result is proven good.
//!
//! Video fields use the music [`Field`]s, so filters, bulk edits and undo work
//! the same: Series = show, Disc = season, SeriesPart = episode number,
//! Conductor = director, Narrator = cast, Publisher = studio, OriginalDate =
//! the full date.

mod mkv;
mod mp4;

use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use halo_tags::{Field, Tags, Value};

use crate::folder::{ext, Progress};
use crate::names;
use crate::storage::{self, Beside};

pub const EXTENSIONS: [&str; 5] = ["mkv", "webm", "mp4", "m4v", "mov"];

pub const FIELDS: [Field; 15] = [
    Field::Title,
    Field::Series,
    Field::Disc,
    Field::SeriesPart,
    Field::Year,
    Field::OriginalDate,
    Field::Genres,
    Field::Conductor,
    Field::Narrator,
    Field::Artists,
    Field::Album,
    Field::Composers,
    Field::Publisher,
    Field::Description,
    Field::Comment,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
    Other,
}

/// Numbers the tracks of a list for their labels: "Video", "Audio 1",
/// "Audio 2", "Subtitle 1". (There is rarely more than one picture.)
#[derive(Debug, Default)]
pub struct Numbers([usize; 3]);

impl Numbers {
    pub fn label(&mut self, kind: TrackKind) -> String {
        let (at, name) = match kind {
            TrackKind::Video => (0, "Video"),
            TrackKind::Audio => (1, "Audio"),
            _ => (2, "Subtitle"),
        };
        self.0[at] += 1;
        match self.0[at] {
            1 if at == 0 => name.to_string(),
            n => format!("{name} {n}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: u64,
    pub kind: TrackKind,
    pub language: String,
    pub codec: String,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct Info {
    pub tags: Tags,
    pub tracks: Vec<Track>,
}

/// How to save a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SaveMode {
    /// Change a copy, compare it with the original, then swap them.
    #[default]
    Copy,
    /// Change the file itself.
    Direct,
}

/// New values for one video.
struct Edit<'a> {
    fields: &'a [(Field, Value)],
    tracks: &'a [(u64, String)],
}

impl Edit<'_> {
    /// The new text(s) of a field: `None` = not edited.
    fn texts(&self, f: Field) -> Option<Vec<String>> {
        let v = self.fields.iter().find(|(g, _)| *g == f).map(|(_, v)| v)?;
        Some(match v {
            Value::List(l) => l.clone(),
            v => Some(names::to_text(v)).filter(|s| !s.is_empty()).into_iter().collect(),
        })
    }

    /// The new date, given the old one. Year and full date share one tag.
    fn date(&self, old: Option<String>) -> Option<Option<String>> {
        let (year, full) = (self.texts(Field::Year), self.texts(Field::OriginalDate));
        if year.is_none() && full.is_none() {
            return None;
        }
        let mut date = old;
        if let Some(y) = year {
            let rest = date.as_deref().and_then(|d| d.get(4..)).filter(|r| r.starts_with('-')).unwrap_or("").to_string();
            date = y.first().map(|y| format!("{y:0>4}{rest}"));
        }
        if let Some(d) = full {
            date = match d.first() {
                Some(d) => Some(d.clone()),
                None => date.map(|d| d.chars().take(4).collect()),
            };
        }
        Some(date)
    }

    /// The new cover: `Some(None)` = remove it.
    fn cover(&self) -> Result<Option<Option<Vec<u8>>>, String> {
        let Some((_, Value::Pictures(p))) = self.fields.iter().find(|(f, _)| *f == Field::Cover) else {
            return Ok(None);
        };
        match p.first() {
            Some((file, _)) => {
                Ok(Some(Some(std::fs::read(file).map_err(|e| format!("Can't read the cover image: {e}"))?)))
            }
            None => Ok(Some(None)),
        }
    }
}

fn set_date(tags: &mut Tags, date: Option<String>) {
    let Some(d) = date.map(|d| d.trim().to_string()) else { return };
    tags.year = d.get(..4).and_then(|y| y.parse().ok());
    if d.len() > 4 {
        tags.original_date = Some(d);
    }
}

// ── Plans ─────────────────────────────────────────────────────────────────────

/// Bytes to write into a file. Patches may reach past its end; `len` is the
/// length afterwards.
#[derive(Debug)]
struct Plan {
    patches: Vec<(u64, Vec<u8>)>,
    len: u64,
    /// What must stay byte for byte: everything but the metadata.
    media: Vec<(u64, u64)>,
}

impl Plan {
    fn check(&self) -> Result<(), String> {
        let hit = |a: u64, b: u64| self.media.iter().any(|(s, e)| a < *e && *s < b);
        let bad = self.patches.iter().any(|(at, b)| hit(*at, at + b.len() as u64));
        if bad || self.media.iter().any(|(_, e)| *e > self.len) {
            return Err("Stopped: the change would have touched the video itself.".into());
        }
        Ok(())
    }

    fn write(&self, f: &mut File, old_len: u64) -> std::io::Result<()> {
        // New data after the end first: until the old metadata is replaced,
        // the file still reads as before.
        let (tail, inside): (Vec<_>, Vec<_>) = self.patches.iter().partition(|(at, _)| *at >= old_len);
        for group in [tail, inside] {
            for (at, bytes) in group {
                f.seek(SeekFrom::Start(*at))?;
                f.write_all(bytes)?;
            }
            f.sync_data()?;
        }
        f.set_len(self.len)?;
        f.sync_all()
    }
}

fn plan(path: &Path, edit: &Edit) -> Result<Plan, String> {
    let mut f = storage::open(path).map_err(|e| e.to_string())?;
    let plan = match is_mkv(path) {
        true => mkv::plan(&mut f, edit),
        false => mp4::plan(&mut f, edit),
    }?;
    plan.check()?;
    Ok(plan)
}

fn is_mkv(path: &Path) -> bool {
    matches!(ext(path).as_str(), "mkv" | "webm")
}

// ── Reading and writing ───────────────────────────────────────────────────────

pub fn is_video(path: &Path) -> bool {
    EXTENSIONS.contains(&ext(path).as_str())
}

pub fn read(path: &Path) -> Result<Info, String> {
    read_as(path, is_mkv(path)).map(|(i, _)| i)
}

pub fn cover(path: &Path) -> Result<Option<Vec<u8>>, String> {
    read_as(path, is_mkv(path)).map(|(_, c)| c)
}

fn read_as(path: &Path, mkv: bool) -> Result<(Info, Option<Vec<u8>>), String> {
    let mut f = storage::open(path).map_err(|e| e.to_string())?;
    if mkv { mkv::read(&mut f) } else { mp4::read(&mut f) }
}

/// Write tags and track names. `journals` is where direct edits keep the old
/// bytes until they are done (see [`recover`]).
pub fn write(
    path: &Path,
    fields: &[(Field, Value)],
    tracks: &[(u64, String)],
    mode: SaveMode,
    journals: &Path,
    progress: &Progress,
) -> Result<(), String> {
    // Through links, so that the copy replaces the real file.
    let path = &storage::of(path).resolve(path).map_err(|e| e.to_string())?;
    let edit = Edit { fields, tracks };
    let plan = plan(path, &edit)?;
    let mkv = is_mkv(path);
    match mode {
        SaveMode::Copy => by_copy(path, &plan, journals, progress, |p| verify(p, mkv, &edit)),
        SaveMode::Direct => directly(path, &plan, journals, |p| verify(p, mkv, &edit)),
    }
}

/// Read the result back: is everything there that was asked for?
fn verify(path: &Path, mkv: bool, edit: &Edit) -> Result<(), String> {
    let bad = |what: &str| format!("The check after writing failed ({what}); the original was kept.");
    let (info, cover) = read_as(path, mkv).map_err(|e| bad(&e))?;
    for (f, v) in edit.fields {
        let same = match (f, v) {
            (Field::Cover, _) => edit.cover()? == Some(cover.clone()),
            // Clearing the year clears the date and the other way round only
            // in part: covered by the pair's own test.
            (Field::Year | Field::OriginalDate, _) => true,
            // MP4 stores a number: "01" comes back as "1".
            (Field::SeriesPart, Value::Text(Some(s))) if !mkv => {
                info.tags.series_part.as_deref().and_then(|n| n.parse::<u32>().ok()) == s.trim().parse().ok()
            }
            _ => names::to_text(&info.tags.get(*f)).trim() == names::to_text(v).trim(),
        };
        if !same {
            return Err(bad(f.label()));
        }
    }
    for (id, name) in edit.tracks {
        if info.tracks.iter().find(|t| t.id == *id).map(|t| t.name.as_str()) != Some(name.as_str()) {
            return Err(bad("track name"));
        }
    }
    Ok(())
}

fn by_copy(
    path: &Path,
    plan: &Plan,
    journals: &Path,
    progress: &Progress,
    verify: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let err = |e: std::io::Error| format!("Can't write the copy: {e}");
    let mut from = storage::open(path).map_err(err)?;
    let meta = storage::meta(path).map_err(err)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let need = plan.len.max(meta.len);
    let free = match storage::of(path).free_space(dir) {
        // Then the copy fails when the space runs out.
        Err(e) if e.kind() == ErrorKind::Unsupported => u64::MAX,
        r => r.map_err(err)?,
    };
    if free < need.saturating_add(16 * 1024 * 1024) {
        return Err(format!("Not enough free space for a safe copy: {} needed, {} free.", size(need), size(free)));
    }
    progress.bytes.store(0, Ordering::Relaxed);
    progress.bytes_total.store(2 * meta.len, Ordering::Relaxed);
    // Deleted by itself unless it takes the original's place.
    let mut tmp = Beside::new(path, COPY).map_err(err)?;
    // After a crash nothing would delete it: note where it is.
    let note = tmp.path.to_str().map(|p| keep(journals, ".copy", p.as_bytes())).transpose().map_err(err)?;
    let _note = Note(note);
    let mut buf = vec![0; 4 << 20];
    loop {
        let n = from.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        tmp.file().write_all(&buf[..n]).map_err(err)?;
        progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
    }
    plan.write(tmp.file(), meta.len).map_err(err)?;
    let mut copy = storage::open(&tmp.path).map_err(err)?;
    let mut other = vec![0; buf.len()];
    for (start, end) in &plan.media {
        from.seek(SeekFrom::Start(*start)).map_err(err)?;
        copy.seek(SeekFrom::Start(*start)).map_err(err)?;
        let mut left = end - start;
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            from.read_exact(&mut buf[..n]).map_err(err)?;
            copy.read_exact(&mut other[..n]).map_err(err)?;
            if buf[..n] != other[..n] {
                return Err("The copy differs from the original; the original was kept.".into());
            }
            left -= n as u64;
            progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
        }
    }
    verify(&tmp.path)?;
    // Someone else wrote to the video meanwhile: don't throw that away.
    let now = storage::meta(path).map_err(err)?;
    if (now.len, now.modified) != (meta.len, meta.modified) {
        return Err("The video changed while it was being saved; the original was kept.".into());
    }
    drop((from, copy));
    tmp.replace(path).map_err(err)
}

const COPY: &str = ".tagsmith-";

/// Removes the note about a copy when saving ends, however it ends.
struct Note(Option<Kept>);

impl Drop for Note {
    fn drop(&mut self) {
        if let Some(k) = self.0.take() {
            k.done();
        }
    }
}

/// "4.2 GB"
pub fn size(n: u64) -> String {
    match n {
        0..=999_999 => format!("{} KB", n.div_ceil(1000)),
        1_000_000..=999_999_999 => format!("{:.0} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

// ── Direct edits and their journal ────────────────────────────────────────────

const MAGIC: &[u8; 8] = b"TAGSMJ01";

fn directly(path: &Path, plan: &Plan, journals: &Path, verify: impl Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    let err = |e: std::io::Error| format!("Can't write the video: {e}");
    let mut f = storage::open_to_write(path).map_err(err)?;
    let old_len = f.metadata().map_err(err)?.len();
    let mut old = Vec::new();
    for (at, bytes) in &plan.patches {
        let n = (bytes.len() as u64).min(old_len.saturating_sub(*at));
        if n > 0 {
            old.push((*at, read_at(&mut f, *at, n)?));
        }
    }
    if plan.len < old_len {
        old.push((plan.len, read_at(&mut f, plan.len, old_len - plan.len)?));
    }
    let journal = Journal { path: path.to_path_buf(), len: old_len, new_len: plan.len, old, new: plan.patches.clone() };
    let kept = journal.save(journals).map_err(|e| format!("Can't back up the old metadata: {e}"))?;
    let result = plan.write(&mut f, old_len).map_err(err).and_then(|()| verify(path));
    if let Err(e) = result {
        // If this fails too the journal stays, for `recover`.
        journal.undo().map_err(|u| format!("{e} Putting the old metadata back failed too: {u}"))?;
        kept.done();
        return Err(e);
    }
    kept.done();
    Ok(())
}

struct Journal {
    path: PathBuf,
    len: u64,
    new_len: u64,
    old: Vec<(u64, Vec<u8>)>,
    new: Vec<(u64, Vec<u8>)>,
}

/// A file in the journals folder, on disk for sure and locked by this process.
fn keep(dir: &Path, suffix: &str, bytes: &[u8]) -> std::io::Result<Kept> {
    std::fs::create_dir_all(dir)?;
    let (mut f, path) = tempfile::Builder::new().suffix(suffix).tempfile_in(dir)?.keep().map_err(|e| e.error)?;
    match f.lock() {
        // Not on every system: there only one Tagsmith runs at a time.
        Err(e) if e.kind() == ErrorKind::Unsupported => {}
        r => r?,
    }
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(Kept(path, f))
}

/// A journal on disk, locked while its edit is running.
struct Kept(PathBuf, File);

impl Kept {
    fn done(self) {
        drop(self.1);
        let _ = std::fs::remove_file(self.0);
    }
}

impl Journal {
    /// magic, path, lengths, old and new bytes, magic again: a journal cut short is told
    /// by its end, and then the video hasn't been touched yet.
    fn save(&self, dir: &Path) -> std::io::Result<Kept> {
        let p = self.path.to_str().ok_or(std::io::Error::other("the file name isn't valid text"))?.as_bytes();
        let mut b = MAGIC.to_vec();
        b.extend((p.len() as u64).to_le_bytes());
        b.extend(p);
        b.extend(self.len.to_le_bytes());
        b.extend(self.new_len.to_le_bytes());
        for list in [&self.old, &self.new] {
            b.extend((list.len() as u64).to_le_bytes());
            for (at, bytes) in list {
                b.extend(at.to_le_bytes());
                b.extend((bytes.len() as u64).to_le_bytes());
                b.extend(bytes);
            }
        }
        b.extend(MAGIC);
        keep(dir, ".journal", &b)
    }

    fn parse(b: &[u8]) -> Option<Journal> {
        let mut b = b.strip_prefix(MAGIC)?.strip_suffix(MAGIC)?;
        fn take<'a>(b: &mut &'a [u8], n: u64) -> Option<&'a [u8]> {
            let (a, rest) = b.split_at_checked(n.try_into().ok()?)?;
            *b = rest;
            Some(a)
        }
        fn num(b: &mut &[u8]) -> Option<u64> {
            Some(u64::from_le_bytes(take(b, 8)?.try_into().ok()?))
        }
        let n = num(&mut b)?;
        let path = PathBuf::from(std::str::from_utf8(take(&mut b, n)?).ok()?);
        let (len, new_len) = (num(&mut b)?, num(&mut b)?);
        let mut list = || {
            let mut out = Vec::new();
            for _ in 0..num(&mut b)? {
                let (at, n) = (num(&mut b)?, num(&mut b)?);
                out.push((at, take(&mut b, n)?.to_vec()));
            }
            Some(out)
        };
        let (old, new) = (list()?, list()?);
        b.is_empty().then_some(Journal { path, len, new_len, old, new })
    }

    /// Is the video still as the cut-off edit left it: old or new bytes in
    /// every changed place? If not, someone replaced it, and the old bytes
    /// would damage it.
    fn fits(&self) -> std::io::Result<bool> {
        let mut f = storage::open(&self.path)?;
        let len = f.metadata()?.len();
        if len < self.len.min(self.new_len) || len > self.len.max(self.new_len) {
            return Ok(false);
        }
        for (at, new) in &self.new {
            let mut now = Vec::new();
            f.seek(SeekFrom::Start(*at))?;
            (&mut f).take(new.len() as u64).read_to_end(&mut now)?;
            let old = self.old.iter().find(|(o, _)| o == at).map_or(&[][..], |(_, b)| b);
            let fits = |(i, b): (usize, &u8)| *b == new[i] || old.get(i).map_or(*b == 0, |o| o == b);
            if !now.iter().enumerate().all(fits) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn undo(&self) -> std::io::Result<()> {
        let mut f = storage::open_to_write(&self.path)?;
        for (at, bytes) in &self.old {
            f.seek(SeekFrom::Start(*at))?;
            f.write_all(bytes)?;
        }
        f.set_len(self.len)?;
        f.sync_all()
    }
}

/// Clean up after saves that were cut off (crash, power cut): delete unfinished
/// copies and put back the metadata of directly edited videos. Returns them, with the error if it didn't work (the journal is then
/// kept for the next time, e.g. when the disk isn't plugged in).
pub fn recover(journals: &Path) -> Vec<(PathBuf, Result<(), String>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(journals).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(mut f) = File::open(&p) else { continue };
        // Locked: another Tagsmith is saving right now.
        if !matches!(ext(&p).as_str(), "journal" | "copy") || is_locked(&f) {
            continue;
        }
        let mut b = Vec::new();
        if f.read_to_end(&mut b).is_err() {
            continue;
        }
        let mut over = true;
        if ext(&p) == "copy" {
            let copy = PathBuf::from(String::from_utf8_lossy(&b).into_owned());
            if copy.file_name().is_some_and(|n| n.to_string_lossy().starts_with(COPY)) && !storage::is_waiting(&copy) {
                let _ = storage::of(&copy).remove(&copy);
            }
        } else if let Some(j) = Journal::parse(&b) {
            // (Otherwise it was never finished: nothing had been changed.)
            let r = match j.fits() {
                Ok(true) => j.undo().map_err(|e| e.to_string()),
                Ok(false) => Err("It was changed by something else since.".into()),
                Err(e) => Err(e.to_string()),
            };
            over = r.is_ok() || storage::exists(&j.path);
            out.push((j.path, r));
        }
        drop(f);
        if over {
            let _ = std::fs::remove_file(&p);
        }
    }
    out
}

fn is_locked(f: &File) -> bool {
    match f.try_lock() {
        Ok(()) => false,
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(std::fs::TryLockError::Error(e)) => e.kind() != ErrorKind::Unsupported,
    }
}

fn read_at(f: &mut File, at: u64, n: u64) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    f.seek(SeekFrom::Start(at)).and_then(|_| f.take(n).read_to_end(&mut b)).map_err(|e| e.to_string())?;
    if b.len() as u64 != n {
        return Err("The file ends too early: it looks incomplete.".into());
    }
    Ok(b)
}

fn mime(data: &[u8]) -> (&'static str, &'static str) {
    if data.starts_with(b"\x89PNG") { ("png", "image/png") } else { ("jpg", "image/jpeg") }
}

/// Metadata larger than this isn't loaded (a broken size field, most likely).
const MAX_META: u64 = 512 << 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_off_direct_edit_is_put_back() {
        let dir = tempfile::tempdir().unwrap();
        let (video, journals) = (dir.path().join("v.mkv"), dir.path().join("j"));
        std::fs::write(&video, b"0123456789").unwrap();
        let new = vec![(2, b"xx".to_vec()), (10, b" and more".to_vec())];
        let j = Journal { path: video.clone(), len: 10, new_len: 19, old: vec![(2, b"23".to_vec())], new };
        let kept = j.save(&journals).unwrap();
        std::fs::write(&video, b"01xx456789 and more").unwrap();
        assert!(recover(&journals).is_empty(), "still being saved");
        drop(kept); // The crash.
        std::fs::write(journals.join("half.journal"), b"TAGSMJ01\x05").unwrap();
        assert_eq!(recover(&journals), [(video.clone(), Ok(()))]);
        assert_eq!(std::fs::read(&video).unwrap(), b"0123456789");
        assert_eq!(std::fs::read_dir(&journals).unwrap().count(), 0);

        // Replaced by another file since: hands off.
        drop(j.save(&journals).unwrap());
        std::fs::write(&video, b"another video").unwrap();
        assert!(recover(&journals)[0].1.is_err());
        assert_eq!(std::fs::read(&video).unwrap(), b"another video");

        // An unfinished copy goes; anything else named in a note stays.
        let copy = dir.path().join(".tagsmith-abc");
        std::fs::write(&copy, b"half").unwrap();
        for p in [&copy, &video] {
            drop(keep(&journals, ".copy", p.to_str().unwrap().as_bytes()).unwrap());
        }
        recover(&journals);
        assert!(!copy.exists() && video.exists());
    }

    #[test]
    fn a_failed_check_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("v.mkv");
        for direct in [true, false] {
            std::fs::write(&video, b"0123456789").unwrap();
            let plan = Plan { patches: vec![(1, b"xx".to_vec()), (10, b"new".to_vec())], len: 13, media: vec![(4, 9)] };
            let fail = |p: &Path| {
                assert_eq!(std::fs::read(p).unwrap(), b"0xx3456789new");
                Err("no".to_string())
            };
            let r = match direct {
                true => directly(&video, &plan, &dir.path().join("j"), fail),
                false => by_copy(&video, &plan, &dir.path().join("j"), &Progress::default(), fail),
            };
            assert!(r.is_err());
            assert_eq!(std::fs::read(&video).unwrap(), b"0123456789");
        }
        assert_eq!(std::fs::read_dir(dir.path().join("j")).unwrap().count(), 0);
        assert!(Plan { patches: vec![(3, vec![0; 2])], len: 10, media: vec![(4, 9)] }.check().is_err());
    }

    #[test]
    fn year_and_date_share_one_tag() {
        let date = |old: &str, fields: &[(Field, Value)]| {
            Edit { fields, tracks: &[] }.date(Some(old.into())).flatten().unwrap_or_default()
        };
        let year = |y| (Field::Year, Value::Number(y));
        let full = |d: Option<&str>| (Field::OriginalDate, Value::Text(d.map(String::from)));
        assert_eq!(date("2020-05-06", &[year(Some(2021))]), "2021-05-06");
        assert_eq!(date("2020-05-06", &[full(None)]), "2020");
        assert_eq!(date("2020", &[full(Some("2021-01-02"))]), "2021-01-02");
        assert_eq!(date("2020-05-06", &[year(None)]), "");
        assert_eq!(date("2020-05-06", &[year(Some(2021)), full(None)]), "2021");
    }
}
