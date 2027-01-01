//! What the Android app does, through the same calls: a folder reached only by
//! file descriptors, opened, edited, saved and undone.
#![cfg(unix)]

use std::fs::File;
use std::os::fd::IntoRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use tagsmith_ffi::*;

/// Kotlin's part: made-up paths below `under` for the files in `real`.
struct Picked {
    under: String,
    real: PathBuf,
    next: AtomicU32,
}

type Got<T> = Result<T, AccessError>;

fn err(e: std::io::Error) -> AccessError {
    match e.kind() {
        std::io::ErrorKind::NotFound => AccessError::NotFound,
        _ => AccessError::Other { why: e.to_string() },
    }
}

impl Picked {
    fn at(&self, p: &str) -> PathBuf {
        let rest = p.strip_prefix(&self.under).unwrap_or_else(|| panic!("{p} isn't in the folder"));
        self.real.join(rest.trim_start_matches('/'))
    }
}

fn info(m: std::fs::Metadata) -> FileInfo {
    let since = m.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap();
    FileInfo { size: m.len(), modified: Some(since.as_millis() as i64), read_only: m.permissions().readonly() }
}

impl FolderAccess for Picked {
    fn list(&self, folder: String) -> Got<Vec<FolderItem>> {
        let all = std::fs::read_dir(self.at(&folder)).map_err(err)?.map(|e| e.unwrap());
        let one = |e: std::fs::DirEntry| {
            let m = e.metadata().unwrap();
            FolderItem { name: e.file_name().into_string().unwrap(), is_folder: m.is_dir(), info: m.is_file().then(|| info(m)) }
        };
        Ok(all.map(one).collect())
    }

    fn info(&self, path: String) -> Got<FileInfo> {
        std::fs::metadata(self.at(&path)).map(info).map_err(err)
    }

    fn open(&self, path: String, write: bool) -> Got<i32> {
        File::options().read(true).write(write).open(self.at(&path)).map(IntoRawFd::into_raw_fd).map_err(err)
    }

    fn create(&self, folder: String, prefix: String) -> Got<NewFile> {
        let name = format!("{prefix}{}", self.next.fetch_add(1, Ordering::Relaxed));
        let f = File::options().read(true).write(true).create_new(true).open(self.at(&folder).join(&name)).map_err(err)?;
        Ok(NewFile { name, fd: f.into_raw_fd() })
    }

    fn swap_in(&self, new: String, old: String) -> Got<()> {
        std::fs::remove_file(self.at(&old)).map_err(err)?;
        self.rename(new, old)
    }

    fn rename(&self, from: String, to: String) -> Got<()> {
        assert!(!self.at(&to).exists(), "renamed onto {to}");
        std::fs::rename(self.at(&from), self.at(&to)).map_err(err)
    }

    fn remove(&self, path: String) -> Got<()> {
        std::fs::remove_file(self.at(&path)).map_err(err)
    }

    fn free_space(&self, _: String) -> Got<u64> {
        Err(AccessError::Unsupported)
    }
}

/// The separators in use are shared by the whole program, and the tests run at
/// the same time: one that changes them runs alone.
static SEPARATORS: RwLock<()> = RwLock::new(());

/// One cache for all tests: there is one for the whole app. Prepared only
/// once, as there: that empties it, and another test may be reading from it.
fn cache() -> String {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let prepared = || {
        let cache = std::env::temp_dir().join("tagsmith-ffi-tests").to_str().unwrap().to_string();
        prepare(AppFolders { files: cache.clone(), cache: cache.clone() });
        cache
    };
    CACHE.get_or_init(prepared).clone()
}

/// Kept until the test is over.
enum Turn {
    Shared { _lock: RwLockReadGuard<'static, ()> },
    Alone { _lock: RwLockWriteGuard<'static, ()> },
}

struct Phone {
    under: String,
    music: tempfile::TempDir,
    own: tempfile::TempDir,
    _turn: Turn,
}

impl Phone {
    fn new(under: &str) -> Phone {
        Phone::taking(under, Turn::Shared { _lock: SEPARATORS.read().unwrap_or_else(|e| e.into_inner()) })
    }

    fn alone(under: &str) -> Phone {
        Phone::taking(under, Turn::Alone { _lock: SEPARATORS.write().unwrap_or_else(|e| e.into_inner()) })
    }

    fn taking(under: &str, turn: Turn) -> Phone {
        let dir = || tempfile::tempdir().unwrap();
        Phone { under: under.into(), music: dir(), own: dir(), _turn: turn }
    }

    /// The app starts.
    fn start(&self) -> Arc<Session> {
        let own = |n: &str| self.own.path().join(n).to_str().unwrap().to_string();
        let folders = AppFolders { files: own("files"), cache: cache() };
        let s = Session::new(folders);
        let real = self.music.path().to_path_buf();
        s.mount(self.under.clone(), Arc::new(Picked { under: self.under.clone(), real, next: AtomicU32::new(0) }));
        assert!(s.recover().is_empty());
        s
    }

    fn bytes(&self) -> Vec<(String, Vec<u8>)> {
        let all = std::fs::read_dir(self.music.path()).unwrap().map(|e| e.unwrap());
        let mut all: Vec<_> = all.map(|e| (e.file_name().into_string().unwrap(), std::fs::read(e.path()).unwrap())).collect();
        all.sort();
        all
    }

    fn make(&self, name: &str, tags: &[&str]) {
        make(&self.music.path().join(name), tags);
    }
}

fn make(to: &Path, tags: &[&str]) {
    let mut c = Command::new("ffmpeg");
    c.args(["-loglevel", "error", "-y"]);
    if to.extension().is_some_and(|e| e == "mkv") {
        c.args(["-f", "lavfi", "-i", "testsrc=d=1:s=64x48:r=5"]);
    }
    c.args(["-f", "lavfi", "-i", "sine=d=1"]);
    if to.extension().is_some_and(|e| e == "m4b") {
        c.args(["-c:a", "aac", "-f", "mp4"]);
    }
    for t in tags {
        c.args([if t.contains("s:a") { "-metadata:s:a:0" } else { "-metadata" }, t.trim_start_matches("s:a ")]);
    }
    assert!(c.arg(to).status().expect("ffmpeg is needed").success());
}

fn value(s: &Session, key: &str) -> FormField {
    let f = s.form();
    f.main.into_iter().chain(f.more).find(|f| f.field.key == key).unwrap()
}

fn saved(r: Result<Saved, Trouble>) -> String {
    let r = r.unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    r.note
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("c.png");
    let from = format!("testsrc=s={w}x{h}");
    let ok = Command::new("ffmpeg").args(["-loglevel", "error", "-f", "lavfi", "-i", &from, "-frames:v", "1"]).arg(&to).status();
    assert!(ok.unwrap().success());
    std::fs::read(to).unwrap()
}

#[test]
fn music_from_opening_to_undo() {
    let phone = Phone::new("/picked/music");
    for (n, title) in [("1.mp3", "One"), ("2.flac", "Two"), ("3.m4a", "Three")] {
        phone.make(n, &[&format!("title={title}"), "artist=Mira Layne", "album=Low Tide"]);
    }
    phone.make("other.mp3", &["title=Other", "artist=Mira Lane"]);
    std::fs::write(phone.music.path().join("broken.mp3"), b"no sound").unwrap();
    let before = phone.bytes();
    let s = phone.start();
    s.open(phone.under.clone(), None).unwrap();

    // The order asked for on the phone's form.
    let main: Vec<String> = s.form().main.into_iter().map(|f| f.field.key).collect();
    assert_eq!(main, ["Title", "Artists", "Album", "AlbumArtists", "Year", "Genres", "Composers"]);
    let more: Vec<String> = s.form().more.into_iter().map(|f| f.field.key).collect();
    assert!(more.contains(&"Track".to_string()) && !main.iter().any(|m| more.contains(m)), "{more:?}");

    let o = s.overview();
    assert_eq!((o.file_type, o.music, o.shown, o.unsaved), (FileType::Music, 5, 5, false));
    let files = s.files();
    let broken = files.iter().find(|f| f.file_name == "broken.mp3").unwrap();
    assert!(broken.problem.is_some());

    // Filter by artist (what the names start with), select, look at the form.
    assert_eq!((s.names().field.key.as_str(), s.filter_fields()[0].key.as_str()), ("Artists", "Artists"));
    s.tick_name("Mira Layne".into(), false).unwrap();
    assert_eq!(s.files().len(), 3);
    s.select_all().unwrap();
    assert_eq!(s.overview().selected, 3);
    assert!(value(&s, "Title").differs && value(&s, "Title").per_file);
    assert_eq!(value(&s, "Album").text, "Low Tide");

    // Edit; what would lose the edits is refused.
    s.type_field("Year".into(), "2021".into()).unwrap();
    s.type_field("AlbumArtists".into(), "Mira Layne".into()).unwrap();
    assert!(s.overview().unsaved && value(&s, "Year").edited);
    assert_eq!(s.select_none(), Err(Trouble::Unsaved));
    assert_eq!(s.set_type(FileType::Video), Err(Trouble::Unsaved));
    assert_eq!(s.search("x".into()), Err(Trouble::Unsaved));
    assert_eq!(s.open(phone.under.clone(), None), Err(Trouble::Unsaved));
    s.number_in_order();
    let second = s.titles()[1].clone();
    s.type_title(second.path, "Second".into());
    s.set_cover(png(900, 600)).unwrap();
    let crop = s.crop_start().unwrap();
    assert_eq!((crop.width, crop.height, crop.shape), (900, 600, CropShape::Square));
    assert_eq!(crop.shown.len() as u32, crop.shown_width * crop.shown_height * 4);
    let moved = s.crop_drag(0, 0, crop.area, -5000.0, 0.0).unwrap();
    assert_eq!((moved.x, moved.width, moved.height), (0.0, 600.0, 600.0));
    s.crop_apply().unwrap();
    assert!(s.cover().is_new);

    assert_eq!(s.save_count(), 3);
    saved(s.save());
    let o = s.overview();
    assert_eq!((o.unsaved, o.selected), (false, 3));
    assert!(o.undo.is_some());
    assert_eq!((value(&s, "Year").text, value(&s, "AlbumArtists").text), ("2021".into(), "Mira Layne".into()));
    let titles: Vec<_> = s.titles().into_iter().map(|t| (t.title, t.number)).collect();
    assert_eq!(titles, [("One", "1"), ("Second", "2"), ("Three", "3")].map(|(t, n)| (t.to_string(), n.to_string())));
    let cover = s.cover();
    assert!(cover.picture.is_some() && !cover.is_new && !cover.differs);

    // Rename a name in every file that has it.
    s.type_rename("Mira Layne Trio".into());
    assert_eq!(s.names().rename_files, 3);
    saved(s.rename_names());
    s.drop_filter("Artists".into()).unwrap();
    assert!(s.names().names.iter().any(|n| n.name == "Mira Layne Trio" && n.files == 3));

    // Android closed the app: undo is still there, back to the first byte's
    // tags.
    drop(s);
    let s = phone.start();
    s.open(phone.under.clone(), Some(FileType::Music)).unwrap();
    saved(s.undo());
    saved(s.undo());
    assert!(s.undo().is_err() && s.overview().undo.is_none());
    s.search("Low Tide".into()).unwrap();
    s.select_all().unwrap();
    let titles: Vec<_> = s.titles().into_iter().map(|t| (t.title, t.number)).collect();
    assert_eq!(titles, ["One", "Two", "Three"].map(|t| (t.to_string(), String::new())));
    assert_eq!((value(&s, "Year").text, value(&s, "Artists").text), (String::new(), "Mira Layne".into()));
    assert!(s.cover().picture.is_none());
    // Files not edited are untouched, and nothing is left behind.
    let after = phone.bytes();
    assert_eq!(after.iter().map(|f| &f.0).collect::<Vec<_>>(), before.iter().map(|f| &f.0).collect::<Vec<_>>());
    for (a, b) in after.iter().zip(&before).filter(|(a, _)| a.0 == "other.mp3" || a.0 == "broken.mp3") {
        assert!(a == b, "{} changed", a.0);
    }
    assert_eq!(s.recent_folders(FileType::Music), std::slice::from_ref(&phone.under));
}

#[test]
fn books_and_videos() {
    let phone = Phone::new("/picked/both");
    for n in ["a.m4b", "b.m4b"] {
        phone.make(n, &["title=Old", "album=The Long Walk"]);
    }
    phone.make("Film.mkv", &["title=Film", "s:a title=Film stereo", "s:a language=tam"]);
    let s = phone.start();
    s.open(phone.under.clone(), Some(FileType::Audiobooks)).unwrap();
    assert_eq!((s.overview().audiobooks, s.overview().videos), (2, 1));

    let v = s.rename_files_start().unwrap();
    assert_eq!(v.rows.len(), 2);
    assert!(!v.pattern.is_empty(), "{v:?}");
    for (n, row) in v.rows.iter().enumerate() {
        if row.number.is_empty() {
            s.rename_files_number(n as u32, (n + 1).to_string());
        }
    }
    let v = s.rename_files_view().unwrap();
    assert!(v.ready, "{v:?}");
    let new: Vec<String> = v.rows.iter().map(|r| r.new_name.clone()).collect();
    saved(s.rename_files());
    let mut now: Vec<String> = s.files().into_iter().map(|f| f.file_name).collect();
    now.sort();
    assert_eq!(now, new);
    saved(s.undo());
    assert_eq!(phone.bytes().iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["Film.mkv", "a.m4b", "b.m4b"]);

    s.set_type(FileType::Video).unwrap();
    s.select_only(s.files()[0].path.clone()).unwrap();
    let t = s.tracks();
    assert_eq!((t.len(), t[0].label.as_str(), t[1].label.as_str(), t[1].name.as_str(), t[1].edited), (2, "Video", "Audio 1", "Film stereo", false));
    // The picture's own name.
    s.type_track(t[0].id, "The picture".into());
    s.save().unwrap();
    assert_eq!((s.tracks()[0].name.as_str(), s.tracks()[1].name.as_str()), ("The picture", "Film stereo"));
    // For both ways of saving; the track's name follows the title.
    for direct in [true, false] {
        assert_eq!(s.options().video_direct, direct);
        s.type_field("Title".into(), "New film".into()).unwrap();
        s.follow_title(true);
        assert_eq!((s.tracks()[1].name.as_str(), s.tracks()[1].edited), ("New film stereo", true));
        saved(s.save());
        assert_eq!((value(&s, "Title").text.as_str(), s.tracks()[1].name.as_str()), ("New film", "New film stereo"));
        saved(s.undo());
        assert_eq!((value(&s, "Title").text.as_str(), s.tracks()[1].name.as_str()), ("Film", "Film stereo"));
        s.set_options(Options { video_direct: false, ..s.options() });
    }
    s.type_file_name("Renamed".into());
    saved(s.save());
    assert_eq!(s.files()[0].file_name, "Renamed.mkv");
    assert_eq!(s.overview().selected, 1);

    // Kept for the next start.
    assert!(!phone.start().options().video_direct);
}

#[test]
fn known_names_and_hints() {
    let phone = Phone::new("/picked/names");
    phone.make("1.mp3", &["title=One", "artist=Mira Layne"]);
    let s = phone.start();
    s.open(phone.under.clone(), None).unwrap();
    assert_eq!(s.name_hints("Artists".into(), "mir".into()), ["Mira Layne"]);
    let taken = s.take_hint("Artists".into(), "Ann; mir".into(), "Mira Layne".into());
    assert!(taken.starts_with("Ann; Mira Layne"), "{taken}");
    assert_eq!(s.names_to_check(), 1);
    // Known at the next start, before any folder is open.
    let s = phone.start();
    let all = s.known_names(FileType::Music, "Artists".into()).unwrap();
    assert_eq!((all.len(), all[0].name.as_str(), all[0].state), (1, "Mira Layne", NameState::New));
    s.forget_name(FileType::Music, "Artists".into(), "Mira Layne".into()).unwrap();
    assert!(s.known_names(FileType::Music, "Artists".into()).unwrap().is_empty());
    assert!(s.known_names(FileType::Music, "Nonsense".into()).is_err());
    assert!(s.save().is_ok_and(|r| r.note == "Nothing to save."));
}

#[test]
fn columns_and_cropping() {
    let phone = Phone::new("/picked/table");
    phone.make("b.mp3", &["title=One", "artist=Mira Layne", "date=1999"]);
    phone.make("a.mp3", &["title=Two"]);
    let s = phone.start();
    s.open(phone.under.clone(), Some(FileType::Music)).unwrap();
    let columns = s.columns();
    let files = s.files();
    assert!(files.iter().all(|f| f.cells.len() == columns.len()));
    let at = |key: &str| columns.iter().position(|c| c.field_key == key).unwrap();
    assert_eq!((files[1].cells[at("Artists")].as_str(), files[1].cells[at("Year")].as_str()), ("Mira Layne", "1999"));
    s.sort_by("Title".into()).unwrap();
    assert_eq!(s.files()[0].file_name, "b.mp3");
    s.sort_by_name();
    assert_eq!(s.files()[0].file_name, "a.mp3");
    // Widths are kept; one too few, or none, is no table.
    let mut widths: Vec<f32> = columns.iter().map(|c| c.width).collect();
    widths[1] += 1.5;
    s.set_columns(widths.clone());
    let shown = |s: &Session| s.columns().iter().map(|c| c.width).collect::<Vec<_>>();
    assert_eq!(shown(&s), widths);
    s.set_columns(widths[1..].to_vec());
    assert_eq!(shown(&s)[1], columns[1].width);
    s.select_only(files[0].path.clone()).unwrap();
    s.set_cover(png(600, 400)).unwrap();
    let c = s.crop_start().unwrap();
    assert_eq!((c.area.width, c.area.height), (400.0, 400.0));
    let whole = s.crop_whole().unwrap();
    assert_eq!((whole.x, whole.y, whole.width, whole.height), (0.0, 0.0, 600.0, 400.0));
}

#[test]
fn separators_and_real_folder_names() {
    let phone = Phone::alone("/picked/7");
    phone.make("1.mp3", &["title=One", "artist=Ann and Bob"]);
    let s = phone.start();
    s.call_folder(phone.under.clone(), "TV/Some Show/Season 1".into());
    s.open(phone.under.clone(), None).unwrap();
    let on = |s: &Session| s.options().splits.into_iter().filter(|x| x.on).map(|x| x.text).collect::<Vec<_>>().join(" ");
    assert_eq!(on(&s), "; , | & :");
    s.set_split("and".into(), true).unwrap();
    s.set_split("x".into(), true).unwrap();
    assert!(s.set_split(" ".into(), true).is_err());
    assert_eq!(on(&s), "; , | & : and x");
    let mut o = s.options();
    o.name_separator = o.joiners.last().unwrap().text.clone();
    s.set_options(o);
    assert_eq!(s.options().name_separator, " x ");
    // Only videos have suggestions.
    assert_eq!(s.form().suggested, None);
    // Kept, and gone with the user's own separator.
    let s = phone.start();
    assert_eq!((on(&s).as_str(), s.options().name_separator.as_str()), ("; , | & : and x", " x "));
    s.set_split("x".into(), false).unwrap();
    assert_eq!(s.options().name_separator, ";");
}

/// (Without asking GitHub: a build of one's own doesn't look by itself.)
#[test]
fn updates_are_a_choice() {
    // (The first one prepared is used for the others' files: not this one's.)
    cache();
    let dir = tempfile::tempdir().unwrap();
    let at = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
    let own = || AppFolders { files: at("files"), cache: at("cache") };
    let s = Session::new(own());
    assert!(this_version().contains(" ("));
    let o = s.options();
    assert!(o.look_for_updates && !o.preview_updates);
    s.set_options(Options { look_for_updates: false, preview_updates: true, ..o });
    assert!(s.look_for_update(false).unwrap().is_none());
    assert!(matches!(s.download_update(at("cache/tagsmith-update")), Err(Trouble::Say { .. })));
    s.skip_update();

    let o = Session::new(own()).options();
    assert!(!o.look_for_updates && o.preview_updates, "kept");
    // What was loaded is gone at the next start.
    std::fs::create_dir_all(at("cache/tagsmith-update")).unwrap();
    std::fs::write(at("cache/tagsmith-update/a.apk"), "x").unwrap();
    prepare(own());
    assert!(!dir.path().join("cache/tagsmith-update").exists());
}
