//! Files that other programs left so that nothing can save them, though they
//! read and play fine. MP3s:
//! - what was left of an older, longer tag when a shorter one was written
//!   over it, between the tag and the sound;
//! - a second ID3 tag right after the first (shown together with it);
//! - more empty room after the tag than readers look past (1 KB).
//!
//! Whatever is between the tag and the sound becomes empty room in the tag:
//! the sound stays where it is.
//!
//! Junk in front of an MP3, AAC, FLAC, Ogg, WAV or AIFF file is cut off in a
//! copy, which replaces the file once it is the same from there on: nothing
//! in these points at places in the file. (In M4A it does: left alone.) Junk
//! after the end of an M4A is cut off.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// How far to look for the sound.
const LOOK: usize = 16 * 1024 * 1024;
/// What is read first; the rest only for a damaged file.
const FIRST: u64 = 64 * 1024;
/// How much room after the tag the tag library looks past.
const SKIPPED: usize = 1024;

/// Make the file one that can be saved; it stays the same where it counts.
pub fn repair(path: &Path) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
        if let Some(junk) = junk_before(path)? {
            cut_front(path, junk)?;
        }
        if let Some(end) = junk_after(path)? {
            File::options().write(true).open(path)?.set_len(end)?;
        }
        let Some((end, sound)) = stray(path)? else { return Ok(()) };
        let mut f = File::options().write(true).open(path)?;
        // The room first: cut off half way, the old size still holds.
        f.seek(SeekFrom::Start(end))?;
        f.write_all(&vec![0; (sound - end) as usize])?;
        f.seek(SeekFrom::Start(6))?;
        f.write_all(&synchsafe(sound - 10))?;
        f.sync_all()
    };
    run().map_err(|e| format!("Can't correct the file's tag: {e}"))
}

/// What Repair would cut off of a file the tag library can't read, if
/// anything. (The rest is done when saving, by itself.)
pub fn problem(path: &Path) -> Option<&'static str> {
    if junk_before(path).ok()?.is_some() {
        return Some("There is junk before the start of the file");
    }
    junk_after(path).ok()?.map(|_| "There is junk after the end of the file")
}

/// The file from `from` on: the first bit, and up to `LOOK` when `enough`
/// says that isn't (only damaged files).
fn bytes_from(f: &mut File, from: u64, enough: impl Fn(&[u8]) -> bool) -> std::io::Result<Vec<u8>> {
    let mut rest = Vec::new();
    f.seek(SeekFrom::Start(from))?;
    (&mut *f).take(FIRST).read_to_end(&mut rest)?;
    if rest.len() as u64 == FIRST && !enough(&rest) {
        rest.clear();
        f.seek(SeekFrom::Start(from))?;
        (&mut *f).take(LOOK as u64).read_to_end(&mut rest)?;
    }
    Ok(rest)
}

fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn is_mp3(path: &Path) -> bool {
    ext(path) == "mp3"
}

/// The size of the ID3v2 tag that starts `data`, header (and footer) too.
fn id3(data: &[u8]) -> Option<u64> {
    let h = data.get(..10)?;
    let ok = &h[..3] == b"ID3" && matches!(h[3], 2..=4) && h[4] != 0xff && h[6..].iter().all(|b| *b < 0x80);
    ok.then(|| 10 + h[6..].iter().fold(0u64, |n, b| n << 7 | *b as u64) + if h[5] & 0x10 != 0 { 10 } else { 0 })
}

/// Whether more ID3 tags follow the first: the tag library reads them all as
/// one, but saves only the first.
pub fn later_tags(path: &Path) -> std::io::Result<bool> {
    if !is_mp3(path) {
        return Ok(false);
    }
    let mut f = File::open(path)?;
    let mut head = [0; 10];
    let Some(size) = f.read_exact(&mut head).ok().and_then(|_| id3(&head)) else { return Ok(false) };
    let rest = bytes_from(&mut f, size, |d| d.iter().any(|b| *b != 0))?;
    let room = rest.iter().take_while(|b| **b == 0).count();
    Ok(id3(&rest[room..]).is_some())
}

/// How many bytes come before where the file really starts.
fn junk_before(path: &Path) -> std::io::Result<Option<usize>> {
    let kind = ext(path);
    // Where a file of this kind can start.
    let starts = |d: &[u8], i: usize| -> bool {
        let at = |o: usize, s: &[u8]| d.get(i + o..i + o + s.len()) == Some(s);
        match kind.as_str() {
            "mp3" => id3(&d[i..]).is_some() || frame(d, i).is_some(),
            "aac" => id3(&d[i..]).is_some() || adts(d, i).is_some(),
            "flac" => id3(&d[i..]).is_some() || at(0, b"fLaC"),
            "ogg" | "oga" | "opus" => at(0, b"OggS\0"),
            "wav" => at(0, b"RIFF") && at(8, b"WAVE"),
            "aiff" | "aif" => at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")),
            _ => true,
        }
    };
    let rest = bytes_from(&mut File::open(path)?, 0, |d| starts(d, 0))?;
    if rest.is_empty() || starts(&rest, 0) {
        return Ok(None);
    }
    Ok((1..rest.len()).find(|i| starts(&rest, *i)))
}

/// Where an M4A really ends, when junk follows: after its last whole box,
/// with the index ("moov") before it. A file cut short is left as it is.
fn junk_after(path: &Path) -> std::io::Result<Option<u64>> {
    if !matches!(ext(path).as_str(), "m4a" | "m4b") {
        return Ok(None);
    }
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let (mut at, mut moov) = (0u64, false);
    while at < len {
        let mut h = [0u8; 16];
        f.seek(SeekFrom::Start(at))?;
        let n = f.read(&mut h)?;
        let name = &h[4..8];
        let named = n >= 8 && name.iter().all(|c| c.is_ascii_alphanumeric() || *c == b' ' || *c == 0xa9);
        if !named {
            return Ok(moov.then_some(at));
        }
        let size = match u32::from_be_bytes(h[..4].try_into().unwrap()) {
            0 => return Ok(None),
            1 if n >= 16 => u64::from_be_bytes(h[8..16].try_into().unwrap()),
            s if s >= 8 => s as u64,
            _ => return Ok(moov.then_some(at)),
        };
        // Past the end: the sound of a file cut short stays; anything else
        // after the index is junk.
        if at.saturating_add(size) > len {
            return Ok((moov && name != b"mdat").then_some(at));
        }
        moov |= name == b"moov";
        at += size;
    }
    Ok(None)
}

/// Without its first `junk` bytes: written next to it, compared, then swapped.
fn cut_front(path: &Path, junk: usize) -> std::io::Result<()> {
    let mut tmp = tempfile::Builder::new().prefix(".tagsmith").tempfile_in(path.parent().unwrap_or(Path::new(".")))?;
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(junk as u64))?;
    std::io::copy(&mut file, &mut tmp)?;
    tmp.as_file().sync_all()?;
    // The same, byte for byte, from there on.
    let (mut a, mut b) = (File::open(path)?, File::open(tmp.path())?);
    a.seek(SeekFrom::Start(junk as u64))?;
    let (mut x, mut y) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let n = a.read(&mut x)?;
        let m = b.read(&mut y[..n.max(1)])?;
        if n != m || x[..n] != y[..m] {
            return Err(std::io::Error::other("the copy isn't the same"));
        }
        if n == 0 {
            break;
        }
    }
    tmp.as_file().set_permissions(file.metadata()?.permissions())?;
    drop((file, a, b));
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// Where the tag ends and where the sound starts, when something else is in
/// between.
fn stray(path: &Path) -> std::io::Result<Option<(u64, u64)>> {
    if !is_mp3(path) {
        return Ok(None);
    }
    let mut f = File::open(path)?;
    let mut head = [0; 10];
    if f.read_exact(&mut head).is_err() {
        return Ok(None);
    }
    // A footer (0x10) comes after the tag: left alone.
    let Some(size) = id3(&head).filter(|_| head[5] & 0x10 == 0) else { return Ok(None) };
    let rest = bytes_from(&mut f, size, |d| frame(d, 0).is_some())?;
    if frame(&rest, 0).is_some() {
        return Ok(None);
    }
    // Room, and more tags, are passed whole: a picture in a tag could have
    // what looks like sound in it.
    let mut at = 0;
    loop {
        while rest.get(at) == Some(&0) {
            at += 1;
        }
        match id3(&rest[at..]) {
            Some(n) => at += n as usize,
            None => break,
        }
    }
    let Some(sound) = (at..rest.len()).find(|i| frame(&rest, *i).is_some()) else { return Ok(None) };
    // Little room, and only room: read past.
    if sound < SKIPPED && rest[..sound].iter().all(|b| *b == 0) {
        return Ok(None);
    }
    Ok(Some((size, size + sound as u64)))
}

/// The length of the MPEG audio frame at `at` when one starts there and the
/// next follows it: one alone can be chance.
fn frame(data: &[u8], at: usize) -> Option<usize> {
    let one = length(data.get(at..at + 4)?)?;
    length(data.get(at + one..at + one + 4)?)?;
    Some(one)
}

/// A frame header's frame length; `None` when it isn't one (layer III only).
fn length(h: &[u8]) -> Option<usize> {
    const RATES_1: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const RATES_2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    if h[0] != 0xff || h[1] & 0xe0 != 0xe0 {
        return None;
    }
    let version = (h[1] >> 3) & 3; // 3 = MPEG 1, 2 = MPEG 2, 0 = MPEG 2.5
    let layer = (h[1] >> 1) & 3; // 1 = layer III
    let (rate, sample, pad) = ((h[2] >> 4) as usize, ((h[2] >> 2) & 3) as usize, ((h[2] >> 1) & 1) as usize);
    if version == 1 || layer != 1 || rate == 0 || rate == 15 || sample == 3 {
        return None;
    }
    let samples = [44100, 48000, 32000][sample] >> match version {
        3 => 0,
        2 => 1,
        _ => 2,
    };
    let (kbps, per) = match version {
        3 => (RATES_1[rate], 144),
        _ => (RATES_2[rate], 72),
    };
    Some((per * kbps * 1000 / samples) as usize + pad)
}

/// The length of the AAC (ADTS) frame at `at` when one starts there and the
/// next follows it.
fn adts(data: &[u8], at: usize) -> Option<usize> {
    let one = |i: usize| -> Option<usize> {
        let h = data.get(i..i + 7)?;
        let ok = h[0] == 0xff && h[1] & 0xf6 == 0xf0 && (h[2] >> 2) & 0xf < 13;
        let len = ((h[3] as usize & 3) << 11) | (h[4] as usize) << 3 | (h[5] as usize) >> 5;
        (ok && len >= 7).then_some(len)
    };
    let len = one(at)?;
    one(at + len)?;
    Some(len)
}

fn synchsafe(n: u64) -> [u8; 4] {
    [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f]
}

#[cfg(test)]
mod tests {
    use super::*;
    use halo_tags::{Field, Value};

    /// An ID3v2.4 tag with a title, `between` after it, then a second of sound.
    fn song(path: &Path, between: &[u8]) -> Vec<u8> {
        let title = b"\x03Mine";
        let mut tag = b"TIT2".to_vec();
        tag.extend(synchsafe(title.len() as u64));
        tag.extend([0, 0]);
        tag.extend(title);
        let mut out = b"ID3\x04\x00\x00".to_vec();
        out.extend(synchsafe(tag.len() as u64));
        out.extend(tag);
        out.extend(between);
        let mut sound = Vec::new();
        for i in 0..40u8 {
            // MPEG 1 layer III, 128 kbps, 44.1 kHz: 417 bytes each.
            let mut f = vec![0xff, 0xfb, 0x90, 0x64];
            f.resize(417, i);
            sound.extend(f);
        }
        out.extend(&sound);
        std::fs::write(path, out).unwrap();
        sound
    }

    #[test]
    fn stray_bytes_become_room_in_the_tag() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.mp3");
        let p_str = p.to_str().unwrap();
        // What was left of a longer ID3v2.3 tag.
        let mut left = b"TYER\x00\x00\x00\x05\x00\x00\x001988TPE1\x00\x00\x00\x03\x00\x00\x00Me".to_vec();
        left.resize(1300, 0);
        // Past where the library looks for the sound (1 KB), even with a frame
        // start by chance in it.
        left[1100..1104].copy_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
        let sound = song(&p, &left);
        assert!(halo_tags::write(p_str, &[(Field::Album, Value::Text(Some("X".into())))]).is_err(), "the library can't save it");
        let before = std::fs::read(&p).unwrap();
        repair(&p).unwrap();
        let after = std::fs::read(&p).unwrap();
        assert_eq!(before.len(), after.len());
        assert!(after.ends_with(&sound), "the sound is untouched");
        assert_eq!(halo_tags::read(p_str).unwrap().title.as_deref(), Some("Mine"));
        halo_tags::write(p_str, &[(Field::Album, Value::Text(Some("X".into())))]).unwrap();
        let tags = halo_tags::read(p_str).unwrap();
        assert_eq!((tags.title.as_deref(), tags.album.as_deref()), (Some("Mine"), Some("X")));
        assert!(std::fs::read(&p).unwrap().ends_with(&sound));
        // Once right, left alone.
        assert_eq!(stray(&p).unwrap(), None);
    }

    /// Saved as Tagsmith saves: the title stays the one shown before, the new
    /// album is there, the sound is the same.
    fn saves(p: &Path, sound: &[u8]) {
        let p_str = p.to_str().unwrap();
        let shown = halo_tags::read(p_str).unwrap().title;
        let dir = p.parent().unwrap().join("covers");
        let saving = crate::edit::Saving::within(&dir);
        let c = crate::edit::Change { path: p.into(), fields: vec![(Field::Album, Value::Text(Some("X".into())))], ..Default::default() };
        let out = crate::edit::apply(&[c], &saving, &crate::folder::Progress::default());
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        let tags = halo_tags::read(p_str).unwrap();
        assert_eq!((tags.title, tags.album.as_deref()), (shown, Some("X")), "{p:?}");
        assert!(std::fs::read(p).unwrap().ends_with(sound), "the sound is the same");
        assert_eq!((stray(p).unwrap(), junk_before(p).unwrap(), later_tags(p).unwrap()), (None, None, false));
    }

    #[test]
    fn a_second_tag_long_room_and_junk_in_front() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.mp3");
        // A second tag, whose title isn't the one shown.
        let mut second = b"ID3\x03\x00\x00\x00\x00\x00\x13TIT2\x00\x00\x00\x09\x00\x00\x00Old Name".to_vec();
        second.extend([0; 40]);
        let sound = song(&p, &second);
        saves(&p, &sound);
        // More room than is looked past.
        let sound = song(&p, &[0; 3000]);
        assert!(halo_tags::write(p.to_str().unwrap(), &[(Field::Album, Value::Text(Some("X".into())))]).is_err());
        saves(&p, &sound);
        // Junk before the tag, more than is looked past.
        let sound = song(&p, &[]);
        let file = std::fs::read(&p).unwrap();
        std::fs::write(&p, [vec![7; 2000], file.clone()].concat()).unwrap();
        repair(&p).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), file, "only the junk went");
        saves(&p, &sound);
    }

    #[test]
    fn right_files_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.mp3");
        for between in [&[][..], &[0; 500][..]] {
            song(&p, between);
            assert_eq!(stray(&p).unwrap(), None);
        }
        // Not knowing where the sound is: no change.
        std::fs::write(&p, b"ID3\x04\x00\x00\x00\x00\x00\x05TYER\x00junk junk").unwrap();
        assert_eq!(stray(&p).unwrap(), None);
        assert_eq!(stray(&dir.path().join("a.flac")).unwrap(), None);
    }

    /// The user's own files, copied: `TAGSMITH_MP3=/copy/of/a.mp3`.
    #[test]
    #[ignore]
    fn a_real_file() {
        let p = std::path::PathBuf::from(std::env::var("TAGSMITH_MP3").unwrap());
        let p_str = p.to_str().unwrap();
        let before = std::fs::read(&p).unwrap();
        let found = stray(&p).unwrap();
        println!("{p:?}: stray {found:?}");
        let (_, sound) = found.unwrap();
        assert!(halo_tags::write(p_str, &[(Field::Comment, Value::Text(Some("x".into())))]).is_err());
        repair(&p).unwrap();
        let old = halo_tags::read(p_str).unwrap();
        halo_tags::write(p_str, &[(Field::Comment, Value::Text(Some("x".into())))]).unwrap();
        let new = halo_tags::read(p_str).unwrap();
        assert_eq!((old.title, old.artists, old.album), (new.title.clone(), new.artists.clone(), new.album.clone()));
        println!("title {:?}", new.title);
        // The sound, wherever the new tag put it, is the same (but for an
        // ID3v1 tag at the very end).
        let after = std::fs::read(&p).unwrap();
        let tail = &before[sound as usize..before.len() - 128];
        let at = after.windows(64).position(|w| w == &tail[..64]).expect("the sound is there");
        assert_eq!(&after[at..at + tail.len()], tail);
    }
}
