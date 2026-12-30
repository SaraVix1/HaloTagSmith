//! Writing changes into many files, and undoing them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use halo_tags::{Field, Value};
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage, ImageDecoder, ImageFormat, ImageReader};

use crate::crop::Crop;
use crate::folder::{ext, Progress};
use crate::video::{self, SaveMode};
use crate::{dates, rename, storage};

/// New values for one file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    pub path: PathBuf,
    pub fields: Vec<(Field, Value)>,
    /// Names of a video's tracks, by track number.
    pub tracks: Vec<(u64, String)>,
    /// The file's new path, once its tags are written.
    pub rename: Option<PathBuf>,
}

/// Where and how to save.
#[derive(Debug, Clone)]
pub struct Saving {
    /// Old covers are kept here as files for the undo.
    pub covers: PathBuf,
    /// See [`video::recover`].
    pub journals: PathBuf,
    pub video: SaveMode,
    /// Mend files other programs left damaged (see `mend`) before writing.
    pub mend: bool,
}

impl Saving {
    pub fn within(dir: &Path) -> Saving {
        Saving { covers: dir.join("covers"), journals: dir.join("journals"), video: SaveMode::Copy, mend: true }
    }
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
    if video::is_video(path) {
        return video::FIELDS.contains(&field) || field == Field::Cover && ext(path) != "webm";
    }
    !(matches!(field, Field::Narrator | Field::Description)
        && matches!(ext(path).as_str(), "wav" | "aiff" | "aif" | "aac"))
}

/// Why `v` can't go into this file, if it can't. The tag library writes these
/// without complaint, but then drops the value (a series number "2.5" in an
/// MP3) or can't read the file's tags at all any more (a year "7" there).
pub fn check(path: &Path, field: Field, v: &Value) -> Result<(), String> {
    let e = ext(path);
    let id3 = matches!(e.as_str(), "mp3" | "wav" | "aiff" | "aif" | "aac");
    let video = video::is_video(path);
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    match (field, v) {
        _ if !supports(path, field) && !is_empty(v) => {
            Err(format!("{} can't be saved in .{e} files.", field.label()))
        }
        (Field::Year, Value::Number(Some(n))) if *n > 9999 || ((id3 || video) && *n < 1000) => {
            Err("Year must have 4 digits.".into())
        }
        (Field::Year, _) => Ok(()),
        (_, Value::Number(Some(n))) if *n > u16::MAX.into() => Err(format!("{} is too large.", field.label())),
        (Field::OriginalDate, Value::Text(Some(s))) if id3 || video => {
            let parts: Vec<&str> = s.split('-').collect();
            let in_range = |s: &str, max: u8| digits(s, 2) && (1..=max).contains(&s.parse().unwrap_or(0));
            let ok = match parts[..] {
                [y] => digits(y, 4),
                [y, m] => digits(y, 4) && in_range(m, 12),
                [y, m, d] => digits(y, 4) && in_range(m, 12) && in_range(d, 31),
                _ => false,
            };
            ok.then_some(()).ok_or("The date must look like 1999, 1999-05 or 1999-05-12.".into())
        }
        (Field::SeriesPart, Value::Text(Some(s))) if id3 && s.parse::<u16>().is_err() => {
            Err(format!("Series number must be a whole number in .{e} files."))
        }
        (Field::SeriesPart, Value::Text(Some(s))) if matches!(e.as_str(), "mp4" | "m4v" | "mov") && s.parse::<u32>().is_err() => {
            Err(format!("The episode must be a whole number in .{e} files."))
        }
        _ => Ok(()),
    }
}

/// How long the file plays, from its own headers (an MP3's frame count, for
/// one): sound decoders can be far off there.
pub fn length(path: &Path) -> Option<std::time::Duration> {
    use lofty::config::ParseOptions;
    use lofty::file::AudioFile;
    let read = |path: &str| {
        let probe = lofty::probe::Probe::open(path).map_err(|e| e.to_string())?;
        let probe = probe.options(ParseOptions::new().read_tags(false).read_cover_art(false));
        halo_tags::guarded(|| probe.read().map(|f| f.properties().duration()).map_err(|e| e.to_string()))
    };
    let name = path.to_str()?;
    let read = storage::with_path(name, read).ok().or_else(|| crate::aac::reading(name, &mut storage::open(path).ok()?, read)?.ok());
    read.filter(|d| !d.is_zero())
}

/// Refuse the whole save when a value doesn't fit one of the files: better
/// than finding out halfway.
pub fn check_all(changes: &[Change]) -> Result<(), String> {
    for c in changes {
        for (f, v) in &c.fields {
            check(&c.path, *f, v).map_err(|e| {
                format!("Nothing was saved. {}: {e}", c.path.file_name().unwrap_or_default().to_string_lossy())
            })?;
        }
    }
    Ok(())
}

/// Write `changes` into their files. One file's failure doesn't stop the rest.
pub fn apply(changes: &[Change], saving: &Saving, progress: &Progress) -> Outcome {
    progress.total.store(changes.len(), Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    let mut out = Outcome::default();
    let mut renames = Vec::new();
    for c in changes {
        let done = match video::is_video(&c.path) {
            true => apply_video(c, saving, progress),
            false => apply_one(c, &saving.covers, saving.mend),
        };
        match done {
            Ok(old) => {
                out.undo.extend(old);
                if let Some(to) = c.rename.as_ref().filter(|to| **to != c.path) {
                    renames.push((c.path.clone(), to.clone()));
                }
            }
            Err(e) => out.failed.push((c.path.clone(), crate::trouble::explain(&c.path, e))),
        }
        progress.bytes_total.store(0, Ordering::Relaxed);
        progress.done.fetch_add(1, Ordering::Relaxed);
    }
    // All at once, since files can take over each other's names.
    let videos = renames.iter().filter(|(f, _)| video::is_video(f));
    let beside: Vec<_> = videos.map(|(f, t)| (f.clone(), rename::subtitles(f, t))).collect();
    let mut failed = rename::move_all(&renames);
    // Subtitles go with their video, also on undo; not when that kept its name.
    let moved = beside.into_iter().filter(|(v, _)| !failed.iter().any(|(f, _)| f == v));
    let subtitles: Vec<_> = moved.flat_map(|(_, s)| s).collect();
    failed.extend(rename::move_all(&subtitles));
    for (from, to) in renames {
        if failed.iter().any(|(p, _)| *p == from) {
            continue;
        }
        match out.undo.iter_mut().find(|c| c.path == from && c.rename.is_none()) {
            Some(c) => {
                c.path = to;
                c.rename = Some(from);
            }
            None => out.undo.push(Change { path: to, rename: Some(from), ..Default::default() }),
        }
    }
    out.failed.extend(failed);
    out
}

/// Returns the old values, or `None` when the file already has the new ones.
fn apply_one(c: &Change, covers: &Path, mend: bool) -> Result<Option<Change>, String> {
    let path = c.path.to_str().ok_or("The file name isn't valid text.")?;
    // Checked before anything is written, so a file is never half saved.
    for (f, v) in &c.fields {
        check(&c.path, *f, v)?;
    }
    if storage::meta(&c.path).map_err(|e| e.to_string())?.readonly {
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
    // More tags after the first: the repair blanks them, so all that is shown
    // goes into the one left.
    if mend && crate::mend::later_tags(&c.path).map_err(|e| e.to_string())? {
        let rest: Vec<Field> = Field::ALL.into_iter().filter(|f| supports(&c.path, *f) && !new.iter().any(|(n, _)| n == f)).collect();
        for f in rest {
            let v = match f {
                Field::Cover => keep_cover(path, covers)?,
                _ => now.get(f),
            };
            if check(&c.path, f, &v).is_ok() {
                new.push((f, v));
            }
        }
    }
    if mend {
        crate::mend::repair(&c.path)?;
    }
    dates::repair(&c.path)?;
    storage::changing(path, |p| crate::aac::write(p, &new))?;
    Ok(Some(Change { path: c.path.clone(), fields: old, ..Default::default() }))
}

fn apply_video(c: &Change, saving: &Saving, progress: &Progress) -> Result<Option<Change>, String> {
    for (f, v) in &c.fields {
        check(&c.path, *f, v)?;
    }
    if storage::meta(&c.path).map_err(|e| e.to_string())?.readonly {
        return Err("The file is read-only.".into());
    }
    let now = video::read(&c.path)?;
    let mut new = Vec::new();
    let mut old = Vec::new();
    for (f, v) in c.fields.iter().filter(|(f, _)| supports(&c.path, *f)) {
        if *f == Field::Cover {
            let data = video::cover(&c.path)?;
            let same = match (v, &data) {
                (Value::Pictures(p), Some(d)) => p.first().is_some_and(|(p, _)| std::fs::read(p).is_ok_and(|n| n == *d)),
                (_, None) => is_empty(v),
                _ => false,
            };
            if !same {
                let kept = data.map(|d| store(&d, &saving.covers)).transpose();
                let kept = kept.map_err(|e| format!("Can't keep the old cover for undo: {e}"))?;
                let kept = kept.iter().map(|p| (p.to_string_lossy().into_owned(), FRONT_COVER)).collect();
                new.push((*f, v.clone()));
                old.push((*f, Value::Pictures(kept)));
            }
        } else if now.tags.get(*f) != *v {
            new.push((*f, v.clone()));
            old.push((*f, now.tags.get(*f)));
        }
    }
    // One tag holds both, so changing one can change the other.
    let date = [Field::Year, Field::OriginalDate];
    if old.iter().any(|(f, _)| date.contains(f)) {
        old.retain(|(f, _)| !date.contains(f));
        old.extend(date.map(|f| (f, now.tags.get(f))));
    }
    let (mut names, mut old_names) = (Vec::new(), Vec::new());
    for (id, name) in &c.tracks {
        let t = now.tracks.iter().find(|t| t.id == *id).ok_or("The video's tracks have changed.")?;
        if t.name != *name {
            names.push((*id, name.clone()));
            old_names.push((*id, t.name.clone()));
        }
    }
    if new.is_empty() && names.is_empty() {
        return Ok(None);
    }
    video::write(&c.path, &new, &names, saving.video, &saving.journals, progress)?;
    Ok(Some(Change { path: c.path.clone(), fields: old, tracks: old_names, rename: None }))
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

/// New covers fit in a square of this many pixels, as in Halo Music Player …
const COVER_SIDE: u32 = 750;
/// … and are smaller than this: a book may hold its cover hundreds of times.
const COVER_BYTES: usize = 500 * 1024;

/// A cover waiting to be saved.
#[derive(Debug, Clone)]
pub struct NewCover {
    pub file: PathBuf,
    /// What is in `file`.
    pub data: Vec<u8>,
    /// The picture it was made of, so that it can be cropped again.
    pub original: Arc<Vec<u8>>,
}

/// A picture as it is meant to be seen, and whether it is a JPEG.
fn open_picture(data: &[u8]) -> Result<(DynamicImage, bool), String> {
    let bad = |_| "This isn't a picture that can be used. Try a JPEG or PNG.".to_string();
    let reader = ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().map_err(|e| e.to_string())?;
    let jpeg = reader.format() == Some(ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().map_err(bad)?;
    // Photos are often stored turned, with a note that a new JPEG won't have.
    let turned = decoder.orientation().map_err(bad)?;
    let mut img = DynamicImage::from_decoder(decoder).map_err(bad)?;
    img.apply_orientation(turned);
    if img.color().has_alpha() {
        img = on_white(img);
    }
    Ok((img, jpeg))
}

/// A JPEG has no transparency, and what a picture has below its transparent
/// parts can be anything.
fn on_white(img: DynamicImage) -> DynamicImage {
    let img = img.into_rgba8();
    let mix = |p: &image::Rgba<u8>| {
        let [r, g, b, a] = p.0.map(u32::from);
        image::Rgb([r, g, b].map(|c| ((c * a + 255 * (255 - a) + 127) / 255) as u8))
    };
    let out: Vec<u8> = img.pixels().flat_map(|p| mix(p).0).collect();
    image::RgbImage::from_raw(img.width(), img.height(), out).expect("three bytes for each pixel").into()
}

/// A new cover by Halo Music Player's rules: a JPEG of at most `COVER_SIDE`
/// pixels a side, in its own shape and under `COVER_BYTES`, at the best quality
/// that fits. One that is so already stays as it is.
pub fn fit(data: Vec<u8>) -> Result<Vec<u8>, String> {
    let (img, jpeg) = open_picture(&data)?;
    if jpeg && small(&img) && data.len() < COVER_BYTES {
        return Ok(data);
    }
    to_cover(img)
}

fn small(img: &DynamicImage) -> bool {
    img.width() <= COVER_SIDE && img.height() <= COVER_SIDE
}

fn to_cover(img: DynamicImage) -> Result<Vec<u8>, String> {
    let img = if small(&img) { img } else { img.resize(COVER_SIDE, COVER_SIDE, FilterType::Lanczos3) };
    let rgb = img.to_rgb8();
    for quality in [92, 88, 84, 80, 75, 70, 60, 50, 40] {
        let mut out = Vec::new();
        rgb.write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality)).map_err(|e| e.to_string())?;
        if out.len() < COVER_BYTES {
            return Ok(out);
        }
    }
    Err("Couldn't get the cover under 500 KB.".into())
}

/// Read a picture the user picked, make it [`fit`] and keep it in `dir`, so it
/// is still there when saved.
pub fn stage_cover(src: &Path, dir: &Path) -> Result<NewCover, String> {
    stage_data(std::fs::read(src).map_err(|e| format!("Can't read the picture: {e}"))?, dir)
}

/// The same for a picture that isn't a file yet.
pub fn stage_data(original: Vec<u8>, dir: &Path) -> Result<NewCover, String> {
    let data = fit(original.clone())?;
    keep_new(data, Arc::new(original), dir)
}

/// The same for a part of a picture.
pub fn stage_crop(original: Arc<Vec<u8>>, crop: &Crop, dir: &Path) -> Result<NewCover, String> {
    let data = if crop.whole() {
        fit(original.to_vec())?
    } else {
        let (x, y, w, h) = crop.pixels();
        to_cover(open_picture(&original)?.0.crop_imm(x, y, w, h))?
    };
    keep_new(data, original, dir)
}

fn keep_new(data: Vec<u8>, original: Arc<Vec<u8>>, dir: &Path) -> Result<NewCover, String> {
    let file = store(&data, dir).map_err(|e| format!("Can't copy the picture: {e}"))?;
    Ok(NewCover { file, data, original })
}

/// A picture for cropping on screen, made smaller if it is large.
#[derive(Debug, Clone)]
pub struct Preview {
    /// Of the picture itself.
    pub size: (u32, u32),
    pub shown: (u32, u32),
    pub rgba: Vec<u8>,
}

pub fn preview(data: &[u8]) -> Result<Preview, String> {
    const MOST: u32 = 1400;
    let (img, _) = open_picture(data)?;
    let size = (img.width(), img.height());
    let img = if size.0.max(size.1) > MOST { img.resize(MOST, MOST, FilterType::Triangle) } else { img };
    Ok(Preview { size, shown: (img.width(), img.height()), rgba: img.into_rgba8().into_raw() })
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
    if video::is_video(path) {
        return video::cover(path).ok().flatten();
    }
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

    #[test]
    fn transparent_parts_become_white() {
        let at = |x: u32| if x < 32 { [200, 30, 30, 0] } else { [10, 20, 200, 255] };
        let img = DynamicImage::from(image::RgbaImage::from_fn(64, 64, |x, _| image::Rgba(at(x))));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).unwrap();
        let cover = image::load_from_memory(&fit(png.into_inner()).unwrap()).unwrap().to_rgb8();
        assert!(cover.get_pixel(8, 32).0.iter().all(|c| *c > 250), "{:?}", cover.get_pixel(8, 32));
        assert!(cover.get_pixel(56, 32).0[0] < 40 && cover.get_pixel(56, 32).0[2] > 180);
        assert_eq!(on_white(DynamicImage::from(image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 51])))).to_rgb8().get_pixel(0, 0).0, [204; 3]);
    }

    #[test]
    fn new_covers_follow_halos_rules() {
        use crate::crop::Shape;
        use image::RgbImage;
        let noise = |w, h| {
            DynamicImage::from(RgbImage::from_fn(w, h, |x, y| {
                let n = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761);
                image::Rgb([n as u8, (n >> 8) as u8, (n >> 16) as u8])
            }))
        };
        let file = |img: &DynamicImage, kind| {
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, kind).unwrap();
            out.into_inner()
        };
        let size = |b: &[u8]| {
            let i = image::load_from_memory_with_format(b, ImageFormat::Jpeg).expect("a JPEG");
            (i.width(), i.height())
        };
        let big = fit(file(&noise(1600, 800), ImageFormat::Png)).unwrap();
        assert_eq!(size(&big), (750, 375));
        assert!(big.len() < 512_000, "{}", big.len());
        assert_eq!(fit(big.clone()).unwrap(), big, "already right: untouched");
        // The worst case there is still fits.
        assert!(fit(file(&noise(750, 750), ImageFormat::Png)).unwrap().len() < 512_000);
        // Small ones aren't enlarged, only made JPEG.
        for kind in [ImageFormat::Png, ImageFormat::WebP, ImageFormat::Bmp, ImageFormat::Gif] {
            assert_eq!(size(&fit(file(&noise(60, 90).to_rgba8().into(), kind)).unwrap()), (60, 90), "{kind:?}");
        }
        // A photo stored turned (EXIF orientation 6) comes out upright.
        let mut photo = file(&noise(1000, 800), ImageFormat::Jpeg);
        let exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        photo.splice(2..2, exif.iter().copied());
        assert_eq!(size(&fit(photo).unwrap()), (600, 750));
        assert!(fit(b"<html>".to_vec()).is_err());

        // Cropping starts from the picture as it was picked, again and again.
        let dir = tempfile::tempdir().unwrap();
        let c = stage_data(file(&noise(1000, 600), ImageFormat::Png), dir.path()).unwrap();
        assert_eq!(size(&c.data), (750, 450));
        assert_eq!(preview(&c.original).unwrap().size, (1000, 600));
        let square = stage_crop(c.original.clone(), &Crop::new(1000, 600, Shape::Square), dir.path()).unwrap();
        assert_eq!(size(&square.data), (600, 600));
        assert_eq!(std::fs::read(&square.file).unwrap(), square.data);
        let whole = stage_crop(square.original, &Crop::new(1000, 600, Shape::Free), dir.path()).unwrap();
        assert_eq!(whole.data, c.data);
    }
}
