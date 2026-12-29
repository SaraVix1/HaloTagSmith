//! Damaged files of every kind Tagsmith opens (made with ffmpeg; skipped
//! without it): nothing may crash, and a save either works with the sound
//! untouched or leaves the file exactly as it was.

use std::path::{Path, PathBuf};
use std::process::Command;

use tagsmith_core::edit::{self, Change, Saving};
use tagsmith_core::folder::{scan, Progress};
use tagsmith_core::{Field, Value};

const KINDS: [&str; 9] = ["mp3", "flac", "m4a", "ogg", "opus", "wav", "aiff", "aac", "m4b"];

fn kinds() -> Vec<String> {
    std::env::var("TAGSMITH_KINDS").map_or(KINDS.map(String::from).to_vec(), |k| k.split(',').map(String::from).collect())
}

fn make(path: &Path) -> bool {
    let ext = path.extension().unwrap().to_str().unwrap();
    let mut c = Command::new("ffmpeg");
    c.args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=f=440:d=3"]);
    match ext {
        "m4b" => c.args(["-c:a", "aac", "-f", "mp4"]),
        "aac" => c.args(["-c:a", "aac", "-f", "adts"]),
        _ => &mut c,
    };
    c.args(["-metadata", "title=Old title", "-metadata", "artist=Someone"]).arg(path);
    c.status().is_ok_and(|s| s.success())
}

/// What ffmpeg hears: the same after a save, or the sound was touched.
fn sound(path: &Path) -> Option<String> {
    let out = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(path).args(["-map", "0:a", "-f", "md5", "-"]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Ways files get damaged out there, each from a good file's bytes.
fn damages(ext: &str, good: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let mut out = vec![
        ("empty", Vec::new()),
        ("only a few bytes", good[..good.len().min(20)].to_vec()),
        ("cut off half way", good[..good.len() / 2].to_vec()),
        ("junk in front", [b"\0\0\0junk before the file".as_slice(), good].concat()),
        ("zeros in front", [vec![0; 2048], good.to_vec()].concat()),
        ("junk at the end", [good, b"junk after the end of the file".as_slice()].concat()),
    ];
    // An ID3 tag in front of what isn't an MP3.
    let id3 = b"ID3\x03\x00\x00\x00\x00\x00\x13TIT2\x00\x00\x00\x09\x00\x00\x00From ID3";
    if ext != "mp3" {
        out.push(("an ID3 tag in front", [id3.as_slice(), good].concat()));
    } else {
        // Two tags, one after the other.
        out.push(("two ID3 tags", [id3.as_slice(), good].concat()));
        // A tag that says it is longer than the file.
        let mut long = good.to_vec();
        long[6..10].copy_from_slice(&[0x7f, 0x7f, 0x7f, 0x7f]);
        out.push(("a tag longer than the file", long));
    }
    out
}

#[test]
#[ignore]
fn damaged_files_never_break() {
    let dir = tempfile::tempdir().unwrap();
    let saving = Saving::within(&dir.path().join(".keep"));
    let mut report = Vec::new();
    for ext in kinds() {
        let ext = ext.as_str();
        let good = dir.path().join(format!("good.{ext}"));
        if !make(&good) {
            eprintln!("ffmpeg can't make {ext}: skipped");
            continue;
        }
        let bytes = std::fs::read(&good).unwrap();
        // Also: the wrong extension for what it is.
        let mut all = damages(ext, &bytes);
        let other = if ext == "mp3" { "m4a" } else { "mp3" };
        all.push(("named as another kind", bytes.clone()));
        for (i, (what, data)) in all.into_iter().enumerate() {
            let name = if what == "named as another kind" { format!("d{i}.{other}") } else { format!("d{i}.{ext}") };
            let one = dir.path().join(format!("{ext}-{i}"));
            std::fs::create_dir_all(&one).unwrap();
            let p: PathBuf = one.join(name);
            std::fs::write(&p, &data).unwrap();
            let heard = sound(&p);
            let found = scan(&one, &[], &Progress::default()).unwrap();
            let mut read = found.first().and_then(|e| e.error.clone());
            // As the user would: Repair, where it is offered.
            if read.is_some() && tagsmith_core::mend::problem(&p).is_some() {
                tagsmith_core::mend::repair(&p).unwrap();
                let again = scan(&one, &[], &Progress::default()).unwrap();
                read = match again.first().and_then(|e| e.error.clone()) {
                    None if sound(&p) == sound(&good) => Some("repaired".into()),
                    None => Some("BROKEN: repaired, sound changed".into()),
                    Some(e) => Some(format!("repaired, still: {e}")),
                };
            }
            let data = &std::fs::read(&p).unwrap();
            let c = Change { path: p.clone(), fields: vec![(Field::Title, Value::Text(Some("New".into())))], ..Default::default() };
            let out = edit::apply(&[c], &saving, &Progress::default());
            let after = std::fs::read(&p).unwrap();
            let line = match out.failed.first() {
                Some((_, e)) if after == *data => format!("not saved, file unchanged: {e}"),
                Some((_, e)) => format!("BROKEN: not saved but changed: {e}"),
                // The same sound, or that of the file before it was damaged
                // (junk in front cut off).
                None if heard.is_some() && sound(&p) != heard && sound(&p) != sound(&good) => {
                    let keep = dir.path().join(format!("broken-{ext}-{i}"));
                    std::fs::write(keep.with_extension("before"), data).unwrap();
                    std::fs::copy(&p, keep.with_extension("after")).unwrap();
                    if let Ok(d) = std::env::var("TAGSMITH_KEEP") {
                        let _ = std::fs::write(Path::new(&d).join(format!("{ext}-{i}-before.{ext}")), data);
                        let _ = std::fs::copy(&p, Path::new(&d).join(format!("{ext}-{i}-after.{ext}")));
                    }
                    "BROKEN: saved, sound changed".to_string()
                }
                None => {
                    let again = scan(&one, &[], &Progress::default()).unwrap();
                    match again.first().map(|e| (e.tags.title.clone(), e.error.clone())) {
                        Some((Some(t), None)) if t == "New" => "saved".to_string(),
                        other => format!("BROKEN: saved, then reads {other:?}"),
                    }
                }
            };
            report.push(format!("{ext:5} {what:28} read: {:40} save: {line}", read.unwrap_or_else(|| "ok".into())));
        }
    }
    println!("\n{}", report.join("\n"));
    assert!(!report.iter().any(|l| l.contains("BROKEN")), "a file was damaged");
    // Each kind of damage that can be undone is.
    for l in &report {
        let mended = ["junk in front", "zeros in front", "junk at the end", "two ID3 tags", "an ID3 tag in front"];
        if mended.iter().any(|m| l.contains(m)) && !l.contains("m4a") && !l.contains("m4b") {
            assert!(l.ends_with("save: saved"), "{l}");
        }
    }
}

/// The length shown comes from the file's own headers, right for each kind.
#[test]
fn lengths_come_from_the_file() {
    let dir = tempfile::tempdir().unwrap();
    for ext in KINDS {
        let p = dir.path().join(format!("a.{ext}"));
        if !make(&p) {
            continue;
        }
        let secs = edit::length(&p).map(|d| d.as_secs_f64());
        assert!(secs.is_some_and(|s| (2.9..3.2).contains(&s)), "{ext}: {secs:?}");
    }
    let empty = dir.path().join("e.mp3");
    std::fs::write(&empty, b"").unwrap();
    assert_eq!(edit::length(&empty), None);
}
