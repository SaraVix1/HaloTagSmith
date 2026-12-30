//! The parts of an audio file the tag library looks at for the tags, so that a
//! file that isn't on the disk (Android) needn't be copied whole to read them:
//! a song's sound is most of it.
//!
//! Anything out of the ordinary is `None`: then the whole file is copied.

use std::fs::File;
use std::io::{Read, Result, Seek, SeekFrom, Write};

/// Sound copied along behind the tags, for the library to recognise the file.
const SOUND: u64 = 128 * 1024;
/// The end, where old tags are.
const END: u64 = 16 * 1024;

/// Copy those parts to `to`, each to its own place, and leave the rest empty.
/// `Ok(false)` = nothing was copied, take the whole file.
pub(crate) fn copy(from: &mut File, ext: &str, to: &mut File) -> Result<bool> {
    let len = from.seek(SeekFrom::End(0))?;
    // Not worth it.
    if len <= 2 * SOUND + END {
        return Ok(false);
    }
    let parts = match ext {
        "mp3" | "aac" => mpeg(from, len)?,
        "flac" => flac(from)?,
        "m4a" | "m4b" => mp4(from, len)?,
        "ogg" | "opus" => ogg(from)?,
        "wav" => chunks(from, len, true)?,
        "aiff" | "aif" => chunks(from, len, false)?,
        _ => None,
    };
    let Some(parts) = parts else { return Ok(false) };
    to.set_len(len)?;
    for (start, end) in parts {
        let end = end.min(len);
        if start < end {
            from.seek(SeekFrom::Start(start))?;
            to.seek(SeekFrom::Start(start))?;
            std::io::copy(&mut from.take(end - start), to)?;
        }
    }
    to.flush()?;
    Ok(true)
}

type Parts = Option<Vec<(u64, u64)>>;

/// `N` bytes at `at`; none when the file ends before.
fn bytes<const N: usize>(f: &mut File, at: u64) -> Result<Option<[u8; N]>> {
    let mut b = [0; N];
    f.seek(SeekFrom::Start(at))?;
    Ok(match f.read_exact(&mut b) {
        Ok(()) => Some(b),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => None,
        Err(e) => return Err(e),
    })
}

/// Where the ID3v2 tags at the start end.
pub(crate) fn id3(f: &mut File) -> Result<u64> {
    let mut at = 0;
    while let Some(h) = bytes::<10>(f, at)?.filter(|h| &h[..3] == b"ID3") {
        let size = h[6..].iter().fold(0u64, |n, b| n << 7 | u64::from(b & 0x7f));
        at += 10 + size + if h[5] & 0x10 != 0 { 10 } else { 0 };
    }
    Ok(at)
}

fn mpeg(f: &mut File, len: u64) -> Result<Parts> {
    let tags = id3(f)?;
    // The sound right behind the tags (or their padding), or the library
    // searches for it, and for more tags.
    let mut near = vec![0; 4096];
    f.seek(SeekFrom::Start(tags))?;
    let n = f.read(&mut near)?;
    let first = near[..n].iter().position(|b| *b != 0);
    if !first.is_some_and(|i| near[i] == 0xff && near.get(i + 1).is_some_and(|b| b & 0xe0 == 0xe0)) {
        return Ok(None);
    }
    // APE and Lyrics3 tags at the end can be of any size.
    let mut end = Vec::new();
    f.seek(SeekFrom::Start(len - END))?;
    f.take(END).read_to_end(&mut end)?;
    if end.windows(8).any(|w| w == b"APETAGEX" || w == b"LYRICS20") {
        return Ok(None);
    }
    Ok(Some(vec![(0, tags + SOUND), (len - END, len)]))
}

fn flac(f: &mut File) -> Result<Parts> {
    let mut at = id3(f)?;
    if bytes::<4>(f, at)? != Some(*b"fLaC") {
        return Ok(None);
    }
    at += 4;
    loop {
        let Some(h) = bytes::<4>(f, at)? else { return Ok(None) };
        at += 4 + u64::from(u32::from_be_bytes([0, h[1], h[2], h[3]]));
        if h[0] & 0x80 != 0 {
            return Ok(Some(vec![(0, at + SOUND)]));
        }
    }
}

/// All but what is in the boxes with the sound.
fn mp4(f: &mut File, len: u64) -> Result<Parts> {
    if bytes::<8>(f, 0)?.is_none_or(|h| &h[4..] != b"ftyp") {
        return Ok(None);
    }
    let mut parts = Vec::new();
    let mut at = 0;
    while at < len {
        let Some(h) = bytes::<8>(f, at)? else { return Ok(None) };
        let size = match u32::from_be_bytes([h[0], h[1], h[2], h[3]]) {
            0 => len - at,
            1 => match bytes::<8>(f, at + 8)? {
                Some(b) => u64::from_be_bytes(b),
                None => return Ok(None),
            },
            n => n.into(),
        };
        let end = match at.checked_add(size) {
            Some(e) if size >= 8 && e <= len => e,
            _ => return Ok(None),
        };
        parts.push((at, if &h[4..] == b"mdat" { end.min(at + 16) } else { end }));
        at = end;
    }
    Ok(Some(parts))
}

/// The pages up to the first with sound.
fn ogg(f: &mut File) -> Result<Parts> {
    let mut at = 0;
    loop {
        let Some(h) = bytes::<27>(f, at)?.filter(|h| &h[..4] == b"OggS") else { return Ok(None) };
        let mut sizes = vec![0; h[26].into()];
        if f.read_exact(&mut sizes).is_err() {
            return Ok(None);
        }
        at += 27 + sizes.len() as u64 + sizes.iter().map(|s| u64::from(*s)).sum::<u64>();
        // Pages of the headers are at 0, or at -1 when nothing ends in them.
        let place = i64::from_le_bytes(h[6..14].try_into().expect("8 bytes"));
        if place > 0 {
            return Ok(Some(vec![(0, at + SOUND)]));
        }
    }
}

/// WAV and AIFF: all but what is in the chunk with the sound.
fn chunks(f: &mut File, len: u64, wav: bool) -> Result<Parts> {
    let Some(h) = bytes::<12>(f, 0)? else { return Ok(None) };
    let known = match wav {
        true => &h[..4] == b"RIFF" && &h[8..] == b"WAVE",
        false => &h[..4] == b"FORM" && matches!(&h[8..], b"AIFF" | b"AIFC"),
    };
    if !known {
        return Ok(None);
    }
    let mut parts = vec![(0, 12)];
    let mut at = 12;
    while let Some(h) = bytes::<8>(f, at)? {
        let size = [h[4], h[5], h[6], h[7]];
        let size = u64::from(if wav { u32::from_le_bytes(size) } else { u32::from_be_bytes(size) });
        // Odd ones are padded.
        let end = at + 8 + size + size % 2;
        if end > len + 1 {
            return Ok(None);
        }
        let sound = matches!(&h[..4], b"data" | b"SSND");
        parts.push((at, if sound { end.min(at + 16) } else { end }));
        at = end;
    }
    parts.push((at, len));
    Ok(Some(parts))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ordinary files of every format are worth it. (That they read the
    /// same is in tests/storage.rs.)
    #[test]
    fn little_of_a_long_song_is_copied() {
        let dir = tempfile::tempdir().unwrap();
        for e in ["mp3", "flac", "m4a", "ogg", "opus", "wav", "aiff", "aac"] {
            let p = dir.path().join(format!("a.{e}"));
            let mut c = std::process::Command::new("ffmpeg");
            c.args(["-loglevel", "error", "-f", "lavfi", "-i", "anoisesrc=d=60:seed=1", "-b:a", "128k", "-metadata", "title=A"]);
            if !c.arg(&p).status().is_ok_and(|s| s.success()) {
                continue;
            }
            let mut to = tempfile::tempfile().unwrap();
            assert!(copy(&mut File::open(&p).unwrap(), e, &mut to).unwrap(), "{e} is copied whole");
            let whole = std::fs::read(&p).unwrap();
            let mut some = Vec::new();
            to.seek(SeekFrom::Start(0)).unwrap();
            to.read_to_end(&mut some).unwrap();
            assert_eq!(whole.len(), some.len());
            let same = whole.iter().zip(&some).filter(|(a, b)| a == b && **a != 0).count();
            assert!(same < 250_000, "{e}: {same} bytes");
        }
    }
}
