//! The whole path on real files: scan, change, read back, undo, watch.
//! Formats other than WAV are made with ffmpeg and skipped without it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::Duration;

use tagsmith_core::edit::{self, Saving, Change, FRONT_COVER};
use tagsmith_core::folder::{scan, Progress};
use tagsmith_core::{watch, Field, Value};

fn wav(path: &Path) {
    let n = 1600u32;
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 1, 0]);
    b.extend(8000u32.to_le_bytes());
    b.extend(16000u32.to_le_bytes());
    b.extend([2, 0, 16, 0]);
    b.extend(b"data");
    b.extend(n.to_le_bytes());
    b.resize(b.len() + n as usize, 0);
    std::fs::write(path, b).unwrap();
}

fn ffmpeg(path: &Path) -> bool {
    let mut c = Command::new("ffmpeg");
    c.args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=d=1"]);
    if path.extension().is_some_and(|e| e == "m4b") {
        c.args(["-c:a", "aac", "-f", "mp4"]);
    }
    c.arg(path).status().is_ok_and(|s| s.success())
}

fn text(s: &str) -> Value {
    Value::Text(Some(s.into()))
}

fn list(l: &[&str]) -> Value {
    Value::List(l.iter().map(|s| s.to_string()).collect())
}

#[test]
fn change_and_undo_in_every_format() {
    let dir = tempfile::tempdir().unwrap();
    let covers = tempfile::tempdir().unwrap();
    let files: Vec<PathBuf> = ["mp3", "flac", "m4a", "m4b", "ogg", "opus"]
        .iter()
        .map(|e| dir.path().join(format!("a.{e}")))
        .filter(|p| ffmpeg(p))
        .collect();
    let png = covers.path().join("new.png");
    std::fs::write(&png, b"\x89PNG\r\n\x1a\nfirst").unwrap();
    let png2 = covers.path().join("new2.png");
    std::fs::write(&png2, b"\x89PNG\r\n\x1a\nsecond").unwrap();
    let pic = |p: &Path| Value::Pictures(vec![(p.to_str().unwrap().into(), FRONT_COVER)]);
    let progress = Progress::default();

    let make = |fields: Vec<(Field, Value)>| -> Vec<Change> {
        files.iter().map(|p| Change { path: p.clone(), fields: fields.clone(), ..Default::default() }).collect()
    };
    let first = vec![
        (Field::Title, text("One")),
        (Field::Album, text("Book")),
        (Field::Composers, list(&["Deva", "Raja"])),
        (Field::Year, Value::Number(Some(1992))),
        (Field::Narrator, list(&["Kate"])),
        (Field::Series, text("Wheel")),
        (Field::Cover, pic(&png)),
    ];
    let out = edit::apply(&make(first), &Saving::within(covers.path()), &progress);
    assert_eq!((out.failed.len(), out.undo.len()), (0, files.len()), "{:?}", out.failed);
    let before = scan(dir.path(), &[], &progress).unwrap();
    for e in &before {
        assert_eq!(tagsmith_core::names::of(&e.tags, Field::Composers), ["Deva", "Raja"], "{:?}", e.path);
    }

    let second = vec![
        (Field::Title, Value::Text(None)),
        (Field::Composers, list(&["Ilaiyaraaja"])),
        (Field::Narrator, list(&["Michael"])),
        (Field::Year, Value::Number(Some(2001))),
        (Field::Cover, pic(&png2)),
    ];
    let out = edit::apply(&make(second), &Saving::within(covers.path()), &progress);
    assert!(out.failed.is_empty(), "{:?}", out.failed);
    let after = scan(dir.path(), &before, &progress).unwrap();
    for e in &after {
        assert_eq!(e.tags.title, None, "{:?}", e.path);
        assert_eq!(e.tags.album.as_deref(), Some("Book"), "{:?}", e.path);
        assert_eq!(e.tags.composers, ["Ilaiyaraaja"], "{:?}", e.path);
        assert_eq!(e.tags.narrator, ["Michael"], "{:?}", e.path);
        assert!(edit::cover(&e.path).unwrap().ends_with(b"second"), "{:?}", e.path);
    }

    let back = edit::apply(&out.undo, &Saving::within(covers.path()), &progress);
    assert!(back.failed.is_empty(), "{:?}", back.failed);
    let undone = scan(dir.path(), &after, &progress).unwrap();
    for (a, b) in before.iter().zip(&undone) {
        assert_eq!(a.tags, b.tags, "{:?}", a.path);
        assert!(edit::cover(&b.path).unwrap().ends_with(b"first"), "{:?}", b.path);
    }
}

/// An MP3 whose tag has `date` as its TYER frame.
/// "1/7" is one text in FLAC, OGG and Opus: both numbers are shown, and a new
/// track number keeps the total.
#[test]
fn a_track_number_with_its_total() {
    let dir = tempfile::tempdir().unwrap();
    let covers = tempfile::tempdir().unwrap();
    let made = ["mp3", "flac", "ogg", "opus"].map(|e| {
        let to = dir.path().join(format!("a.{e}"));
        let args = ["-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=d=1", "-metadata", "track=1/7", "-metadata", "disc=2/3"];
        Command::new("ffmpeg").args(args).arg(&to).status().is_ok_and(|s| s.success())
    });
    let progress = Progress::default();
    let all = || {
        let read = scan(dir.path(), &[], &progress).unwrap();
        assert_eq!(read.len(), made.iter().filter(|m| **m).count());
        read
    };
    let numbers = |want: [u32; 4]| {
        for e in all() {
            let t = &e.tags;
            assert_eq!([t.track, t.track_total, t.disc, t.disc_total], want.map(Some), "{:?}", e.path);
        }
    };
    numbers([1, 7, 2, 3]);
    let fields = vec![(Field::Track, Value::Number(Some(4))), (Field::Disc, Value::Number(Some(1)))];
    let changes: Vec<Change> =
        all().iter().map(|e| Change { path: e.path.clone(), fields: fields.clone(), ..Default::default() }).collect();
    let out = edit::apply(&changes, &Saving::within(covers.path()), &progress);
    assert!(out.failed.is_empty(), "{:?}", out.failed);
    numbers([4, 7, 1, 3]);
    let back = edit::apply(&out.undo, &Saving::within(covers.path()), &progress);
    assert!(back.failed.is_empty(), "{:?}", back.failed);
    numbers([1, 7, 2, 3]);
}

fn mp3_with_date(path: &Path, date: &[u8]) {
    let frame = |id: &[u8], text: &[u8]| {
        let mut f = id.to_vec();
        f.extend((text.len() as u32 + 1).to_be_bytes());
        f.extend([0, 0, 0]);
        f.extend(text);
        f
    };
    let tag = [frame(b"TIT2", b"Episode"), frame(b"TYER", date), frame(b"TCON", b"Audiobook")].concat();
    let n = tag.len();
    let mut b = b"ID3\x03\0\0\0\0".to_vec();
    b.extend([(n >> 7) as u8, (n & 0x7f) as u8]);
    b.extend(tag);
    for _ in 0..20 {
        b.extend([0xff, 0xfb, 0x90, 0x00]); // 128 kbit/s, 44.1 kHz: 417 bytes
        b.resize(b.len() + 413, 0);
    }
    std::fs::write(path, b).unwrap();
}

#[test]
fn malformed_dates_can_be_read_and_edited() {
    let dir = tempfile::tempdir().unwrap();
    let cases: [(&[u8], _, &[u8]); 5] = [
        (b"2024-10-2\0", Some(2024), b"2024-10-02"),
        (b"2024-10-02", Some(2024), b"2024-10-02"),
        (b"2025-05-23\x002025-05-23\0", Some(2025), b"2025-05-23"),
        (b"2024\x002024\0", Some(2024), b"2024"),
        (b"143\0", None, b""),
    ];
    for (i, (date, year, kept)) in cases.into_iter().enumerate() {
        let p = dir.path().join(format!("{i}.mp3"));
        mp3_with_date(&p, date);
        let before = std::fs::read(&p).unwrap();
        let e = tagsmith_core::folder::Entry::load(p.clone()).unwrap();
        assert_eq!((e.error.as_deref(), e.is_book(), e.tags.year), (None, true, year), "{date:?}");
        assert_eq!(std::fs::read(&p).unwrap(), before, "reading changes nothing");

        let c = Change { path: p.clone(), fields: vec![(Field::Album, text("Book"))], ..Default::default() };
        let out = edit::apply(&[c], &Saving::within(dir.path()), &Progress::default());
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        let t = halo_tags::read(p.to_str().unwrap()).unwrap();
        assert_eq!((t.title.as_deref(), t.album.as_deref(), t.year), (Some("Episode"), Some("Book"), year));
        let after = std::fs::read(&p).unwrap();
        assert!(after.ends_with(&before[before.len() - 417 * 20..]), "audio untouched");
        let whole = after.windows(10).any(|w| w == b"2024-10-02" || w == b"2025-05-23");
        assert_eq!(whole, kept.len() == 10, "the full date is kept: {date:?}");
    }
}

#[test]
fn one_bad_file_does_not_stop_the_rest_or_get_half_saved() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("good.wav");
    let other = dir.path().join("other.wav");
    wav(&good);
    wav(&other);
    let gone = dir.path().join("gone.wav");
    let change = |p: &PathBuf, fields| Change { path: p.clone(), fields, ..Default::default() };
    let out = edit::apply(
        &[
            change(&gone, vec![(Field::Title, text("T"))]),
            change(&other, vec![(Field::Title, text("T")), (Field::Narrator, list(&["N"]))]),
            change(&good, vec![(Field::Title, text("T"))]),
        ],
        &Saving::within(dir.path()),
        &Progress::default(),
    );
    let failed: Vec<_> = out.failed.iter().map(|(p, _)| p.clone()).collect();
    assert_eq!(failed, [gone, other.clone()]);
    assert_eq!(out.undo.len(), 1);
    let entries = scan(dir.path(), &[], &Progress::default()).unwrap();
    let title = |p: &PathBuf| entries.iter().find(|e| e.path == *p).unwrap().tags.title.clone();
    assert_eq!((title(&good).as_deref(), title(&other)), (Some("T"), None));

    // Nothing to change: the file isn't written and there is nothing to undo.
    let stamp = entries.iter().find(|e| e.path == good).unwrap().stamp;
    let out = edit::apply(&[change(&good, vec![(Field::Title, text("T"))])], &Saving::within(dir.path()), &Progress::default());
    assert!(out.undo.is_empty() && out.failed.is_empty());
    assert_eq!(tagsmith_core::folder::Stamp::of(&good), Some(stamp));
}

#[test]
fn rescan_reads_only_what_changed() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    wav(&dir.path().join("a.wav"));
    wav(&dir.path().join("sub/b.wav"));
    std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
    std::fs::write(dir.path().join("broken.flac"), "not audio").unwrap();
    // As if they had been there for a while (see `Stamp::settled`).
    let old = std::time::SystemTime::now() - Duration::from_secs(60);
    for f in ["a.wav", "sub/b.wav", "broken.flac"] {
        std::fs::File::options().write(true).open(dir.path().join(f)).unwrap().set_modified(old).unwrap();
    }
    let p = Progress::default();
    let first = scan(dir.path(), &[], &p).unwrap();
    assert_eq!(first.len(), 3);
    assert!(first.iter().find(|e| e.ext() == "flac").unwrap().error.is_some());

    std::fs::remove_file(dir.path().join("a.wav")).unwrap();
    wav(&dir.path().join("c.wav"));
    let second = scan(dir.path(), &first, &p).unwrap();
    assert_eq!(p.total.load(std::sync::atomic::Ordering::Relaxed), 1);
    let names: Vec<_> = second.iter().map(|e| e.file_name()).collect();
    assert_eq!(names, ["broken.flac", "c.wav", "b.wav"]);
    assert!(scan(&dir.path().join("nope"), &[], &p).is_err());
}

#[test]
fn watcher_reports_outside_changes_but_not_reading() {
    let dir = tempfile::tempdir().unwrap();
    wav(&dir.path().join("a.wav"));
    let (tx, rx) = channel();
    let _w = watch::start(dir.path(), move || tx.send(()).is_ok()).unwrap();
    std::fs::read(dir.path().join("a.wav")).unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(1500)).is_err(), "reading is not a change");
    wav(&dir.path().join("b.wav"));
    wav(&dir.path().join("c.wav"));
    rx.recv_timeout(Duration::from_secs(10)).expect("no change reported");
    assert!(rx.recv_timeout(Duration::from_millis(1500)).is_err(), "one report for a burst");
}

/// All a screen needs, without one: open, filter, select, type, save, undo.
#[test]
fn a_whole_edit_through_the_editor() {
    use tagsmith_core::editor::{Editor, Written};
    use tagsmith_core::mode::Mode;
    let d = tempfile::tempdir().unwrap();
    let saving = Saving::within(&d.path().join(".keep"));
    for (n, artist) in [("a.wav", "Raja"), ("b.wav", "Deva")] {
        wav(&d.path().join(n));
        let c = Change { path: d.path().join(n), fields: vec![(Field::Artists, list(&[artist]))], ..Default::default() };
        assert!(edit::apply(&[c], &saving, &Progress::default()).failed.is_empty());
    }
    let mut e = Editor::default();
    let scan = |e: &mut Editor, opened| {
        let found = tagsmith_core::folder::scan(d.path(), &e.entries, &Progress::default()).unwrap();
        e.load(found, opened);
        assert!(!e.refresh(), "no edits lost");
    };
    scan(&mut e, Some(None));
    assert_eq!((e.mode, e.shown.len()), (Mode::Music, 2));
    e.filter_by(Field::Artists);
    e.tick("Raja".into(), false);
    e.refresh();
    e.select(0, false, false);
    e.edit(Field::Title, "New".into());
    e.edit_file_name("c".into());
    let out = edit::apply(&e.changes().unwrap(), &saving, &Progress::default());
    assert_eq!(e.saved(Written::Edit("x".into()), &out).note, "Renamed 1 file.");
    scan(&mut e, None);
    let first = e.targets().next().unwrap();
    assert_eq!((first.file_name().as_str(), first.tags.title.as_deref(), e.dirty()), ("c.wav", Some("New"), false));

    let (what, back) = e.undo.pop().unwrap();
    let out = edit::apply(&back, &saving, &Progress::default());
    e.saved(Written::Undo(what, back), &out);
    scan(&mut e, None);
    let first = e.targets().next().unwrap();
    assert_eq!((first.file_name().as_str(), first.tags.title.as_deref(), e.undo.len()), ("a.wav", None, 0));
}
