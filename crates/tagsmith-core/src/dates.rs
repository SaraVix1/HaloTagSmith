//! MP3 dates the tag library (lofty 0.21) can't handle:
//!
//! - A malformed one ("2024-10-2", "2024" twice, "143") makes it refuse the
//!   whole tag, so nothing in the file could be seen or edited.
//! - A full date in an ID3v2.3 year frame (`TYER` "2024-10-02") is dropped
//!   while reading, so the next save would erase it.
//!
//! Such a tag is rewritten with dates it reads: in a temporary copy for
//! reading, and in the file itself only when the user saves it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::folder::ext;
use crate::storage::{self, Beside};

/// Audio copied along with the tag, for the library to recognise an MP3.
const AUDIO: u64 = 128 * 1024;

/// Run `f`, which reads tags or covers, on `path`, or on a copy of its tag with readable dates if needed.
pub fn reading<T>(path: &str, f: impl Fn(&str) -> Result<T, String>) -> Result<T, String> {
    // Opened once for everything: that is slow on Android.
    let mut file = match storage::open(Path::new(path)) {
        Ok(f) => f,
        Err(e) => return Err(e.to_string()),
    };
    let mut copy = || -> std::io::Result<Option<tempfile::NamedTempFile>> {
        let Some((old, tag)) = fixed(Path::new(path), &mut file)? else { return Ok(None) };
        let mut tmp = crate::storage::temp_file(&tempfile::env::temp_dir(), ".mp3")?;
        tmp.write_all(&tag)?;
        file.seek(SeekFrom::Start(old))?;
        std::io::copy(&mut (&mut file).take(AUDIO), &mut tmp)?;
        Ok(Some(tmp))
    };
    match copy() {
        Ok(Some(tmp)) => f(tmp.path().to_str().ok_or("The temporary folder's name isn't valid text.")?),
        Ok(None) => match storage::with_tags(path, &mut file, &f) {
            Err(e) => crate::aac::reading(path, &mut file, f).unwrap_or(Err(e)),
            ok => ok,
        },
        Err(e) => Err(format!("Can't read the file's date: {e}")),
    }
}

/// Make the dates readable in the file itself. The audio isn't touched.
pub fn repair(path: &Path) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
        let Some((old, tag)) = fixed(path, &mut storage::open(path)?)? else { return Ok(()) };
        if tag.len() as u64 == old {
            return storage::open_to_write(path)?.write_all(&tag);
        }
        // The tag has to grow: write a new file next to it, then swap.
        let mut new = Beside::new(path, ".tagsmith")?;
        new.file().write_all(&tag)?;
        storage::copy_from(&mut storage::open(path)?, old, new.file())?;
        new.replace(path)
    };
    run().map_err(|e| format!("Can't correct the file's date: {e}"))
}

/// If the file's ID3v2.3 / 2.4 tag has dates the library can't handle: the
/// tag's length, and the whole tag rewritten.
fn fixed(path: &Path, f: &mut File) -> std::io::Result<Option<(u64, Vec<u8>)>> {
    if ext(path) != "mp3" {
        return Ok(None);
    }
    let mut head = [0; 10];
    if f.read_exact(&mut head).is_err() || &head[..3] != b"ID3" {
        return Ok(None);
    }
    let (version, flags) = (head[3], head[5]);
    // Left alone: unsynchronised tags (extra bytes in between), extended
    // headers (may hold a checksum) and footers.
    if !matches!(version, 3 | 4) || flags & 0xd0 != 0 {
        return Ok(None);
    }
    let size = synchsafe(&head[6..]);
    let mut tag = Vec::new();
    f.take(size as u64).read_to_end(&mut tag)?;
    if tag.len() != size {
        return Ok(None);
    }
    Ok(rewrite(version, &tag).map(|body| {
        let mut out = head[..6].to_vec();
        out.extend(to_synchsafe(body.len()));
        out.extend(body);
        (10 + size as u64, out)
    }))
}

/// The tag's frames with readable dates, at least as long as before; `None`
/// when nothing needs changing.
fn rewrite(version: u8, tag: &[u8]) -> Option<Vec<u8>> {
    let mut frames: Vec<(&[u8], &[u8])> = Vec::new(); // Header, content.
    let mut at = 0;
    while let Some(h) = tag.get(at..at + 10).filter(|h| h[0] != 0) {
        let size = if version == 4 { synchsafe(&h[4..]) } else { plain(&h[4..]) };
        // A broken tag: don't guess.
        let body = tag.get(at + 10..at + 10 + size)?;
        frames.push((h, body));
        at += 10 + size;
    }
    let has = |id: &[u8]| frames.iter().any(|(h, _)| &h[..4] == id);
    let mut changed = false;
    let mut out = Vec::with_capacity(tag.len());
    for (h, body) in &frames {
        let id = &h[..4];
        let ours: &[&[u8]] = match version {
            3 => &[b"TYER", b"TDRC", b"TORY", b"TDOR"],
            _ => &[b"TDRC", b"TDOR", b"TDRL", b"TDEN", b"TDTG"],
        };
        // The second flag byte marks compressed, encrypted… frames.
        let text = (ours.contains(&id) && h[9] == 0).then(|| decode(body)).flatten();
        let Some((date, clean)) = text else {
            out.extend_from_slice(h);
            out.extend_from_slice(body);
            continue;
        };
        // 2.3 keeps day and month in a frame of their own.
        let split = version == 3 && matches!(id, b"TYER" | b"TDRC") && date.len() > 4;
        if !split && clean && (date.is_empty() || well_formed(&date)) {
            out.extend_from_slice(h);
            out.extend_from_slice(body);
            continue;
        }
        changed = true;
        let Some(date) = correct(&date) else { continue };
        let mut push = |id: &[u8], text: &str| {
            out.extend_from_slice(id);
            let n = text.len() + 1;
            out.extend(if version == 4 { to_synchsafe(n) } else { (n as u32).to_be_bytes() });
            out.extend([0, 0, 0]);
            out.extend(text.bytes());
        };
        if !split {
            push(id, &date);
            continue;
        }
        push(id, &date[..4]);
        if date.len() >= 10 && !has(b"TDAT") {
            push(b"TDAT", &format!("{}{}", &date[8..10], &date[5..7]));
            if date.len() >= 16 && !has(b"TIME") {
                push(b"TIME", &format!("{}{}", &date[11..13], &date[14..16]));
            }
        }
    }
    if out.len() > tag.len() {
        out.resize(out.len() + 1024, 0); // Room for later edits.
    } else {
        out.resize(tag.len(), 0);
    }
    changed.then_some(out)
}

fn plain(b: &[u8]) -> usize {
    b[..4].iter().fold(0, |n, b| n << 8 | *b as usize)
}

fn synchsafe(b: &[u8]) -> usize {
    b[..4].iter().fold(0, |n, b| n << 7 | (*b & 0x7f) as usize)
}

fn to_synchsafe(n: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|s| (n >> s & 0x7f) as u8)
}

/// A date frame's first value, and whether that is all there is in it.
fn decode(body: &[u8]) -> Option<(String, bool)> {
    let (enc, text) = body.split_first()?;
    let units: Vec<u16> = match enc {
        0 | 3 => text.iter().map(|b| u16::from(*b)).collect(),
        1 | 2 => {
            let little = *enc == 1 && text.starts_with(&[0xff, 0xfe]);
            let text = if *enc == 1 { text.get(2..)? } else { text };
            let unit = |c: &[u8]| if little { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) };
            text.as_chunks::<2>().0.iter().map(|c| unit(c)).collect()
        }
        _ => return None,
    };
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    let clean = units[end..].iter().all(|u| *u == 0);
    Some((String::from_utf16_lossy(&units[..end]), clean))
}

/// `YYYY[-MM[-DD[THH[:MM[:SS]]]]]`
fn well_formed(s: &str) -> bool {
    const SHAPE: &[u8] = b"9999-99-99T99:99:99";
    [4, 7, 10, 13, 16, 19].contains(&s.len())
        && s.bytes().zip(SHAPE).all(|(b, p)| if *p == b'9' { b.is_ascii_digit() } else { b == *p })
}

/// What can be kept of a date: all of it if it is fine, else as much as makes
/// sense, or nothing without a 4-digit year.
fn correct(s: &str) -> Option<String> {
    let s = s.trim();
    let in_range = |r: std::ops::Range<usize>, max: u8| {
        s.get(r).is_none_or(|p| p.parse::<u8>().is_ok_and(|n| (1..=max).contains(&n)))
    };
    if well_formed(s) && in_range(5..7, 12) && in_range(8..10, 31) {
        return Some(s.to_string());
    }
    let mut parts = s.split(['-', '/', '.', 'T', ' ']);
    let mut out = parts.next().filter(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))?.to_string();
    for max in [12, 31] {
        let n = parts.next().filter(|p| p.len() <= 2).and_then(|p| p.parse::<u8>().ok());
        let Some(n) = n.filter(|n| (1..=max).contains(n)) else { break };
        out.push_str(&format!("-{n:02}"));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_makes_sense() {
        for (bad, good) in [
            ("2024-10-2", Some("2024-10-02")),
            ("2024-1-2", Some("2024-01-02")),
            ("2024/10/02", Some("2024-10-02")),
            ("2024-13-01", Some("2024")),
            ("2024-10-02T10:00:00", Some("2024-10-02T10:00:00")),
            ("2024-10-02T10:00:00Z", Some("2024-10-02")),
            ("143", None),
        ] {
            assert_eq!(correct(bad).as_deref(), good, "{bad}");
        }
    }

    #[test]
    fn decodes_both_utf16_orders_and_sees_a_second_value() {
        let le: Vec<u8> = [1, 0xff, 0xfe].into_iter().chain("2024".bytes().flat_map(|b| [b, 0])).collect();
        let be: Vec<u8> = [1, 0xfe, 0xff].into_iter().chain("2024".bytes().flat_map(|b| [0, b])).collect();
        assert_eq!(decode(&le), Some(("2024".into(), true)));
        assert_eq!(decode(&be), Some(("2024".into(), true)));
        assert_eq!(decode(b"\x002024\0"), Some(("2024".into(), true)));
        assert_eq!(decode(b"\x002024\x002024"), Some(("2024".into(), false)));
    }
}
