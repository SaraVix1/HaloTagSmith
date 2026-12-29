//! Editing real videos made with ffmpeg (skipped without it): the picture and
//! sound must stay identical, and ffmpeg must see the new tags.

use std::path::{Path, PathBuf};
use std::process::Command;

use tagsmith_core::edit::{self, Change, Saving};
use tagsmith_core::folder::Progress;
use tagsmith_core::video::{self, SaveMode, TrackKind};
use tagsmith_core::{Field, Value};

/// Two audio and two subtitle tracks; `extra` = more ffmpeg options.
fn make(path: &Path, extra: &[&str]) -> bool {
    let srt = path.with_extension("srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,500\nHello\n").unwrap();
    let mkv = path.extension().unwrap() == "mkv";
    let webm = path.extension().unwrap() == "webm";
    let mut c = Command::new("ffmpeg");
    c.args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=d=3:s=160x120:r=10"]);
    c.args(["-f", "lavfi", "-i", "sine=d=3", "-f", "lavfi", "-i", "sine=f=880:d=3", "-i"]).arg(&srt).arg("-i").arg(&srt);
    c.args(["-map", "0", "-map", "1", "-map", "2", "-map", "3", "-map", "4"]);
    match (mkv, webm) {
        (true, _) => c.args(["-c:v", "mpeg4", "-c:a", "aac", "-c:s", "srt"]),
        (_, true) => c.args(["-c:v", "libvpx", "-c:a", "libopus", "-c:s", "webvtt"]),
        _ => c.args(["-c:v", "mpeg4", "-c:a", "aac", "-c:s", "mov_text"]),
    };
    c.args(["-metadata:s:a:0", "language=tam", "-metadata:s:a:1", "language=eng", "-metadata", "title=Old title", "-metadata", "genre=Old"]);
    c.args(extra).arg(path);
    c.status().is_ok_and(|s| s.success())
}

/// A hash of every packet of every track, with its times.
fn packets(path: &Path) -> String {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-map", "0:a", "-map", "0:s", "-c", "copy", "-f", "framemd5", "-"])
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{path:?}: {}", String::from_utf8_lossy(&out.stderr));
    // The header repeats tags; only the packets matter.
    String::from_utf8(out.stdout).unwrap().lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>().join("\n")
}

fn probe(path: &Path) -> String {
    let out = Command::new("ffprobe").args(["-v", "error", "-show_format", "-show_streams"]).arg(path).output().unwrap();
    assert!(out.stderr.is_empty(), "{path:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn text(s: &str) -> Value {
    Value::Text(Some(s.into()))
}

fn list(l: &[&str]) -> Value {
    Value::List(l.iter().map(|s| s.to_string()).collect())
}

fn samples(dir: &Path) -> Vec<PathBuf> {
    let all: [(&str, &[&str]); 9] = [
        ("plain.mkv", &[]),
        ("tight.mkv", &["-cues_to_front", "1", "-reserve_index_space", "2000"]),
        ("live.mkv", &["-live", "1"]),
        ("a.webm", &[]),
        ("end.mp4", &[]),
        ("front.mp4", &["-movflags", "+faststart"]),
        ("a.m4v", &["-f", "mp4", "-movflags", "+faststart"]),
        ("a.mov", &[]),
        ("front.mov", &["-movflags", "+faststart"]),
    ];
    all.iter().map(|(n, o)| (dir.join(n), o)).filter(|(p, o)| make(p, o)).map(|(p, _)| p).collect()
}

#[test]
fn edits_leave_picture_and_sound_identical() {
    let dir = tempfile::tempdir().unwrap();
    let journals = dir.path().join("journals");
    let files = samples(dir.path());
    assert!(files.len() == 9 || Command::new("ffmpeg").arg("-version").output().is_err(), "made only {files:?}");
    let cover = dir.path().join("c.png");
    // Larger than any gap: must go to the end of the file.
    let noise = ["-f", "lavfi", "-i", "nullsrc=s=400x400,geq=random(1)*255:128:128", "-frames:v", "1"];
    let _ = Command::new("ffmpeg").args(["-loglevel", "error", "-y"]).args(noise).arg(&cover).status();
    assert!(files.is_empty() || std::fs::metadata(&cover).unwrap().len() > 100_000);

    for original in &files {
        let before = packets(original);
        let webm = original.extension().unwrap() == "webm";
        let info = video::read(original).unwrap();
        assert_eq!(info.tags.title.as_deref(), Some("Old title"), "{original:?}");
        assert_eq!(info.tags.genres, ["Old"], "{original:?}");
        let kinds: Vec<_> = info.tracks.iter().map(|t| t.kind).collect();
        use TrackKind::*;
        assert_eq!(kinds, [Video, Audio, Audio, Subtitle, Subtitle], "{original:?}");
        assert_eq!((info.tracks[1].language.as_str(), info.tracks[1].name.as_str()), ("tam", ""), "{original:?}");

        for mode in [SaveMode::Copy, SaveMode::Direct] {
            let ext = original.extension().unwrap().to_string_lossy();
            let p = dir.path().join(format!("edited.{ext}"));
            std::fs::copy(original, &p).unwrap();
            let write = |f: &[(Field, Value)], t: &[(u64, String)]| {
                video::write(&p, f, t, mode, &journals, &Progress::default()).unwrap_or_else(|e| panic!("{original:?} {mode:?}: {e}"));
                assert_eq!(packets(&p), before, "{original:?} {mode:?}");
                probe(&p)
            };
            let long = "A long description. ".repeat(600);
            let fields = vec![
                (Field::Title, text("New title")),
                (Field::Genres, list(&["Drama", "Family"])),
                (Field::Series, text("The Show")),
                (Field::Disc, Value::Number(Some(2))),
                (Field::SeriesPart, text("7")),
                (Field::Year, Value::Number(Some(2021))),
                (Field::OriginalDate, text("2021-03-04")),
                (Field::Conductor, text("Some Director")),
                (Field::Narrator, list(&["One Actor", "Two Actor"])),
                (Field::Description, text(long.trim())),
            ];
            let names: Vec<_> = info.tracks.iter().skip(1).map(|t| (t.id, format!("தமிழ் name {}", t.id))).collect();
            let seen = write(&fields, &names);
            assert!(seen.contains("New title") && !seen.contains("Old title"), "{original:?}\n{seen}");
            for (_, n) in &names {
                assert!(seen.contains(n.as_str()), "{original:?}: ffmpeg doesn't see {n}\n{seen}");
            }
            let now = video::read(&p).unwrap();
            for (f, v) in &fields {
                let text = tagsmith_core::names::to_text;
                assert_eq!(text(&now.tags.get(*f)), text(v), "{original:?} {f:?}");
            }

            // Again and again: small, with a cover, without anything.
            write(&[(Field::Title, text("x"))], &[]);
            if webm {
                let c = (Field::Cover, Value::Pictures(vec![(cover.to_str().unwrap().into(), 3)]));
                assert!(video::write(&p, &[c], &[], mode, &journals, &Progress::default()).is_err());
            } else {
                write(&[(Field::Cover, Value::Pictures(vec![(cover.to_str().unwrap().into(), 3)]))], &[]);
                assert_eq!(video::cover(&p).unwrap(), Some(std::fs::read(&cover).unwrap()), "{original:?}");
                write(&[(Field::Cover, Value::Pictures(vec![]))], &[]);
                assert_eq!(video::cover(&p).unwrap(), None);
            }
            let clear: Vec<_> = fields
                .iter()
                .map(|(f, v)| match v {
                    Value::Text(_) => (*f, Value::Text(None)),
                    Value::Number(_) => (*f, Value::Number(None)),
                    _ => (*f, Value::List(vec![])),
                })
                .collect();
            let none: Vec<_> = names.iter().map(|(id, _)| (*id, String::new())).collect();
            write(&clear, &none);
            let now = video::read(&p).unwrap();
            assert_eq!(now.tags, tagsmith_core::Tags::default(), "{original:?}");
            assert!(now.tracks.iter().all(|t| t.name.is_empty()), "{original:?}");
            let grown = std::fs::metadata(&p).unwrap().len() as i64 - std::fs::metadata(original).unwrap().len() as i64;
            assert!(grown < 60_000, "{original:?} {mode:?} grew by {grown}");
        }
    }
    assert!(!journals.exists() || std::fs::read_dir(&journals).unwrap().count() == 0);
}

#[test]
fn seeking_still_works_after_an_edit() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["s.mkv", "s.mp4"] {
        let p = dir.path().join(name);
        if !make(&p, &["-movflags", "+faststart"][..if name == "s.mp4" { 2 } else { 0 }]) {
            continue;
        }
        let frame = || {
            let out = Command::new("ffmpeg")
                .args(["-v", "error", "-ss", "2", "-i"])
                .arg(&p)
                .args(["-map", "0:v", "-frames:v", "1", "-f", "md5", "-"])
                .output()
                .unwrap();
            (out.stdout, out.stderr)
        };
        let before = frame();
        let f = [(Field::Description, text(&"long ".repeat(9000)))];
        video::write(&p, &f, &[], SaveMode::Direct, dir.path(), &Progress::default()).unwrap();
        assert_eq!(frame(), before, "{name}");
    }
}

#[test]
fn broken_files_are_refused_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["b.mkv", "b.mp4"] {
        let p = dir.path().join(name);
        std::fs::write(&p, b"not a video at all, just some text in a file").unwrap();
        assert!(video::read(&p).is_err(), "{name}");
        if !make(&p, &[]) {
            continue;
        }
        let whole = std::fs::read(&p).unwrap();
        // Cut off anywhere: an error or a clean read, never a panic or a write.
        for n in (1..20).map(|i| whole.len() * i / 20) {
            std::fs::write(&p, &whole[..n]).unwrap();
            let _ = video::read(&p);
            let r = video::write(&p, &[(Field::Title, text("T"))], &[], SaveMode::Direct, dir.path(), &Progress::default());
            assert!(r.is_err(), "{name} cut at {n}");
            assert_eq!(std::fs::read(&p).unwrap(), whole[..n]);
        }
    }
}

#[test]
fn saving_and_undoing_a_video_with_a_new_name() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.mkv");
    if !make(&p, &["-metadata", "DATE_RELEASED=2020-05-06"]) {
        return;
    }
    let before = (packets(&p), video::read(&p).unwrap());
    let to = dir.path().join("b.mkv");
    let c = Change {
        path: p.clone(),
        fields: vec![(Field::Year, Value::Number(None)), (Field::Title, text("New"))],
        tracks: vec![(2, "Tamil".into())],
        rename: Some(to.clone()),
    };
    for mode in [SaveMode::Copy, SaveMode::Direct] {
        let saving = Saving { video: mode, ..Saving::within(&dir.path().join("keep")) };
        let out = edit::apply(std::slice::from_ref(&c), &saving, &Progress::default());
        assert!(out.failed.is_empty() && !p.exists(), "{out:?}");
        let now = video::read(&to).unwrap();
        assert_eq!((now.tags.year, now.tags.original_date, now.tracks[1].name.as_str()), (None, None, "Tamil"));
        let back = edit::apply(&out.undo, &saving, &Progress::default());
        assert!(back.failed.is_empty() && !to.exists(), "{back:?}");
        let now = video::read(&p).unwrap();
        assert_eq!((now.tags.clone(), now.tracks.clone()), (before.1.tags.clone(), before.1.tracks.clone()));
        assert_eq!(packets(&p), before.0);
    }
}

/// Films are often larger than 4 GB, where 32-bit sizes end. The files here
/// are mostly holes, which take no space on Linux.
#[test]
#[cfg(target_os = "linux")]
fn files_over_4_gb() {
    use std::io::{Seek, SeekFrom, Write};
    let dir = tempfile::tempdir().unwrap();
    const BIG: u64 = 5 << 30;
    for name in ["big.mp4", "big.mkv"] {
        let p = dir.path().join(name);
        if !make(&p, &[]) {
            continue;
        }
        let small = std::fs::read(&p).unwrap();
        let mut f = std::fs::File::create(&p).unwrap();
        if name == "big.mp4" {
            // A second, huge `mdat` between the media and the index.
            let moov = small.windows(4).rposition(|w| w == b"moov").unwrap() - 4;
            f.write_all(&small[..moov]).unwrap();
            f.write_all(&[&[0, 0, 0, 1][..], b"mdat", &BIG.to_be_bytes()].concat()).unwrap();
            f.seek(SeekFrom::Current(BIG as i64 - 16)).unwrap();
            f.write_all(&small[moov..]).unwrap();
        } else {
            // A huge last cluster, and the segment's size to match.
            let at = small.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]).unwrap() + 4;
            f.write_all(&small).unwrap();
            f.write_all(&[&[0x1f, 0x43, 0xb6, 0x75][..], &(BIG | 1 << 56).to_be_bytes()].concat()).unwrap();
            let end = small.len() as u64 + 12 + BIG;
            f.set_len(end).unwrap();
            f.seek(SeekFrom::Start(at as u64)).unwrap();
            f.write_all(&((end - at as u64 - 8) | 1 << 56).to_be_bytes()).unwrap();
        }
        drop(f);
        let long = "long ".repeat(20_000);
        let fields = [(Field::Title, text("Big")), (Field::Description, text(long.trim()))];
        video::write(&p, &fields, &[(2, "Tamil".into())], SaveMode::Direct, &dir.path().join("j"), &Progress::default()).unwrap();
        let now = video::read(&p).unwrap();
        assert_eq!((now.tags.title.as_deref(), now.tracks[1].name.as_str()), (Some("Big"), "Tamil"), "{name}");
        assert_eq!(now.tags.description.as_deref(), Some(long.trim()), "{name}");
        assert!(std::fs::metadata(&p).unwrap().len() > BIG);
    }
}

#[test]
fn a_poster_under_any_name_is_the_cover() {
    let dir = tempfile::tempdir().unwrap();
    let (p, a, b) = (dir.path().join("p.mkv"), dir.path().join("poster.png"), dir.path().join("new.png"));
    for (png, color) in [(&a, "red"), (&b, "blue")] {
        let input = format!("color={color}:s=60x90");
        let _ = Command::new("ffmpeg").args(["-loglevel", "error", "-f", "lavfi", "-i", &input, "-frames:v", "1"]).arg(png).status();
    }
    let poster = a.to_string_lossy().into_owned();
    if !a.exists() || !make(&p, &["-attach", &poster, "-metadata:s:t", "mimetype=image/png", "-metadata:s:t", "filename=poster.png"]) {
        return;
    }
    let before = packets(&p);
    assert_eq!(video::cover(&p).unwrap(), Some(std::fs::read(&a).unwrap()));
    let write = |f: Field, v: Value| {
        video::write(&p, &[(f, v)], &[], SaveMode::Direct, dir.path(), &Progress::default()).unwrap();
        assert_eq!(packets(&p), before);
        video::cover(&p).unwrap()
    };
    assert_eq!(write(Field::Title, text("T")), Some(std::fs::read(&a).unwrap()), "kept by other edits");
    let new = Value::Pictures(vec![(b.to_string_lossy().into_owned(), 3)]);
    assert_eq!(write(Field::Cover, new), Some(std::fs::read(&b).unwrap()));
    assert_eq!(write(Field::Cover, Value::Pictures(vec![])), None, "the old poster is gone too");
}

#[test]
fn renaming_takes_the_subtitles_along_and_undo_brings_them_back() {
    let d = tempfile::tempdir().unwrap();
    let old = d.path().join("Old.mkv");
    if !make(&old, &[]) {
        return;
    }
    std::fs::write(d.path().join("Old.en.srt"), "1").unwrap();
    let new = d.path().join("New.mkv");
    let change = Change { path: old.clone(), rename: Some(new.clone()), ..Default::default() };
    let saving = Saving::within(d.path());
    let out = edit::apply(&[change], &saving, &Progress::default());
    assert!(out.failed.is_empty(), "{:?}", out.failed);
    assert!(new.exists() && d.path().join("New.en.srt").exists() && !d.path().join("Old.en.srt").exists());
    let out = edit::apply(&out.undo, &saving, &Progress::default());
    assert!(out.failed.is_empty(), "{:?}", out.failed);
    assert!(old.exists() && d.path().join("Old.en.srt").exists());
}

#[test]
fn renaming_leaves_another_videos_subtitles_alone() {
    let d = tempfile::tempdir().unwrap();
    let at = |n: &str| d.path().join(n);
    for n in ["Movie.mkv", "Movie.Part2.mkv", "Movie.en.srt", "Movie.2.srt", "Movie.Part2.srt", "Movie.Part2.en.srt"] {
        std::fs::write(at(n), "1").unwrap();
    }
    // (Only the name is changed; what is in the file doesn't matter.)
    if !make(&at("Movie.mkv"), &[]) {
        return;
    }
    let _ = std::fs::remove_file(at("Movie.srt"));
    let change = Change { path: at("Movie.mkv"), rename: Some(at("New.mkv")), ..Default::default() };
    let out = edit::apply(&[change], &Saving::within(&at("keep")), &Progress::default());
    assert!(out.failed.is_empty(), "{:?}", out.failed);
    for n in ["New.mkv", "New.en.srt", "New.2.srt", "Movie.Part2.mkv", "Movie.Part2.srt", "Movie.Part2.en.srt"] {
        assert!(at(n).exists(), "{n}");
    }
}

#[test]
fn an_episode_with_a_leading_zero_can_be_saved() {
    let d = tempfile::tempdir().unwrap();
    for name in ["a.mp4", "a.mkv"] {
        let p = d.path().join(name);
        if !make(&p, &[]) {
            return;
        }
        let change = Change { path: p.clone(), fields: vec![(Field::SeriesPart, text("01"))], ..Default::default() };
        let out = edit::apply(&[change], &Saving::within(d.path()), &Progress::default());
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(video::read(&p).unwrap().tags.series_part.unwrap().trim_start_matches('0'), "1");
    }
}

#[test]
fn wrong_track_names_get_the_title() {
    use tagsmith_core::suggest::track_name;
    let dir = tempfile::tempdir().unwrap();
    for ext in ["mkv", "mp4"] {
        let p = dir.path().join(format!("Don.{ext}"));
        let names = ["-metadata:s:a:0", "title=Other.Film.2019.1080p - YTS", "-metadata:s:a:1", "title=Don - English",
            "-metadata:s:s:0", "title=Other Film SDH", "-metadata:s:s:0", "language=eng", "-metadata:s:s:1", "title=Tamil Forced"];
        if !make(&p, &names) {
            return;
        }
        let info = video::read(&p).unwrap();
        let got: Vec<_> = info.tracks[1..].iter().map(|t| track_name("Don", &t.language, &t.name).map(|s| s.0)).collect();
        let want = [Some("Don - Tamil"), None, Some("Don - English SDH"), Some("Don - Tamil Forced")];
        assert_eq!(got, want.map(|w| w.map(String::from)), "{ext}: {:?}", info.tracks);
    }
}
