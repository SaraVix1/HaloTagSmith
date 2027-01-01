//! Files that aren't on the disk, as on Android: every edit must leave the
//! same bytes there as it does on the disk, and a swap that is cut off must
//! never lose a file.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tagsmith_core::edit::{self, Change, Outcome, Saving, FRONT_COVER};
use tagsmith_core::folder::{scan, Progress};
use tagsmith_core::storage::{self, Item, Meta, Storage};
use tagsmith_core::video::{self, SaveMode};
use tagsmith_core::{mend, rename, Field, Value};

/// Long songs aren't copied whole for their tags, and read as on the disk:
/// with a cover larger than the sound looked at, tags behind the sound, and
/// everything damaged in some way.
#[test]
fn long_files_read_as_on_the_disk() {
    let own = tempfile::tempdir().unwrap();
    let disk = tempfile::tempdir().unwrap();
    let there = picked(own.path());
    let picture = own.path().join("c.png");
    let c = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "nullsrc=s=500x500,geq=random(1)*255:128:128", "-frames:v", "1"])
        .arg(&picture)
        .status();
    if !c.is_ok_and(|s| s.success()) {
        return;
    }
    assert!(std::fs::metadata(&picture).unwrap().len() > 150_000);
    let mut n = 0;
    for e in ["mp3", "flac", "m4a", "m4b", "ogg", "opus", "wav", "aiff", "aac"] {
        let p = disk.path().join(format!("good.{e}"));
        let mut c = Command::new("ffmpeg");
        c.args(["-loglevel", "error", "-f", "lavfi", "-i", "anoisesrc=d=60:seed=1", "-b:a", "128k", "-metadata", "title=Old"]);
        if matches!(e, "m4a" | "m4b") {
            c.args(["-c:a", "aac", "-f", "mp4"]);
        }
        if !c.arg(&p).status().is_ok_and(|s| s.success()) {
            continue;
        }
        n += 1;
        let fields = [
            (Field::Title, text("New")),
            (Field::Artists, Value::List(vec!["One".into(), "Two".into()])),
            (Field::Cover, Value::Pictures(vec![(picture.to_str().unwrap().into(), FRONT_COVER)])),
        ];
        let plain = std::fs::read(&p).unwrap();
        let fields = fields.iter().filter(|(f, _)| edit::supports(&p, *f)).cloned().collect();
        let out = run(&[Change { path: p.clone(), fields, ..Default::default() }], &Saving::within(own.path()));
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        let good = std::fs::read(&p).unwrap();
        // An APE tag and an old one at the end.
        let item = [b"\x05\0\0\0\0\0\0\0Album\0".as_slice(), b"Found"].concat();
        let size = (item.len() as u32 + 32).to_le_bytes();
        let ape = [&item, b"APETAGEX\xd0\x07\0\0".as_slice(), &size, b"\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"].concat();
        let mut old = b"TAGOld one".to_vec();
        old.resize(128, 0);
        for (what, d) in [
            ("plain", plain.clone()),
            ("cut", good[..good.len() * 2 / 3].to_vec()),
            ("junk", [b"\0\0\0junk".as_slice(), &good].concat()),
            ("tail", [good.as_slice(), b"junk after the end"].concat()),
            ("ape", [plain.as_slice(), &ape].concat()),
            ("old", [plain.as_slice(), &old].concat()),
            ("both", [good.as_slice(), &ape, &old].concat()),
        ] {
            std::fs::write(disk.path().join(format!("{what}.{e}")), d).unwrap();
        }
    }
    let read = |root: &Path| {
        let all = scan(root, &[], &Progress::default()).unwrap();
        let one = |e: &tagsmith_core::folder::Entry| {
            let name = e.path.file_name().unwrap().to_owned();
            (name, e.tags.clone(), e.error.clone(), e.repairable, edit::cover(&e.path))
        };
        all.iter().map(one).collect::<Vec<_>>()
    };
    for f in std::fs::read_dir(disk.path()).unwrap().flatten() {
        there.put(f.file_name().to_str().unwrap(), &std::fs::read(f.path()).unwrap());
    }
    let (a, b) = (read(disk.path()), read(&there.root));
    assert_eq!(a.len(), n * 8);
    assert!(a.iter().filter(|x| x.1.title.as_deref() == Some("New")).count() >= n * 3);
    for (x, y) in a.iter().zip(&b) {
        assert!(x == y, "{:?}: {:?} {:?} / {:?} {:?}", x.0, x.1, x.2, y.1, y.2);
    }
}

/// AAC files with what looks like a (wrong) frame's start in their sound: the
/// tag library calls them damaged.
#[test]
fn aac_with_sound_like_a_frame_start() {
    let own = tempfile::tempdir().unwrap();
    let disk = tempfile::tempdir().unwrap();
    let there = picked(own.path());
    // 44.1 kHz stereo, 300 bytes each, for 10 s.
    let frame = |n: usize| {
        let mut f = vec![0xff, 0xf1, 0x50, 0x80, (300 >> 3) as u8, ((300 & 7) << 5) as u8 | 0x1f, 0xfc];
        f.resize(300, n as u8 % 200);
        f[100..103].copy_from_slice(&[0xff, 0xf1, 0x3c]);
        f
    };
    let sound: Vec<u8> = (0..431).flat_map(frame).collect();
    let mut old = b"TAGOld one".to_vec();
    old.resize(128, 0);
    let files = [
        ("plain.aac", sound.clone(), sound.len()),
        ("old.aac", [&sound[..], &old].concat(), sound.len()),
        ("cut.aac", sound[..sound.len() - 50].to_vec(), sound.len() - 50),
    ];
    let cover = own.path().join("c.png");
    std::fs::write(&cover, [b"\x89PNG\r\n\x1a\n".as_slice(), &[7; 200_000]].concat()).unwrap();
    for (n, d, _) in &files {
        std::fs::write(disk.path().join(n), d).unwrap();
        assert!(tagsmith_core::edit::length(&there.put(n, d)).is_some_and(|l| (9..=11).contains(&l.as_secs())), "{n}");
    }
    for root in [disk.path(), &there.root] {
        let bytes = |n: &str| match root == there.root {
            true => there.get(&root.join(n)),
            false => std::fs::read(root.join(n)).unwrap(),
        };
        let all = |title: Option<&str>| {
            let found = scan(root, &[], &Progress::default()).unwrap();
            assert_eq!(found.len(), files.len());
            for e in found {
                assert!(e.error.is_none(), "{:?}: {:?}", e.path, e.error);
                let first = if e.path.ends_with("old.aac") { Some("Old one") } else { None };
                assert_eq!(e.tags.title.as_deref(), title.or(first), "{:?}", e.path);
                // (An old tag, which has no room for one, gets a new one beside it.)
                assert_eq!(edit::cover(&e.path).is_some(), title.is_some(), "{:?}", e.path);
            }
        };
        all(None);
        let fields = vec![(Field::Title, text("New")), (Field::Cover, Value::Pictures(vec![(cover.to_str().unwrap().into(), FRONT_COVER)]))];
        let changes = files.each_ref().map(|(n, ..)| Change { path: root.join(n), fields: fields.clone(), ..Default::default() });
        let out = run(&changes, &Saving::within(own.path()));
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        all(Some("New"));
        let same = || {
            for (n, d, len) in &files {
                let now = bytes(n);
                let at = now.windows(300).position(|w| w == &d[..300]).unwrap();
                assert!(now[at..at + len] == d[..*len], "{n}: the sound changed");
                assert!(now.len() - at - len <= 128, "{n}: more behind the sound");
            }
        };
        same();
        let back = run(&out.undo, &Saving::within(own.path()));
        assert!(back.failed.is_empty(), "{:?}", back.failed);
        all(None);
        same();
    }
    for (n, ..) in &files {
        assert!(there.get(&there.root.join(n)) == std::fs::read(disk.path().join(n)).unwrap(), "{n}");
    }
    assert_eq!((there.all().len(), left(disk.path())), (files.len(), files.len()), "nothing left behind");
}

/// Stands in for a folder picked on Android: the paths exist nowhere (the data
/// is in numbered files), and a swap takes two steps.
struct Picked {
    root: PathBuf,
    data: tempfile::TempDir,
    names: Mutex<BTreeMap<PathBuf, PathBuf>>,
    next: AtomicUsize,
    /// Swaps stop after the old file is gone, and nothing can be renamed: the
    /// app was killed there.
    killed: Mutex<bool>,
    readonly: Mutex<bool>,
}

impl Picked {
    fn real(&self, p: &Path) -> Result<PathBuf> {
        self.names.lock().unwrap().get(p).cloned().ok_or(ErrorKind::NotFound.into())
    }

    fn put(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.root.join(name);
        let real = self.data.path().join(self.next.fetch_add(1, Ordering::Relaxed).to_string());
        std::fs::write(&real, data).unwrap();
        self.names.lock().unwrap().insert(p.clone(), real);
        p
    }

    fn get(&self, p: &Path) -> Vec<u8> {
        std::fs::read(self.real(p).unwrap()).unwrap()
    }

    fn all(&self) -> Vec<String> {
        let names = self.names.lock().unwrap();
        names.keys().map(|p| p.strip_prefix(&self.root).unwrap().to_str().unwrap().to_string()).collect()
    }
}

impl Storage for Picked {
    fn list(&self, folder: &Path) -> Result<Vec<Item>> {
        let mut out: BTreeMap<PathBuf, Item> = BTreeMap::new();
        for p in self.names.lock().unwrap().keys() {
            let Ok(rest) = p.strip_prefix(folder) else { continue };
            let path = folder.join(rest.components().next().unwrap());
            out.insert(path.clone(), Item { folder: path != *p, path, meta: None });
        }
        Ok(out.into_values().collect())
    }

    fn meta(&self, path: &Path) -> Result<Meta> {
        let m = std::fs::metadata(self.real(path)?)?;
        Ok(Meta { readonly: *self.readonly.lock().unwrap(), ..Meta::from(m) })
    }

    fn open(&self, path: &Path, write: bool) -> Result<File> {
        File::options().read(true).write(write).open(self.real(path)?)
    }

    fn create(&self, folder: &Path, prefix: &str) -> Result<(PathBuf, File)> {
        let n = self.next.load(Ordering::Relaxed);
        let p = folder.join(format!("{prefix}{n}"));
        self.put(p.strip_prefix(&self.root).unwrap().to_str().unwrap(), b"");
        let f = self.open(&p, true)?;
        Ok((p, f))
    }

    fn swap_in(&self, new: &Path, old: &Path) -> Result<()> {
        self.remove(old)?;
        self.rename(new, old)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        if *self.killed.lock().unwrap() {
            return Err(Error::other("killed"));
        }
        let mut names = self.names.lock().unwrap();
        assert!(!names.contains_key(to), "renamed onto {to:?}");
        let real = names.remove(from).ok_or(ErrorKind::NotFound)?;
        names.insert(to.to_path_buf(), real);
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<()> {
        let real = self.names.lock().unwrap().remove(path).ok_or(ErrorKind::NotFound)?;
        std::fs::remove_file(real)
    }

    fn free_space(&self, _: &Path) -> Result<u64> {
        Err(ErrorKind::Unsupported.into())
    }
}

/// Mounted under a folder of its own; the notes are kept in `own`.
fn picked(own: &Path) -> Arc<Picked> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let root = PathBuf::from(format!("/no-such-folder/picked-{}", N.fetch_add(1, Ordering::Relaxed)));
    let p = Picked {
        root,
        data: tempfile::tempdir().unwrap(),
        names: Default::default(),
        next: AtomicUsize::new(0),
        killed: Mutex::new(false),
        readonly: Mutex::new(false),
    };
    let p = Arc::new(p);
    storage::mount(&p.root, p.clone(), &own.join("swaps"));
    p
}

fn text(s: &str) -> Value {
    Value::Text(Some(s.into()))
}

fn made(dir: &Path, name: &str) -> Option<Vec<u8>> {
    let p = dir.join(name);
    let video = matches!(p.extension()?.to_str()?, "mkv" | "mp4" | "mov" | "webm");
    let mut c = Command::new("ffmpeg");
    c.args(["-loglevel", "error", "-y"]);
    if video {
        c.args(["-f", "lavfi", "-i", "testsrc=d=1:s=64x48:r=5"]);
    }
    c.args(["-f", "lavfi", "-i", "sine=d=1"]);
    if name.ends_with(".m4b") {
        c.args(["-c:a", "aac", "-f", "mp4"]);
    }
    c.args(["-metadata", "title=Old"]).arg(&p);
    c.status().is_ok_and(|s| s.success()).then(|| std::fs::read(&p).unwrap())
}

fn run(changes: &[Change], saving: &Saving) -> Outcome {
    edit::apply(changes, saving, &Progress::default())
}

/// The same edits on the disk and in the picked folder: same result, same
/// bytes, and undo works in both.
#[test]
fn the_same_bytes_as_on_the_disk() {
    let own = tempfile::tempdir().unwrap();
    let make = tempfile::tempdir().unwrap();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for e in ["mp3", "flac", "m4a", "m4b", "ogg", "opus", "wav", "aiff", "mkv", "webm", "mp4", "mov"] {
        let Some(good) = made(make.path(), &format!("good.{e}")) else {
            eprintln!("ffmpeg can't make {e}: skipped");
            continue;
        };
        files.push((format!("cut.{e}"), good[..good.len() / 2].to_vec()));
        files.push((format!("junk.{e}"), [b"\0\0\0junk".as_slice(), &good].concat()));
        files.push((format!("tail.{e}"), [good.as_slice(), b"junk after the end"].concat()));
        files.push((format!("empty.{e}"), Vec::new()));
        files.push((format!("good.{e}"), good));
    }
    if let Some((_, good)) = files.iter().find(|(n, _)| n == "good.mp3").cloned() {
        // A date the library refuses, in a tag that must grow for the repair.
        let mut dated = b"ID3\x04\0\0\0\0\0\x15TDRC\0\0\0\x0b\0\0\x032024-10-2\0".to_vec();
        dated.truncate(10 + 0x15);
        dated.extend(&good);
        files.push(("dated.mp3".into(), dated));
    }
    let cover = own.path().join("c.png");
    std::fs::write(&cover, b"\x89PNG\r\n\x1a\ncover").unwrap();

    for mode in [SaveMode::Copy, SaveMode::Direct] {
        let disk = tempfile::tempdir().unwrap();
        let there = picked(&own.path().join(format!("{mode:?}")));
        for (n, d) in &files {
            std::fs::write(disk.path().join(n), d).unwrap();
            there.put(n, d);
        }
        let results = [disk.path().to_path_buf(), there.root.clone()].map(|root| {
            let saving = Saving { video: mode, ..Saving::within(&own.path().join("saving")) };
            let short = |p: &Path| p.strip_prefix(&root).unwrap().to_path_buf();
            let seen = |what: &str| {
                let all = scan(&root, &[], &Progress::default()).unwrap();
                let one = |e: &tagsmith_core::folder::Entry| {
                    format!("{what} {:?} {:?} {:?} {:?} {:?}", short(&e.path), e.tags, e.error, edit::length(&e.path), edit::cover(&e.path))
                };
                all.iter().map(one).collect::<Vec<_>>()
            };
            let mut log = seen("before");
            let fields = [
                (Field::Title, text("New")),
                (Field::Album, text("A much longer album name than was there before")),
                (Field::Cover, Value::Pictures(vec![(cover.to_str().unwrap().into(), FRONT_COVER)])),
            ];
            let changes: Vec<Change> = files
                .iter()
                .map(|(n, _)| {
                    let fields = fields.iter().filter(|(f, _)| edit::supports(Path::new(n), *f)).cloned().collect();
                    Change { path: root.join(n), fields, ..Default::default() }
                })
                .collect();
            let out = run(&changes, &saving);
            log.extend(out.failed.iter().map(|(p, e)| format!("failed {:?} {e}", short(p))));
            log.extend(seen("saved"));
            let bytes = |n: &str| match root == there.root {
                true => there.get(&root.join(n)),
                false => std::fs::read(root.join(n)).unwrap(),
            };
            let saved: Vec<_> = files.iter().map(|(n, _)| (n.clone(), bytes(n))).collect();
            let back = run(&out.undo, &saving);
            assert!(back.failed.is_empty(), "{:?}", back.failed);
            log.extend(seen("undone"));
            let undone: Vec<_> = files.iter().map(|(n, _)| (n.clone(), bytes(n))).collect();
            assert!(files.is_empty() || out.undo.len() >= 10, "{log:#?}");
            (log, saved, undone)
        });
        let [a, b] = results;
        for (x, y) in a.0.iter().zip(&b.0) {
            assert_eq!(x, y, "{mode:?}");
        }
        assert_eq!(a.0.len(), b.0.len());
        for (x, y) in a.1.iter().chain(&a.2).zip(b.1.iter().chain(&b.2)) {
            assert!(x == y, "{mode:?}: {} differs", x.0);
        }
        // Nothing left behind.
        assert_eq!(there.all().len(), files.len(), "{:?}", there.all());
        assert_eq!(std::fs::read_dir(disk.path()).unwrap().count(), files.len());
        assert_eq!(left(&own.path().join(format!("{mode:?}/swaps"))), 0);
        storage::unmount(&there.root);
    }
}

fn left(dir: &Path) -> usize {
    std::fs::read_dir(dir).into_iter().flatten().count()
}

#[test]
fn finding_and_renaming() {
    let own = tempfile::tempdir().unwrap();
    let make = tempfile::tempdir().unwrap();
    let there = picked(own.path());
    for n in ["Film.en.srt", "Film.Part2.mkv", "Film.Part2.srt", ".hidden/z.mp3", "b/.z.mp3", "b/note.txt"] {
        there.put(n, n.as_bytes());
    }
    let (Some(film), Some(song)) = (made(make.path(), "f.mkv"), made(make.path(), "s.mp3")) else { return };
    there.put("Film.mkv", &film);
    there.put("b/x.mp3", &song);
    let other = [song.as_slice(), &[0; 10]].concat();
    there.put("b/y.mp3", &other);
    let found = scan(&there.root, &[], &Progress::default()).unwrap();
    let names: Vec<_> = found.iter().map(|e| e.path.strip_prefix(&there.root).unwrap().to_str().unwrap()).collect();
    assert_eq!(names, ["Film.Part2.mkv", "Film.mkv", "b/x.mp3", "b/y.mp3"]);

    let (film, x, y) = (there.root.join("Film.mkv"), there.root.join("b/x.mp3"), there.root.join("b/y.mp3"));
    assert!(rename::to(&x, "y").is_err(), "taken");
    let to = |from: &Path, to: &Path| Change { path: from.into(), rename: Some(to.into()), ..Default::default() };
    let out = run(&[to(&film, &rename::to(&film, "Movie").unwrap()), to(&x, &y), to(&y, &x)], &Saving::within(own.path()));
    assert!(out.failed.is_empty(), "{:?}", out.failed);
    assert!(there.get(&x) == other && there.get(&y) == song, "swapped names");
    assert_eq!(there.get(&there.root.join("Movie.en.srt")), b"Film.en.srt");
    assert!(there.real(&film).is_err() && there.real(&there.root.join("Film.Part2.srt")).is_ok());

    let back = run(&out.undo, &Saving::within(own.path()));
    assert!(back.failed.is_empty(), "{:?}", back.failed);
    assert!(there.get(&x) == song && there.get(&y) == other);
    assert!(there.real(&film).is_ok() && there.real(&there.root.join("Film.en.srt")).is_ok());
}

/// Killed between the two steps of a swap: the file is there again at the next
/// start, and the clean-up of cut-off saves doesn't delete it.
#[test]
fn a_swap_that_is_cut_off_is_finished() {
    let own = tempfile::tempdir().unwrap();
    let make = tempfile::tempdir().unwrap();
    for name in ["a.mp3", "a.mkv"] {
        let Some(good) = made(make.path(), name) else { continue };
        let there = picked(own.path());
        let saving = Saving::within(own.path());
        let p = there.put(name, &good);
        *there.killed.lock().unwrap() = true;
        let c = Change { path: p.clone(), fields: vec![(Field::Title, text("New"))], ..Default::default() };
        let out = run(std::slice::from_ref(&c), &saving);
        assert_eq!(out.failed.len(), 1);
        assert_eq!(there.all().len(), 1, "the only copy is kept");
        assert!(there.real(&p).is_err());

        // Still out of reach: nothing may be thrown away.
        storage::mount(&there.root, there.clone(), &own.path().join("swaps"));
        // As if the app had been killed: the note about the copy is there too.
        let copy = there.root.join(&there.all()[0]);
        std::fs::create_dir_all(&saving.journals).unwrap();
        std::fs::write(saving.journals.join("x.copy"), copy.to_str().unwrap()).unwrap();
        video::recover(&saving.journals);
        assert_eq!(there.all().len(), 1);

        *there.killed.lock().unwrap() = false;
        storage::mount(&there.root, there.clone(), &own.path().join("swaps"));
        video::recover(&saving.journals);
        assert_eq!(there.all(), [name]);
        let e = &scan(&there.root, &[], &Progress::default()).unwrap()[0];
        assert_eq!((e.tags.title.as_deref(), &e.error), (Some("New"), &None));
        assert_eq!(left(&own.path().join("swaps")), 0);
        storage::unmount(&there.root);
    }
}

/// "Encountered an invalid timestamp": a date of letters made the whole file
/// "Damaged". Also where only a part of the file is read (Android).
#[test]
fn damaged_tags_are_shown_and_saved() {
    let own = tempfile::tempdir().unwrap();
    let disk = tempfile::tempdir().unwrap();
    let there = picked(own.path());
    let frame = |id: &str, body: &str| [id.as_bytes(), &(body.len() as u32 + 1).to_be_bytes(), &[0, 0, 0], body.as_bytes()].concat();
    let sound: Vec<u8> = (0..2000u32).flat_map(|i| [vec![0xff, 0xfb, 0x90, 0x64], vec![i as u8 % 200; 413]].concat()).collect();
    let song = |flags: u8, date: &str| {
        let mut tag = [frame("TIT2", "Radhai"), frame("TYER", date), frame("TALB", "Album"), frame("TPE1", "Singer")].concat();
        tag.resize(120, 0);
        [&b"ID3\x03\0"[..], &[flags, 0, 0, 0, 120], &tag, &sound].concat()
    };
    let files = [("letters.mp3", song(0, "abcd"), None), ("unsync.mp3", song(0x80, "www."), None), ("words.mp3", song(0, "May 1988"), Some(1988))];
    for (n, d, _) in &files {
        std::fs::write(disk.path().join(n), d).unwrap();
        there.put(n, d);
    }
    for root in [disk.path(), &there.root] {
        let shown = |title: &str| {
            for e in scan(root, &[], &Progress::default()).unwrap() {
                let (_, _, year) = files.iter().find(|(n, ..)| e.path.ends_with(n)).unwrap();
                assert!(e.error.is_none(), "{:?}: {:?}", e.path, e.error);
                assert_eq!((e.tags.title.as_deref(), e.tags.album.as_deref(), e.tags.year), (Some(title), Some("Album"), *year), "{:?}", e.path);
                assert_eq!(e.tags.artists, ["Singer"]);
            }
        };
        shown("Radhai");
        let changes = files.each_ref().map(|(n, ..)| Change { path: root.join(n), fields: vec![(Field::Title, text("New"))], ..Default::default() });
        let out = run(&changes, &Saving::within(own.path()));
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        shown("New");
        for (n, ..) in &files {
            let now = if root == there.root { there.get(&root.join(n)) } else { std::fs::read(root.join(n)).unwrap() };
            assert!(now.ends_with(&sound), "{n}: the sound changed");
        }
        assert!(run(&out.undo, &Saving::within(own.path())).failed.is_empty());
        shown("Radhai");
    }
    storage::unmount(&there.root);
}

#[test]
fn read_only_files_and_repair() {
    let own = tempfile::tempdir().unwrap();
    let make = tempfile::tempdir().unwrap();
    let Some(good) = made(make.path(), "a.flac") else { return };
    let there = picked(own.path());
    let p = there.put("a.flac", &[b"junk".as_slice(), &good].concat());
    assert!(mend::problem(&p).is_some());
    mend::repair(&p).unwrap();
    assert!(there.get(&p) == good && there.all().len() == 1);

    *there.readonly.lock().unwrap() = true;
    let c = Change { path: p.clone(), fields: vec![(Field::Title, text("New"))], ..Default::default() };
    let out = run(&[c], &Saving::within(own.path()));
    assert_eq!(out.failed[0].1, "The file is read-only.");
    assert!(there.get(&p) == good);
}
