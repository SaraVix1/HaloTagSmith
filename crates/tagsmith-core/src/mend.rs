//! Junk other programs left around a file. Damaged tags are the tag library's
//! own job (`halo_tags`, `mend`): reading and saving put them right. This is
//! for a file that can't be read even so: Repair cuts the junk off.
//!
//! Junk in front of an MP3, AAC, FLAC, Ogg, WAV or AIFF file is cut off in a
//! copy, which replaces the file once it is the same from there on: nothing
//! in these points at places in the file. (In M4A it does: left alone.) Junk
//! after the end of an M4A is cut off.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::storage::{self, Beside};

/// How far to look for the sound.
const LOOK: usize = 16 * 1024 * 1024;
/// What is read first; the rest only for a damaged file.
const FIRST: u64 = 64 * 1024;

/// Make the file one that can be saved; it stays the same where it counts.
pub fn repair(path: &Path) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
        if let Some(junk) = junk_before(path)? {
            cut_front(path, junk)?;
        }
        if let Some(end) = junk_after(path)? {
            storage::open_to_write(path)?.set_len(end)?;
        }
        Ok(())
    };
    run().map_err(|e| format!("Can't correct the file's tag: {e}"))
}

/// What Repair would cut off of a file the tag library can't read, if anything.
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

/// The size of the ID3v2 tag that starts `data`, header (and footer) too.
fn id3(data: &[u8]) -> Option<u64> {
    let h = data.get(..10)?;
    let ok = &h[..3] == b"ID3" && matches!(h[3], 2..=4) && h[4] != 0xff && h[6..].iter().all(|b| *b < 0x80);
    ok.then(|| 10 + h[6..].iter().fold(0u64, |n, b| n << 7 | *b as u64) + if h[5] & 0x10 != 0 { 10 } else { 0 })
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
    let rest = bytes_from(&mut storage::open(path)?, 0, |d| starts(d, 0))?;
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
    let mut f = storage::open(path)?;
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
    let mut new = Beside::new(path, ".tagsmith")?;
    storage::copy_from(&mut storage::open(path)?, junk as u64, new.file())?;
    new.file().sync_all()?;
    // The same, byte for byte, from there on.
    let (mut a, mut b) = (storage::open(path)?, storage::open(&new.path)?);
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
    drop((a, b));
    new.replace(path)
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
    let one = |i: usize| adts_length(data.get(i..i + 7)?);
    let len = one(at)?;
    one(at + len)?;
    Some(len)
}

/// The frame length in an ADTS header (7 bytes); `None` when it isn't one.
fn adts_length(h: &[u8]) -> Option<usize> {
    let ok = h[0] == 0xff && h[1] & 0xf6 == 0xf0 && (h[2] >> 2) & 0xf < 13;
    let len = ((h[3] as usize & 3) << 11) | (h[4] as usize) << 3 | (h[5] as usize) >> 5;
    (ok && len >= 7).then_some(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_in_front_is_cut_off_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.mp3");
        // MPEG 1 layer III, 128 kbps, 44.1 kHz: 417 bytes each.
        let sound: Vec<u8> = (0..40u8).flat_map(|i| [vec![0xff, 0xfb, 0x90, 0x64], vec![i; 413]].concat()).collect();
        let file = [b"ID3\x04\0\0\0\0\0\x0fTIT2\0\0\0\x05\0\0\x03Mine".as_slice(), &sound].concat();
        std::fs::write(&p, [vec![7; 2000], file.clone()].concat()).unwrap();
        assert!(problem(&p).is_some());
        repair(&p).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), file);
        // Once right, left alone.
        assert!(problem(&p).is_none());
        repair(&p).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), file);
        // Not knowing where the sound is: no change.
        std::fs::write(&p, b"junk junk").unwrap();
        assert!(problem(&p).is_none());
    }
}
