//! MP3s with stray bytes between the ID3 tag and the sound: what was left of
//! an older, longer tag when another program wrote a shorter one over it. The
//! tag reads fine, but nothing can be saved: the sound isn't where the tag
//! says it starts. Those bytes become empty room inside the tag; the sound
//! stays where it is, untouched.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// How far past the tag to look for the sound.
const LOOK: usize = 16 * 1024 * 1024;

/// Make the tag reach the sound, if stray bytes are in between.
pub fn repair(path: &Path) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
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

/// Where the tag ends and where the sound starts, when something else is in
/// between.
fn stray(path: &Path) -> std::io::Result<Option<(u64, u64)>> {
    let is_mp3 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
    if !is_mp3 {
        return Ok(None);
    }
    let mut f = File::open(path)?;
    let mut head = [0; 10];
    if f.read_exact(&mut head).is_err() || &head[..3] != b"ID3" {
        return Ok(None);
    }
    // A footer (0x10) comes after the tag: left alone.
    if !matches!(head[3], 2..=4) || head[5] & 0x10 != 0 || head[6..].iter().any(|b| *b >= 0x80) {
        return Ok(None);
    }
    let end = 10 + head[6..].iter().fold(0u64, |n, b| n << 7 | *b as u64);
    f.seek(SeekFrom::Start(end))?;
    let mut rest = Vec::new();
    f.take(LOOK as u64).read_to_end(&mut rest)?;
    if rest.starts_with(b"ID3") || frame(&rest, 0).is_some() {
        return Ok(None);
    }
    // Only room after the tag: readers skip that.
    let Some(sound) = (0..rest.len()).find(|i| frame(&rest, *i).is_some()) else { return Ok(None) };
    if rest[..sound].iter().all(|b| *b == 0) {
        return Ok(None);
    }
    Ok(Some((end, end + sound as u64)))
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
