//! What the tag library's errors mean for the user: "failed to fill whole
//! buffer" is an empty file, "No format could be determined" can be an M4A
//! named .mp3. The library's own words stay at the end, for whoever looks
//! closer.

use std::io::Read;
use std::path::Path;

/// `err` about `path` as the user needs it. Tagsmith's own messages (whole
/// sentences) stay as they are.
pub fn explain(path: &Path, err: String) -> String {
    if err.ends_with('.') && !err.starts_with("Failed to save tags") {
        return err;
    }
    let detail = err.trim_start_matches("Failed to save tags: ");
    let mut head = Vec::new();
    let read = crate::storage::open(path).and_then(|f| f.take(64 * 1024).read_to_end(&mut head));
    if read.is_ok() && head.is_empty() {
        return "The file is empty: it has no sound and no tags.".into();
    }
    let named = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(kind) = kind_of(&head).filter(|k| !k.names().contains(&named.as_str())) {
        return format!(
            "This is really {} file, named .{named}. Rename it to .{} to edit it. ({detail})",
            kind.label(),
            kind.names()[0]
        );
    }
    if let Some(p) = crate::mend::problem(path) {
        return format!("{p}, left by another program. Repair cuts it off; the sound stays as it is. ({detail})");
    }
    format!("The file is damaged or cut short, so its tags can't be read or saved. ({detail})")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Mp3,
    Aac,
    Flac,
    Ogg,
    Opus,
    Wav,
    Aiff,
    Mp4,
    Matroska,
}

impl Kind {
    /// Its extensions, the usual one first.
    fn names(self) -> &'static [&'static str] {
        match self {
            Kind::Mp3 => &["mp3"],
            Kind::Aac => &["aac"],
            Kind::Flac => &["flac"],
            // (Opus is in Ogg: either name does.)
            Kind::Ogg => &["ogg", "oga", "opus"],
            Kind::Opus => &["opus", "ogg", "oga"],
            Kind::Wav => &["wav"],
            Kind::Aiff => &["aiff", "aif"],
            Kind::Mp4 => &["m4a", "m4b", "mp4", "m4v", "mov"],
            Kind::Matroska => &["mkv", "webm", "mka"],
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kind::Mp3 => "an MP3",
            Kind::Aac => "an AAC",
            Kind::Flac => "a FLAC",
            Kind::Ogg => "an Ogg",
            Kind::Opus => "an Opus",
            Kind::Wav => "a WAV",
            Kind::Aiff => "an AIFF",
            Kind::Mp4 => "an M4A / MP4",
            Kind::Matroska => "an MKV / WebM",
        }
    }
}

/// What the file is by its first bytes; `None` when it doesn't say.
fn kind_of(head: &[u8]) -> Option<Kind> {
    let at = |i: usize, s: &[u8]| head.get(i..i + s.len()) == Some(s);
    if at(0, b"ID3") && head.len() >= 10 && head[6..10].iter().all(|b| *b < 0x80) {
        // Past the tag, if it's all here.
        let size = 10 + head[6..10].iter().fold(0usize, |n, b| n << 7 | *b as usize);
        return match head.get(size..) {
            Some(rest) if !rest.is_empty() => kind_of(rest).or(Some(Kind::Mp3)),
            _ => Some(Kind::Mp3),
        };
    }
    match () {
        _ if at(0, b"fLaC") => Some(Kind::Flac),
        _ if at(0, b"OggS") => Some(if head.windows(8).any(|w| w == b"OpusHead") { Kind::Opus } else { Kind::Ogg }),
        _ if at(0, b"RIFF") && at(8, b"WAVE") => Some(Kind::Wav),
        _ if at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")) => Some(Kind::Aiff),
        _ if at(4, b"ftyp") => Some(Kind::Mp4),
        _ if at(0, &[0x1a, 0x45, 0xdf, 0xa3]) => Some(Kind::Matroska),
        // ADTS (AAC) has layer 0 where MPEG audio has 1 to 3.
        _ if head.len() >= 2 && head[0] == 0xff && head[1] & 0xf0 == 0xf0 && head[1] & 0x06 == 0 => Some(Kind::Aac),
        _ if head.len() >= 2 && head[0] == 0xff && head[1] & 0xe0 == 0xe0 => Some(Kind::Mp3),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_say_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, data: &[u8]| {
            let p = dir.path().join(name);
            std::fs::write(&p, data).unwrap();
            p
        };
        let e = |p: &Path, err: &str| explain(p, err.to_string());
        assert_eq!(e(&file("a.mp3", b""), "failed to fill whole buffer"), "The file is empty: it has no sound and no tags.");
        let m4a = file("b.mp3", b"\0\0\0\x20ftypM4A \0\0\0\0");
        assert!(e(&m4a, "Mpeg: File contains an invalid frame").starts_with("This is really an M4A / MP4 file, named .mp3. Rename it to .m4a"));
        let flac = file("c.m4a", b"ID3\x03\x00\x00\x00\x00\x00\x00fLaC\0\0\0\x22");
        assert!(e(&flac, "No format could be determined from the provided file").starts_with("This is really a FLAC file, named .m4a."));
        assert!(e(&file("d.m4b", b"\0\0\0\x20ftypM4B "), "Mp4: No \"moov\" atom found").starts_with("The file is damaged"));
        let junk = file("e.ogg", b"junk junk junk");
        assert_eq!(e(&junk, "Failed to save tags: Page is missing a magic signature"),
            "The file is damaged or cut short, so its tags can't be read or saved. (Page is missing a magic signature)");
        // Tagsmith's own stay.
        assert_eq!(e(&junk, "The file is read-only."), "The file is read-only.");
        // An Opus file named .ogg is fine; an MP3 named .ogg isn't.
        assert!(!e(&file("f.ogg", b"OggS\0\0\0\0OpusHead"), "x").starts_with("This is really"));
        assert!(e(&file("g.ogg", &[0xff, 0xfb, 0x90, 0x64]), "x").starts_with("This is really an MP3 file"));
    }
}
