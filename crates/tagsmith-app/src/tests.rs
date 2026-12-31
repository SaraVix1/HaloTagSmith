//! What the app does with messages, on real WAV files. Background work is run
//! in place by `settle`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use iced::keyboard::Modifiers;
use tagsmith_core::edit::{self, Change, Saving};
use tagsmith_core::editor::Written;
use tagsmith_core::episode::{Fill, Titles};
use tagsmith_core::folder::{scan, FieldOrder, Progress};
use tagsmith_core::mode::{Mode, Shared};
use tagsmith_core::names;
use tagsmith_core::online::{Answer, Found, Spelling};
use tagsmith_core::settings::Settings;
use tagsmith_core::{Field, Value};

use crate::app::{App, Message, Opt, Typing};
use tagsmith_core::columns::columns;

fn wav(path: &Path, fields: Vec<(Field, Value)>) {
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
    let out = edit::apply(&[Change { path: path.into(), fields, ..Default::default() }], &Saving::within(path.parent().unwrap()), &Progress::default());
    assert!(out.failed.is_empty());
}

fn text(s: &str) -> Value {
    Value::Text(Some(s.into()))
}

fn list(s: &str) -> Value {
    Value::List(vec![s.into()])
}

/// The separators in use are shared by the whole program, and the tests run at
/// the same time: one that changes them runs alone.
static SEPARATORS: RwLock<()> = RwLock::new(());

/// Kept until the test is over.
enum Turn {
    Shared { _lock: RwLockReadGuard<'static, ()> },
    Alone { _lock: RwLockWriteGuard<'static, ()> },
}

impl Turn {
    fn shared() -> Turn {
        Turn::Shared { _lock: SEPARATORS.read().unwrap_or_else(|e| e.into_inner()) }
    }

    fn alone() -> Turn {
        Turn::Alone { _lock: SEPARATORS.write().unwrap_or_else(|e| e.into_inner()) }
    }
}

struct Run {
    app: App,
    dir: tempfile::TempDir,
    _turn: Turn,
}

impl Run {
    /// a: Raja, b: "Raja, Deva", c: Ilaiyaraaja, book.
    fn new() -> Run {
        Run::taking(Turn::shared())
    }

    fn taking(turn: Turn) -> Run {
        let dir = tempfile::tempdir().unwrap();
        let song = |name: &str, title: &str, composer: &str| {
            let fields = vec![(Field::Title, text(title)), (Field::Album, text("Hits")), (Field::Composers, list(composer))];
            wav(&dir.path().join(name), fields);
        };
        song("a.wav", "One", "Raja");
        song("b.wav", "Two", "Raja, Deva");
        song("c.wav", "Three", "Ilaiyaraaja");
        wav(&dir.path().join("d.wav"), vec![(Field::Album, text("Dune")), (Field::Genres, list("Audiobook"))]);
        let mut r = Run { app: App::new(Settings::default()), dir, _turn: turn };
        r.send(Message::Open(r.dir.path().into(), None));
        r
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Send a message, then finish the scan it started.
    fn send(&mut self, m: Message) {
        let _ = self.app.update(m);
        self.settle();
    }

    fn settle(&mut self) {
        while self.app.job.as_ref().is_some_and(|j| j.label == "Reading") {
            let root = self.app.folder.clone().unwrap();
            let entries = scan(&root, &self.app.editor.entries, &Progress::default());
            let _ = self.app.update(Message::Scanned(root, entries));
        }
    }

    /// Carry out the write that `m` starts.
    fn write(&mut self, m: Message, changes: Vec<Change>) {
        let _ = self.app.update(m);
        assert!(self.app.job.as_ref().is_some_and(|j| j.label == "Saving"), "{:?}", self.app.note);
        let out = edit::apply(&changes, &Saving::within(self.dir.path()), &Progress::default());
        self.send(Message::Saved(Written::Edit("x".into()), out));
    }

    fn select(&mut self, names: &[&str]) {
        self.app.editor.selected = names.iter().map(|n| self.path(n)).collect::<BTreeSet<_>>();
        self.send(Message::Search(String::new()));
    }

    fn shown(&self) -> Vec<String> {
        self.app.editor.shown.iter().map(|i| self.app.editor.entries[*i].file_name()).collect()
    }
}

fn change(path: PathBuf, f: Field, v: Value) -> Change {
    Change { path, fields: vec![(f, v)], ..Default::default() }
}

#[test]
fn opens_and_splits_music_from_books() {
    let mut r = Run::new();
    assert_eq!(r.shown(), ["a.wav", "b.wav", "c.wav"]);
    r.send(Message::SetMode(Mode::Books));
    assert_eq!((r.shown(), r.app.editor.filter_field), (vec!["d.wav".to_string()], Field::Album));
}

#[test]
fn ticking_names_filters_and_renames() {
    let mut r = Run::new();
    r.send(Message::NameClicked("Raja".into()));
    assert_eq!(r.shown(), ["a.wav", "b.wav"]);
    assert_eq!((r.app.editor.rename_to.as_str(), r.app.editor.rename_count), ("Raja", 0));
    r.send(Message::RenameTo("Ilaiyaraaja".into()));
    assert_eq!(r.app.editor.rename_count, 2);
    let to = vec![
        change(r.path("a.wav"), Field::Composers, list("Ilaiyaraaja")),
        change(r.path("b.wav"), Field::Composers, list("Ilaiyaraaja, Deva")),
    ];
    r.write(Message::Rename, to);
    // "Raja" is gone, so its tick is too: everything shows again.
    assert!(r.app.editor.filters.is_empty());
    assert_eq!(r.shown().len(), 3);
    assert_eq!(r.app.editor.undo.len(), 1);
    assert!(!r.app.editor.names_shown.iter().any(|(n, _)| n == "Raja"));
}

#[test]
fn shift_click_picks_ranges_and_ctrl_adds() {
    let mut r = Run::new();
    r.send(Message::RowClicked(0));
    r.send(Message::Modifiers(Modifiers::SHIFT));
    r.send(Message::RowClicked(2));
    assert_eq!(r.app.editor.selected.len(), 3);
    r.send(Message::Modifiers(Modifiers::COMMAND));
    r.send(Message::RowClicked(1));
    assert_eq!(r.app.editor.selected.len(), 2);
    r.send(Message::Modifiers(Modifiers::default()));
    r.send(Message::RowClicked(1));
    assert_eq!(r.app.editor.selected, BTreeSet::from([r.path("b.wav")]));
}

#[test]
fn mixed_fields_change_only_when_asked() {
    let mut r = Run::new();
    r.select(&["a.wav", "b.wav"]);
    assert_eq!(r.app.editor.shared(Field::Composers), Shared::Mixed);
    assert_eq!(r.app.editor.shared(Field::Album), Shared::Same("Hits".into()));
    r.send(Message::Edit(Field::Composers, "x".into()));
    r.send(Message::Edit(Field::Composers, "".into()));
    assert!(!r.app.editor.dirty(), "typing and deleting leaves mixed values alone");
    r.send(Message::ClearField(Field::Composers));
    assert_eq!(r.app.editor.edits.get(&FieldOrder(Field::Composers)).map(String::as_str), Some(""));
    r.send(Message::RevertField(Field::Composers));
    r.send(Message::Edit(Field::Album, "New".into()));
    r.send(Message::Edit(Field::Album, "Hits".into()));
    assert!(!r.app.editor.dirty(), "typing the old value back is no edit");
}

#[test]
fn unsaved_edits_are_never_lost_or_applied_to_other_files() {
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.send(Message::Edit(Field::Album, "New".into()));
    r.send(Message::RowClicked(2));
    assert!(r.app.asking.is_some());
    assert_eq!(r.app.editor.selected, BTreeSet::from([r.path("a.wav")]));
    r.send(Message::Stay);
    assert!(r.app.asking.is_none() && r.app.editor.dirty());

    // Save, then go on to the row that was clicked.
    r.send(Message::RowClicked(2));
    let to = vec![change(r.path("a.wav"), Field::Album, text("New"))];
    r.write(Message::SaveAndGo, to);
    assert!(!r.app.editor.dirty());
    assert_eq!(r.app.editor.selected, BTreeSet::from([r.path("c.wav")]));

    r.send(Message::Edit(Field::Album, "Other".into()));
    r.send(Message::RowClicked(0));
    r.send(Message::DiscardAndGo);
    assert!(!r.app.editor.dirty());
    assert_eq!(r.app.editor.shared(Field::Album), Shared::Same("New".into()));
}

#[test]
fn outside_changes_show_up_and_keep_typed_edits() {
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.send(Message::Edit(Field::Album, "Mine".into()));
    wav(&r.path("e.wav"), vec![(Field::Title, text("Five"))]);
    let c = change(r.path("a.wav"), Field::Title, text("Changed outside"));
    edit::apply(&[c], &Saving::within(r.dir.path()), &Progress::default());
    r.send(Message::FolderChanged);
    assert_eq!(r.shown().len(), 4);
    assert_eq!(r.app.editor.shared(Field::Title), Shared::Same("Changed outside".into()));
    assert_eq!(r.app.editor.edits.get(&FieldOrder(Field::Album)).map(String::as_str), Some("Mine"));

    // The file goes away: its edits must not land on another one.
    std::fs::remove_file(r.path("a.wav")).unwrap();
    r.send(Message::FolderChanged);
    assert!(!r.app.editor.dirty() && r.app.editor.selected.is_empty() && r.app.note.is_some());
}

#[test]
fn a_value_that_does_not_fit_saves_nothing() {
    let mut r = Run::new();
    r.select(&["a.wav", "b.wav"]);
    for bad in ["19x", "7"] {
        r.send(Message::Edit(Field::Year, bad.into()));
        r.send(Message::Save);
        assert!(r.app.job.is_none() && r.app.editor.dirty(), "{bad}");
        assert!(r.app.note.as_ref().is_some_and(|(_, error)| *error), "{bad}");
    }
}

#[test]
fn numbers_rows_and_whole_album_covers() {
    let mut r = Run::new();
    r.select(&["a.wav", "c.wav"]);
    r.send(Message::NumberRows);
    let track = |r: &Run, n: &str| r.app.editor.row_edits.get(&(r.path(n), FieldOrder(Field::Track))).cloned();
    assert_eq!((track(&r, "a.wav").as_deref(), track(&r, "c.wav").as_deref()), (Some("1"), Some("2")));
    r.send(Message::WholeAlbum(true));
    // Same album, not selected; the book isn't part of it.
    assert_eq!(r.app.editor.album_mates(), [r.path("b.wav")]);
}

#[test]
fn a_save_during_a_scan_waits_for_it() {
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.send(Message::Edit(Field::Album, "New".into()));
    let _ = r.app.update(Message::FolderChanged);
    let _ = r.app.update(Message::Save);
    assert_eq!(r.app.job.as_ref().map(|j| j.label), Some("Reading"));
    r.settle();
    assert_eq!(r.app.job.as_ref().map(|j| j.label), Some("Saving"));
}

#[test]
fn sorting_puts_empty_values_last_both_ways() {
    let mut r = Run::new();
    let c = change(r.path("b.wav"), Field::Track, Value::Number(Some(10)));
    let d = change(r.path("c.wav"), Field::Track, Value::Number(Some(9)));
    edit::apply(&[c, d], &Saving::within(r.dir.path()), &Progress::default());
    r.send(Message::FolderChanged);
    r.send(Message::SortBy(Field::Track));
    assert_eq!(r.shown(), ["c.wav", "b.wav", "a.wav"]);
    r.send(Message::SortBy(Field::Track));
    assert_eq!(r.shown(), ["b.wav", "c.wav", "a.wav"]);
}

#[test]
fn an_undo_that_fails_can_be_tried_again() {
    let mut r = Run::new();
    let c = |n: &str| change(r.path(n), Field::Title, text("Old"));
    let step = vec![c("a.wav"), c("gone.wav")];
    r.app.editor.undo.push(("x".into(), step.clone()));
    let _ = r.app.update(Message::Undo);
    let out = edit::apply(&step, &Saving::within(r.dir.path()), &Progress::default());
    r.send(Message::Saved(Written::Undo("x".into(), step.clone()), out));
    assert_eq!(r.app.editor.undo.last().map(|(_, c)| c.clone()), Some(step[1..].to_vec()));
    assert_eq!(r.app.failed.len(), 1);
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    ::image::RgbImage::new(w, h).write_to(&mut out, ::image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn saves_exactly_what_the_form_shows() {
    let mut r = Run::new();
    let picture = r.path("cover.jpg"); // really a PNG: the content decides
    std::fs::write(&picture, png(8, 8)).unwrap();
    r.select(&["a.wav", "b.wav"]);
    r.send(Message::Edit(Field::Artists, "Singer A; Singer B".into()));
    r.send(Message::EditRow(r.path("b.wav"), Field::Title, "Second".into()));
    r.send(Message::CoverPicked(edit::stage_cover(&picture, &r.path("staged"))));
    r.send(Message::WholeAlbum(true));
    let changes = r.app.editor.changes().unwrap();
    r.write(Message::Save, changes);
    assert!(!r.app.editor.dirty() && r.app.failed.is_empty());
    let tags = |r: &Run, n: &str| r.app.editor.entries.iter().find(|e| e.path == r.path(n)).unwrap().tags.clone();
    let (a, b, c) = (tags(&r, "a.wav"), tags(&r, "b.wav"), tags(&r, "c.wav"));
    assert_eq!((a.title.as_deref(), b.title.as_deref()), (Some("One"), Some("Second")));
    // Names are written as one value with ";", whatever separated them.
    assert_eq!((a.artists.clone(), b.artists.len(), c.artists.len()), (vec!["Singer A;Singer B".to_string()], 1, 0));
    assert_eq!(b.composers, ["Raja;Deva"], "the other names of a saved file too");
    let has_cover = |n: &str| edit::cover(&r.path(n)).is_some();
    assert_eq!(["a.wav", "b.wav", "c.wav", "d.wav"].map(has_cover), [true, true, true, false]);
    assert!(edit::stage_cover(&r.path("a.wav"), r.dir.path()).is_err(), "not a picture");
}

#[test]
fn dragging_a_divider_moves_width_between_two_columns() {
    let mut r = Run::new();
    let start = r.app.widths();
    r.send(Message::ResizeColumn(1, 20.0)); // 20 px per unit
    r.send(Message::ResizeTo(300.0));
    r.send(Message::ResizeTo(340.0));
    let w = r.app.widths();
    assert_eq!((w[1], w[2]), (start[1] + 2.0, start[2] - 2.0));
    // Far past the neighbour: it keeps its minimum, and the total stays.
    r.send(Message::ResizeTo(9000.0));
    let w = r.app.widths();
    assert!((w[2] - 36.0 / 20.0).abs() < 0.001);
    assert!((w.iter().sum::<f32>() - start.iter().sum::<f32>()).abs() < 0.001);
    r.send(Message::ResizeDone);
    r.send(Message::ResizeTo(0.0));
    assert_eq!(r.app.widths(), w, "released: the mouse no longer resizes");
    // Each mode has its own widths.
    r.send(Message::SetMode(Mode::Books));
    assert_eq!(r.app.widths()[1], columns(Mode::Books)[1].1);
    r.send(Message::SetMode(Mode::Music));
    r.send(Message::ResetColumns);
    assert_eq!(r.app.widths(), start);
}

#[test]
fn each_type_has_its_own_history() {
    let mut r = Run::new();
    let dir = r.dir.path().to_path_buf();
    assert_eq!((r.app.editor.mode, r.app.settings.folders(Mode::Music)), (Mode::Music, &vec![dir.clone()]), "mostly music");
    r.send(Message::Home);
    assert!(r.app.folder.is_none() && r.app.picked.is_none());
    r.send(Message::Choose(Some(Mode::Books)));
    r.send(Message::Open(dir.clone(), Some(Mode::Books)));
    assert_eq!((r.app.editor.mode, r.shown()), (Mode::Books, vec!["d.wav".to_string()]));
    r.send(Message::Forget(Mode::Music, dir.clone()));
    assert!(r.app.settings.folders(Mode::Music).is_empty());
    assert_eq!(r.app.settings.folders(Mode::Books), &vec![dir.clone()]);

    // A folder that can't be opened (disk not plugged in) stays listed.
    r.send(Message::Open(dir.join("gone"), Some(Mode::Books)));
    r.send(Message::WatchFailed("gone".into()));
    assert!(r.app.folder.is_none() && r.app.note.as_ref().is_some_and(|(n, _)| n.starts_with("Can't open")));
    assert_eq!(r.app.picked, Some(Mode::Books));

    let again = Settings::parse(&r.app.settings.to_text());
    assert_eq!(again.folders(Mode::Books), &vec![dir]);
}

#[test]
fn renaming_a_book_sets_names_titles_and_numbers() {
    let mut r = Run::new();
    for n in ["Dune Ep 10.wav", "Dune Ep 9.wav", "Intro.wav"] {
        wav(&r.path(n), vec![(Field::Album, text("Dune")), (Field::Genres, list("Audiobook"))]);
    }
    std::fs::remove_file(r.path("d.wav")).unwrap();
    r.send(Message::Open(r.dir.path().into(), Some(Mode::Books)));
    r.send(Message::OpenRename);
    let d = r.app.renaming.clone().unwrap();
    assert_eq!(d.files.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["", "9", "10"]);
    assert_eq!((d.pattern.as_str(), d.problems(), d.books), ("Dune Ep ##", 1, 1));
    r.send(Message::RenameFiles);
    assert!(r.app.job.is_none(), "one has no number");
    r.send(Message::RenameSkip(0));
    r.send(Message::RenamePattern("Dune ###".into()));
    r.app.editor.selected = BTreeSet::from([r.path("Dune Ep 9.wav")]);
    let changes = r.app.renaming.as_ref().unwrap().changes();
    r.write(Message::RenameFiles, changes);
    assert_eq!(r.shown(), ["Dune 009.wav", "Dune 010.wav", "Intro.wav"]);
    assert_eq!(r.app.editor.selected, BTreeSet::from([r.path("Dune 009.wav")]));
    let t = r.app.editor.entries.iter().find(|e| e.path == r.path("Dune 009.wav")).unwrap().tags.clone();
    assert_eq!((t.title.as_deref(), t.track), (Some("Dune 009"), Some(9)));

    let (what, step) = r.app.editor.undo.last().cloned().unwrap();
    let _ = r.app.update(Message::Undo);
    let out = edit::apply(&step, &Saving::within(r.dir.path()), &Progress::default());
    r.send(Message::Saved(Written::Undo(what, step), out));
    assert_eq!(r.shown(), ["Dune Ep 10.wav", "Dune Ep 9.wav", "Intro.wav"]);
    assert!(r.app.editor.entries.iter().all(|e| e.tags.title.is_none() && e.tags.track.is_none() || e.file_name().len() == 5));
}

#[test]
fn a_cover_found_online_becomes_a_normal_cover_edit() {
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.send(Message::OpenOnline);
    let o = r.app.online.clone().unwrap();
    assert_eq!((o.title.as_str(), o.by.as_str()), ("Hits", ""));
    let f = Found { title: "Hits".into(), by: "X".into(), source: "Apple", thumb: "t".into(), full: "f".into(), ..Default::default() };
    r.send(Message::OnlineFound(1, Answer { found: vec![f.clone()], ..Default::default() }));
    // Shortcuts don't reach the files behind the dialog.
    r.send(Message::Shortcut('a'));
    assert_eq!(r.app.editor.selected.len(), 1);
    // Only names until one is confirmed.
    let o = r.app.online.as_ref().unwrap();
    assert!(o.chosen.is_none() && o.thumbs.is_empty() && o.found.as_ref().unwrap().len() == 1);
    r.send(Message::OnlinePick(0));
    assert!(r.app.online.as_ref().unwrap().picking.is_none());
    r.send(Message::OnlineChoose(Some(0)));
    r.send(Message::OnlineThumb(1, 0, 0, None));
    assert_eq!(r.app.online.as_ref().unwrap().thumbs.len(), 1);
    assert!(r.app.online.as_ref().unwrap().thumbs[0].is_some());
    // A second search: answers to the first no longer count.
    r.send(Message::OnlineSearch);
    r.send(Message::OnlineFound(1, Answer { found: vec![f.clone()], ..Default::default() }));
    assert!(r.app.online.as_ref().unwrap().found.is_none());
    r.send(Message::OnlineFound(2, Answer { problem: Some("busy".into()), ..Default::default() }));
    assert!(r.app.online.as_ref().unwrap().error.is_some());

    let cover = edit::stage_data(png(8, 8), &r.path("staged")).unwrap();
    r.send(Message::OnlinePicked(1, Ok(cover.clone())));
    assert!(!r.app.editor.dirty(), "from an earlier search");
    r.send(Message::OnlinePicked(2, Ok(cover.clone())));
    assert!(r.app.online.is_none() && r.app.editor.dirty());
    let changes = r.app.editor.changes().unwrap();
    r.write(Message::Save, changes);
    assert!(edit::cover(&r.path("a.wav")).is_some());

    // From a link: a copied one is filled in, other text isn't.
    r.send(Message::OpenLink);
    r.send(Message::Copied(Some("some words".into())));
    assert_eq!(r.app.online.as_ref().unwrap().title, "");
    r.send(Message::OnlineTitle("words".into()));
    r.send(Message::OnlineSearch);
    assert!(r.app.online.as_ref().unwrap().error.is_some());
    r.send(Message::OnlineTitle(String::new()));
    r.send(Message::Copied(Some(" https://a.example/p.jpg\n".into())));
    assert_eq!(r.app.online.as_ref().unwrap().title, "https://a.example/p.jpg");
    r.send(Message::CloseOnline);

    // Closed: a late answer changes nothing.
    r.send(Message::OpenOnline);
    r.send(Message::CloseOnline);
    let late = r.app.searches;
    r.send(Message::OnlinePicked(late, Ok(cover)));
    assert!(!r.app.editor.dirty());
}

#[test]
fn track_names_follow_the_title() {
    use tagsmith_core::video::{Track, TrackKind};
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.app.editor.mode = Mode::Video;
    let track = |id, kind, name: &str| Track { id, kind, language: String::new(), codec: String::new(), name: name.into() };
    let path = r.path("a.wav");
    let e = r.app.editor.entries.iter_mut().find(|e| e.path == path).unwrap();
    e.tags.title = Some("Old Name".into());
    e.tracks = vec![
        track(1, TrackKind::Audio, "Old Name - Tamil"),
        track(2, TrackKind::Audio, "Commentary"),
        track(3, TrackKind::Subtitle, "Old Name - English"),
    ];
    let names = |r: &Run| r.app.editor.changes().unwrap().first().map(|c| c.tracks.clone()).unwrap_or_default();
    let owned = |l: &[(u64, &str)]| l.iter().map(|(i, n)| (*i, n.to_string())).collect::<Vec<_>>();
    let _ = r.app.update(Message::Edit(Field::Title, "New".into()));
    assert_eq!(r.app.editor.following(), 2);
    assert_eq!(names(&r), owned(&[(1, "New - Tamil"), (3, "New - English")]));
    assert_eq!(r.app.editor.followed_name(3).as_deref(), Some("New - English"));
    // Typed by hand wins, also the old name typed back.
    let _ = r.app.update(Message::EditTrack(1, "Mine".into()));
    let _ = r.app.update(Message::EditTrack(3, "Old Name - English".into()));
    assert_eq!(names(&r), owned(&[(1, "Mine")]));
    r.app.editor.track_edits.clear();
    let _ = r.app.update(Message::TracksFollow(false));
    assert_eq!(names(&r), []);
    let _ = r.app.update(Message::Discard);
    assert!(r.app.editor.tracks_follow && !r.app.editor.dirty());
    // The file's name as the title.
    let _ = r.app.update(Message::TitleFromFile);
    assert_eq!(names(&r), owned(&[(1, "a - Tamil"), (3, "a - English")]));
    assert_eq!(r.app.editor.file_title(), None);
}

#[test]
fn folders_and_file_names_suggest_titles() {
    use tagsmith_core::video::{Track, TrackKind};
    let mut r = Run::new();
    let dir = r.path("Some Show/Season 2");
    std::fs::create_dir_all(&dir).unwrap();
    let names = ["Some Show/Season 2/01 - Pilot.wav", "Some Show/Season 2/02.wav", "Nayakan.1987.1080p.wav"];
    for n in names {
        wav(&r.path(n), vec![]);
    }
    r.send(Message::FolderChanged);
    r.app.editor.mode = Mode::Video;
    let track = |id, kind, code: &str, name: &str| Track { id, kind, language: code.into(), codec: String::new(), name: name.into() };
    for e in &mut r.app.editor.entries {
        e.tags.title = Some("www.site.com".into());
        e.tracks = vec![track(1, TrackKind::Audio, "tam", "DDP5.1 [Site]"), track(2, TrackKind::Subtitle, "eng", "Subs"), track(3, TrackKind::Audio, "", "")];
    }
    let select = |r: &mut Run, l: &[&str]| {
        let _ = r.app.update(Message::Discard);
        r.app.editor.selected = l.iter().map(|n| r.path(n)).collect();
        r.app.editor.shown = (0..r.app.editor.entries.len()).collect();
    };
    let written = |r: &Run, n: &str| {
        let c = r.app.editor.changes().unwrap().into_iter().find(|c| c.path == r.path(n)).unwrap();
        let of = |f| c.fields.iter().find(|(o, _)| *o == f).map(|(_, v)| names::to_text(v)).unwrap_or_default();
        let fields = [Field::Title, Field::Series, Field::Disc, Field::SeriesPart, Field::Year].map(of);
        (fields.join("|"), c.tracks.into_iter().map(|(_, n)| n).collect::<Vec<_>>().join("|"))
    };
    let two = |a: &str, b: &str| (a.to_string(), b.to_string());
    // All at once: the season's folder names the show, a film gets its year.
    select(&mut r, &names);
    let fill = Fill::default();
    let _ = r.app.update(Message::Episodes(Some(fill)));
    assert!(!r.app.editor.dirty(), "only shown so far");
    let _ = r.app.update(Message::UseEpisodes);
    assert_eq!(written(&r, names[0]), two("Some Show S02E01|Some Show|2|1|", "Some Show S02E01 - Tamil 5.1|Some Show S02E01 - English"));
    assert_eq!(written(&r, names[1]).0, "Some Show S02E02|Some Show|2|2|");
    assert_eq!(written(&r, names[2]), two("Nayakan||||1987", "Nayakan - Tamil 5.1|Nayakan - English"));
    // Names of episodes, and the tracks left alone.
    select(&mut r, &names[..1]);
    let _ = r.app.update(Message::Episodes(Some(Fill { titles: Titles::Name, tracks: false })));
    let _ = r.app.update(Message::UseEpisodes);
    assert_eq!(written(&r, names[0]), two("Pilot|Some Show|2|1|", ""));
    // One film: said on the button, and gone once it is so.
    select(&mut r, &names[2..]);
    assert_eq!(r.app.editor.suggested().as_deref(), Some("Suggested: Nayakan · 1987"));
    assert_eq!(r.app.editor.file_title().as_deref(), Some("Nayakan"));
    let _ = r.app.update(Message::Episodes(Some(fill)));
    let _ = r.app.update(Message::UseEpisodes);
    // A title typed after that is in the tracks as well.
    let _ = r.app.update(Message::Edit(Field::Title, "Nayagan".into()));
    assert_eq!(written(&r, names[2]).1, "Nayagan - Tamil 5.1|Nayagan - English");
    let e = r.app.editor.entries.iter_mut().find(|e| e.path.ends_with(names[2])).unwrap();
    (e.tags.title, e.tags.year) = (Some("Nayakan".into()), Some(1987));
    e.tracks.clear();
    let _ = r.app.update(Message::Discard);
    assert_eq!(r.app.editor.suggested(), None);
}

#[test]
fn track_names_without_the_title_are_suggested() {
    use tagsmith_core::video::{Track, TrackKind};
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.app.editor.mode = Mode::Video;
    let track = |id, kind, code: &str, name: &str| Track { id, kind, language: code.into(), codec: String::new(), name: name.into() };
    let path = r.path("a.wav");
    let e = r.app.editor.entries.iter_mut().find(|e| e.path == path).unwrap();
    e.tags.title = Some("Don".into());
    e.tracks = vec![
        track(1, TrackKind::Audio, "tam", "Other.Film.2019 - YTS"),
        track(2, TrackKind::Audio, "eng", "Don - English"),
        track(3, TrackKind::Subtitle, "eng", "Other Film SDH"),
        track(4, TrackKind::Video, "", "www.1TamilMV.de"),
    ];
    let shown = |r: &Run| r.app.suggestions().into_iter().map(|s| (s.track.unwrap().1, s.to)).collect::<Vec<_>>();
    let owned = |l: &[(&str, &str)]| l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
    assert_eq!(shown(&r), owned(&[("Video", "Don"), ("Audio 1", "Don - Tamil"), ("Subtitle 1", "Don - English SDH")]));
    // A new title counts at once.
    r.send(Message::Edit(Field::Title, "Don 2".into()));
    assert_eq!(shown(&r), owned(&[("Video", "Don 2"), ("Audio 1", "Don 2 - Tamil"), ("Subtitle 1", "Don 2 - English SDH")]));
    for _ in 0..2 {
        let first = r.app.suggestions()[0].clone();
        r.send(Message::Accept(first));
    }
    assert_eq!(r.app.editor.track_edits.get(&4).map(String::as_str), Some("Don 2"));
    assert_eq!(r.app.editor.track_edits.get(&1).map(String::as_str), Some("Don 2 - Tamil"));
    // "It's right as it is" is remembered.
    let other = r.app.suggestions()[0].clone();
    r.send(Message::KeepTag(other));
    assert!(r.app.suggestions().is_empty());
    let names = r.app.editor.changes().unwrap()[0].tracks.clone();
    assert_eq!(names, [(1, "Don 2 - Tamil".to_string()), (2, "Don 2 - English".to_string()), (4, "Don 2".to_string())]);
}

#[test]
fn the_right_click_menu_selects_what_is_shared() {
    let mut r = Run::new();
    let (a, b, c) = (r.path("a.wav"), r.path("b.wav"), r.path("c.wav"));
    r.send(Message::RightAt(iced::Point::new(100.0, 200.0)));
    r.send(Message::RowMenu(b.clone()));
    assert_eq!(r.app.menu, Some((b.clone(), iced::Point::new(100.0, 200.0))));
    let values = r.app.editor.values_of(&b);
    for v in [(Field::Composers, "Raja"), (Field::Composers, "Deva"), (Field::Album, "Hits"), (Field::Title, "Two")] {
        assert!(values.contains(&(v.0, v.1.to_string())), "{v:?} in {values:?}");
    }
    let selected = |r: &Run| r.app.editor.selected.iter().cloned().collect::<Vec<_>>();
    let ticked = |r: &Run| r.app.editor.chosen().cloned().unwrap_or_default().into_iter().collect::<Vec<_>>();
    // As if picked in the filter list: shown, ticked and selected.
    r.send(Message::Search("Three".into()));
    r.send(Message::SelectSame(Field::Composers, "Raja".into()));
    assert_eq!((r.app.editor.filter_field, ticked(&r), r.app.editor.query.as_str()), (Field::Composers, vec!["Raja".to_string()], ""));
    assert_eq!((r.app.editor.shown.len(), selected(&r), r.app.menu.is_none()), (2, vec![a.clone(), b.clone()], true));
    // Ctrl adds to what is ticked.
    r.send(Message::Modifiers(Modifiers::COMMAND));
    r.send(Message::SelectSame(Field::Composers, "Ilaiyaraaja".into()));
    assert_eq!(selected(&r), [a.clone(), b.clone(), c.clone()]);
    assert_eq!(ticked(&r).len(), 2);
    r.send(Message::Modifiers(Modifiers::default()));
    r.send(Message::SelectSame(Field::Title, "One".into()));
    assert_eq!((r.app.editor.filter_field, selected(&r)), (Field::Title, vec![a.clone()]));
    assert_eq!(r.app.editor.filters.len(), 1, "the composers went");
    // Escape, or a click beside it, closes it.
    r.send(Message::RowMenu(c.clone()));
    r.send(Message::Escape);
    assert!(r.app.menu.is_none() && selected(&r) == [a.clone()]);
    r.send(Message::RowMenu(c.clone()));
    r.send(Message::PlayOnly(c.clone()));
    assert_eq!((selected(&r), r.app.player.now().path), (vec![c.clone()], Some(c)));
}

#[test]
fn the_file_name_is_edited_with_the_tags() {
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.send(Message::EditFileName("b".into()));
    assert!(r.app.editor.changes().is_err(), "b.wav is there already");
    r.send(Message::EditFileName("x/y".into()));
    assert!(r.app.editor.changes().is_err());
    r.send(Message::EditFileName("a".into()));
    assert!(!r.app.editor.dirty());
    r.send(Message::Edit(Field::Title, "First: one?".into()));
    r.send(Message::FileFromTitle);
    assert_eq!(r.app.editor.file_edit.as_deref(), Some("First - one"));
    let changes = r.app.editor.changes().unwrap();
    r.write(Message::Save, changes);
    assert!(r.path("First - one.wav").exists() && !r.path("a.wav").exists());
    assert!(!r.app.editor.dirty() && r.app.editor.file_stem().as_deref() == Some("First - one"), "still selected");
    let undo = r.app.editor.undo.last().unwrap().1.clone();
    let _ = r.app.update(Message::Undo);
    let out = edit::apply(&undo, &Saving::within(r.dir.path()), &Progress::default());
    r.send(Message::Saved(Written::Undo("x".into(), undo), out));
    assert!(r.path("a.wav").exists());
    assert_eq!(r.app.editor.file_stem().as_deref(), Some("a"));
}

#[test]
fn it_plays_only_what_is_selected() {
    let mut r = Run::new();
    r.select(&["a.wav", "b.wav"]);
    r.send(Message::Listen(r.path("b.wav")));
    // (Whether there is a sound device doesn't matter here.)
    assert_eq!(r.app.player.now().path, Some(r.path("b.wav")));
    r.select(&["a.wav"]);
    assert_eq!(r.app.player.now().path, None);
    // Saving closes the file and opens it again, under its new name.
    r.send(Message::Listen(r.path("a.wav")));
    r.send(Message::EditFileName("z".into()));
    let changes = r.app.editor.changes().unwrap();
    r.write(Message::Save, changes);
    assert_eq!(r.app.player.now().path, Some(r.path("z.wav")));
    r.send(Message::Home);
    assert_eq!(r.app.player.now().path, None);
}

#[test]
fn a_folder_opened_as_audiobooks_shows_books_without_the_genre() {
    let dir = tempfile::tempdir().unwrap();
    for n in ["1.wav", "2.wav"] {
        wav(&dir.path().join(n), vec![(Field::Album, text("Dune"))]);
    }
    let mut r = Run { _turn: Turn::shared(), app: App::new(Settings::default()), dir };
    let root = r.dir.path().to_path_buf();
    r.send(Message::Open(root.clone(), Some(Mode::Books)));
    assert_eq!((r.app.editor.mode, r.shown().len(), r.app.editor.count_of(Mode::Music)), (Mode::Books, 2, 0));
    // It stays that way while they get their genre one by one.
    r.select(&["1.wav"]);
    r.send(Message::Edit(Field::Genres, "Audiobook".into()));
    let changes = r.app.editor.changes().unwrap();
    r.write(Message::Save, changes);
    assert_eq!(r.shown().len(), 2);
    r.send(Message::Open(root, Some(Mode::Music)));
    assert_eq!((r.shown().len(), r.app.editor.count_of(Mode::Books)), (1, 1));
}

#[test]
fn escape_closes_the_question_and_keeps_the_edits() {
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.send(Message::Edit(Field::Title, "X".into()));
    r.send(Message::Search("b".into()));
    assert!(r.app.asking.is_some());
    r.send(Message::Escape);
    assert!(r.app.asking.is_none() && r.app.editor.dirty() && r.app.editor.query.is_empty());
}

#[test]
fn covers_can_be_enlarged_and_cropped_again() {
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.send(Message::Enlarge(true));
    assert!(!r.app.enlarged, "nothing to show");
    let picked = edit::stage_data(png(1000, 600), &r.path("staged")).unwrap();
    r.send(Message::CoverPicked(Ok(picked.clone())));
    r.send(Message::Enlarge(true));
    assert!(r.app.enlarged);
    r.send(Message::Escape);
    assert!(!r.app.enlarged);

    let open = |r: &mut Run, n: u64| {
        r.send(Message::OpenCrop);
        let original = r.app.new_cover.as_ref().unwrap().1.clone();
        let p = edit::preview(&original).unwrap();
        r.send(Message::CropReady(n, Ok((original, p))));
        r.app.crop.as_ref().unwrap().ready.as_ref().unwrap().1
    };
    let crop = open(&mut r, 1);
    assert_eq!(crop.pixels(), (200, 0, 600, 600), "music starts 1:1");
    r.send(Message::ApplyCrop);
    let square = edit::stage_crop(picked.original.clone(), &crop, &r.path("staged")).unwrap();
    r.send(Message::Cropped(9, Ok(square.clone())));
    assert!(r.app.crop.is_some(), "from another dialog");
    r.send(Message::Cropped(1, Ok(square.clone())));
    assert!(r.app.crop.is_none());
    // Again, from the whole picture and not from what was left of it.
    assert_eq!((open(&mut r, 2).width, open(&mut r, 3).height), (1000.0, 600.0));
    r.send(Message::CropShape(tagsmith_core::crop::Shape::Free));
    r.send(Message::Escape);
    assert!(r.app.crop.is_none() && r.app.editor.dirty(), "the new cover stays");
    let changes = r.app.editor.changes().unwrap();
    r.write(Message::Save, changes);
    assert_eq!(edit::cover(&r.path("a.wav")).unwrap(), square.data);
}

#[test]
fn an_imdb_number_opens_its_pictures() {
    let mut r = Run::new();
    r.app.editor.mode = Mode::Video;
    let mut o = crate::app::Online::default();
    (o.title, o.link) = ("tt0903747".into(), true);
    r.app.online = Some(o);
    r.send(Message::OnlineSearch);
    assert!(!r.app.online.as_ref().unwrap().link, "the pictures are shown to choose from");
    let f = |full: &str, wide| Found { title: "Show".into(), source: "TVmaze", full: full.into(), more: "m".into(), wide, ..Default::default() };
    let n = r.app.searches;
    r.send(Message::OnlineFound(n, Answer { found: vec![f("1", false)], ..Default::default() }));
    assert_eq!(r.app.online.as_ref().unwrap().chosen, Some(0));
    r.send(Message::OnlineOthers(n, 0, vec![f("2", false), f("3", true)]));
    let o = r.app.online.as_ref().unwrap();
    assert_eq!((o.thumbs.len(), o.found.as_ref().unwrap()[0].pictures.len()), (3, 3));
}

#[test]
fn known_names_are_offered_while_typing() {
    let mut r = Run::new();
    r.select(&["a.wav"]);
    r.send(Message::Edit(Field::Composers, "Raja; ilai".into()));
    let (at, names) = r.app.matches.clone().unwrap();
    assert_eq!((at, names), (Typing::Form(Field::Composers), vec!["Ilaiyaraaja".to_string()]));
    r.send(Message::UseName("Ilaiyaraaja".into()));
    assert_eq!(r.app.editor.edits[&FieldOrder(Field::Composers)], "Raja; Ilaiyaraaja");
    assert!(r.app.matches.is_none());
    r.send(Message::Edit(Field::Artists, "ilai".into()));
    assert!(r.app.matches.is_none(), "composers are not artists");
}

#[test]
fn picked_spellings_reach_the_files() {
    let mut r = Run::new();
    r.send(Message::ShowNames(true));
    r.send(Message::CheckNames);
    assert_eq!(r.app.names.total, 3);
    r.send(Message::NamesLookedUp(1, vec![("Ilaiyaraaja".into(), Spelling::Right)]));
    // Left, in the order of the list: Deva, Raja.
    let answers = [Ok(Spelling::Unknown), Ok(Spelling::Other("Ilaiyaraaja".into()))];
    for (n, a) in answers.into_iter().enumerate() {
        r.send(Message::NameChecked(99, Err("from an earlier check".into())));
        r.send(Message::NameChecked(n as u64 + 2, a));
    }
    assert!(r.app.names.queue.is_empty() && r.app.to_check().is_empty());
    assert_eq!(r.app.names.found, [("Raja".to_string(), "Ilaiyaraaja".to_string())]);
    r.send(Message::PickSpelling(0, true));
    assert_eq!((r.app.names.respell, r.app.names.found.len()), (2, 0));
    let changes = r.app.editor.respelled(&r.app.known);
    assert_eq!(changes[1].fields, [(Field::Composers, list("Ilaiyaraaja, Deva"))]);
    r.write(Message::Respell, changes);
    assert_eq!(r.app.names.respell, 0);
    // Another folder keeps the memory.
    r.send(Message::Open(r.dir.path().into(), None));
    assert!(!r.app.names.open && r.app.known.fix("Raja") == Some("Ilaiyaraaja"));
}

#[test]
fn suggestions_go_through_the_form() {
    let mut r = Run::new();
    let song = |title: &str, by: &str| vec![(Field::Title, text(title)), (Field::Album, text("Mix")), (Field::AlbumArtists, list(by))];
    for (n, title, by) in [("m1.wav", "One_Two", "Deva"), ("m2.wav", "Song - Site.com", "Deva"), ("m3.wav", "Fine", "Devaa")] {
        wav(&r.path(n), song(title, by));
    }
    r.send(Message::FolderChanged);
    r.select(&["m1.wav", "m2.wav", "m3.wav"]);
    let to = |r: &Run| r.app.suggestions().into_iter().map(|s| s.to).collect::<Vec<_>>();
    assert_eq!(to(&r), ["One Two", "Song", "Deva"]);
    let first = r.app.suggestions()[0].clone();
    r.send(Message::KeepTag(first));
    r.send(Message::AcceptAll);
    assert!(to(&r).is_empty() && r.app.editor.dirty());
    let changes = r.app.editor.changes().unwrap();
    assert_eq!(changes.iter().map(|c| c.path.clone()).collect::<Vec<_>>(), [r.path("m2.wav"), r.path("m3.wav")]);
    r.write(Message::Save, changes);
    assert!(to(&r).is_empty());
    // What is typed for all takes the place of single suggestions.
    r.send(Message::Edit(Field::AlbumArtists, "X".into()));
    assert!(r.app.editor.changes().unwrap().iter().all(|c| c.fields == [(Field::AlbumArtists, list("X"))]));
}

#[test]
fn the_volume_is_kept() {
    let mut r = Run::new();
    assert_eq!(r.app.player.volume(), 1.0);
    r.send(Message::Volume(0.4));
    r.send(Message::VolumeSet);
    assert_eq!((r.app.player.volume(), r.app.settings.volume), (0.4, Some(0.4)));
    // The next start has it.
    let again = App::new(Settings { volume: Some(0.3), ..Settings::default() });
    assert_eq!(again.player.volume(), 0.3);
}

#[test]
fn settings_change_what_tagsmith_does() {
    let mut r = Run::taking(Turn::alone());
    r.send(Message::ShowSettings(true));
    assert!(r.app.settings_open);
    r.send(Message::ShowNames(true));
    assert!(!r.app.settings_open && r.app.names.open, "one page at a time");
    r.send(Message::ShowSettings(true));
    assert!(r.app.settings_open && !r.app.names.open);
    r.send(Message::Escape);
    assert!(!r.app.settings_open);

    // A saved file's other names are tidied only when asked.
    r.select(&["b.wav"]);
    r.send(Message::Edit(Field::Title, "New".into()));
    let fields = |r: &Run| r.app.editor.changes().unwrap()[0].fields.iter().map(|(f, _)| *f).collect::<Vec<_>>();
    assert_eq!(fields(&r), [Field::Title, Field::Composers]);
    r.send(Message::Setting(Opt::TidyNames(false)));
    assert_eq!(fields(&r), [Field::Title]);

    // No names offered while typing.
    r.send(Message::Setting(Opt::NameHints(false)));
    r.send(Message::Edit(Field::Composers, "ilai".into()));
    assert!(r.app.matches.is_none());

    r.send(Message::Setting(Opt::Suggestions(false)));
    r.send(Message::Setting(Opt::Mend(false)));
    r.send(Message::Setting(Opt::ForgetAll(Mode::Music)));
    assert!(r.app.settings.folders(Mode::Music).is_empty());
    let s = &r.app.settings;
    assert!(!s.show_suggestions && !s.mend && !s.name_hints && !s.tidy_names);

    // Reset: every option as it first was; the folders and key stay.
    r.app.settings.tmdb_key = "k".into();
    r.app.settings.opened(Mode::Books, Path::new("/books"));
    r.send(Message::Setting(Opt::Reset));
    let s = &r.app.settings;
    assert!(s.show_suggestions && s.mend && s.name_hints && s.tidy_names && r.app.editor.tidy_names);
    assert_eq!((s.tmdb_key.as_str(), s.folders(Mode::Books).len()), ("k", 1));
    assert_eq!((s.split_at.as_str(), s.name_separator.as_str()), (",;|:&", ";"));

    // One's own separator, and what is wrong with one.
    r.send(Message::Setting(Opt::SplitTyped("feat.".into())));
    r.send(Message::Setting(Opt::Split("feat.".into(), true)));
    assert!(r.app.split_typed.is_empty() && names::style().names(&["A feat. B".into()]).len() == 2);
    r.send(Message::Setting(Opt::Split("much too long for one".into(), true)));
    assert!(r.app.split_problem.is_some());
    r.send(Message::Setting(Opt::Split("feat.".into(), false)));
    assert!(r.app.split_problem.is_none() && names::style().names(&["A feat. B".into()]).len() == 1);

    // The next start follows the settings saved.
    let again = App::new(Settings { tidy_names: false, ..Settings::default() });
    assert!(!again.editor.tidy_names);
}

#[test]
fn the_cover_search_has_the_year_of_the_tags() {
    let mut r = Run::new();
    wav(&r.path("y.wav"), vec![(Field::Album, text("Roja")), (Field::Year, Value::Number(Some(1992)))]);
    r.send(Message::FolderChanged);
    r.select(&["y.wav"]);
    r.send(Message::OpenOnline);
    assert_eq!(r.app.online.as_ref().map(|o| (o.title.as_str(), o.year.as_str())), Some(("Roja", "1992")));
    // Only digits, four at most; empty is any year.
    r.send(Message::OnlineYear("19a925".into()));
    assert_eq!(r.app.online.as_ref().unwrap().year, "1992");
    r.send(Message::OnlineYear(String::new()));
    assert_eq!(r.app.online.as_ref().unwrap().year, "");
}

#[test]
fn seasons_and_episodes_come_from_file_names() {
    let mut r = Run::new();
    let names = ["My.Show.S01E01.wav", "My.Show.S01E02.wav", "My.Show.S02E01.wav", "A film.wav"];
    for n in names {
        wav(&r.path(n), vec![]);
    }
    r.send(Message::FolderChanged);
    r.app.editor.mode = Mode::Video;
    // (Sound files stand in for videos: only the names matter.)
    let values = |r: &Run, n: &str| {
        let all = r.app.editor.changes().unwrap();
        let path = r.path(n);
        let fields = all.into_iter().find(|c| c.path == path).map(|c| c.fields).unwrap_or_default();
        [Field::Series, Field::Disc, Field::SeriesPart].map(|f| fields.iter().find(|(of, _)| *of == f).map(|(_, v)| names::to_text(v)).unwrap_or_default())
    };
    let select = |r: &mut Run, l: &[&str]| {
        let _ = r.app.update(Message::Discard);
        r.app.editor.selected = l.iter().map(|n| r.path(n)).collect();
        r.app.editor.shown = (0..r.app.editor.entries.len()).collect();
    };
    // One season: as if typed for all of them.
    select(&mut r, &names[..2]);
    assert_eq!(r.app.editor.suggested().as_deref(), Some("Suggest titles for 2 videos"));
    let _ = r.app.update(Message::Episodes(Some(Fill { titles: Titles::Keep, tracks: true })));
    let _ = r.app.update(Message::UseEpisodes);
    assert_eq!(values(&r, names[0]), ["My Show", "1", "1"]);
    assert_eq!(values(&r, names[1]), ["My Show", "1", "2"]);
    assert!(!r.app.editor.rows_differ(Field::Disc));
    // Two seasons and a film, which stays as it is.
    select(&mut r, &names);
    let _ = r.app.update(Message::Episodes(Some(Fill { titles: Titles::Keep, tracks: true })));
    let _ = r.app.update(Message::UseEpisodes);
    assert_eq!(values(&r, names[1]), ["My Show", "1", "2"]);
    assert_eq!(values(&r, names[2]), ["My Show", "2", "1"]);
    assert_eq!(values(&r, names[3]), ["", "", ""]);
    assert!(r.app.editor.rows_differ(Field::Disc));
    // Typed show and season win.
    select(&mut r, &names[..3]);
    let _ = r.app.update(Message::Edit(Field::Series, "Mine".into()));
    let _ = r.app.update(Message::Edit(Field::Disc, "4".into()));
    let _ = r.app.update(Message::Episodes(Some(Fill { titles: Titles::Keep, tracks: true })));
    let _ = r.app.update(Message::UseEpisodes);
    assert_eq!(values(&r, names[2]), ["Mine", "4", "1"]);
    // One file.
    select(&mut r, &names[2..3]);
    let _ = r.app.update(Message::Episodes(Some(Fill { titles: Titles::Keep, tracks: true })));
    let _ = r.app.update(Message::UseEpisodes);
    assert_eq!(values(&r, names[2]), ["My Show", "2", "1"]);
    assert!(r.app.episodes.is_none());
    // Titles: shown first, and only then in the form.
    let title = |r: &Run, n: &str| {
        let all = r.app.editor.changes().unwrap();
        let fields = all.into_iter().find(|c| c.path == r.path(n)).map(|c| c.fields).unwrap_or_default();
        fields.into_iter().find(|(f, _)| *f == Field::Title).map(|(_, v)| names::to_text(&v)).unwrap_or_default()
    };
    select(&mut r, &names);
    let _ = r.app.update(Message::Episodes(Some(Fill { titles: Titles::Show, tracks: true })));
    let plan = r.app.editor.plan_episodes(Fill::default());
    assert_eq!(plan.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["A film", "My Show S01E01", "My Show S01E02", "My Show S02E01"]);
    assert!(!r.app.editor.dirty());
    assert_eq!(r.app.editor.episode_titles().len(), 2, "no names of episodes");
    let _ = r.app.update(Message::Escape);
    assert!(r.app.episodes.is_none() && !r.app.editor.dirty());
    let _ = r.app.update(Message::Episodes(Some(Fill { titles: Titles::Show, tracks: true })));
    let _ = r.app.update(Message::UseEpisodes);
    assert_eq!(title(&r, names[2]), "My Show S02E01");
    assert_eq!(title(&r, names[3]), "A film");
    // The show typed in the form is in the title too.
    select(&mut r, &names[..2]);
    let _ = r.app.update(Message::Edit(Field::Series, "Mine".into()));
    let _ = r.app.update(Message::Episodes(Some(Fill { titles: Titles::Show, tracks: true })));
    let _ = r.app.update(Message::UseEpisodes);
    assert_eq!(title(&r, names[1]), "Mine S01E02");
    // The IMDb number goes into the comments; into the name only when wanted,
    // and only a film's.
    let _ = r.app.update(Message::KeepImdb("tt0093603".into()));
    assert!(r.app.editor.imdb_kept("tt0093603", true));
    assert!(r.app.editor.changes().unwrap().iter().all(|c| c.rename.is_none()));
    let _ = r.app.update(Message::Discard);
    select(&mut r, &names[3..]);
    assert!(!r.app.settings.imdb_in_name);
    let _ = r.app.update(Message::KeepImdb("tt0093603".into()));
    assert!(r.app.editor.imdb_kept("tt0093603", false) && !r.app.editor.imdb_kept("tt0093603", true));
    let c = r.app.editor.changes().unwrap().remove(0);
    assert_eq!((c.rename, c.fields.len()), (None, 1), "{:?}", c.fields);
    r.app.settings.imdb_in_name = true;
    let _ = r.app.update(Message::KeepImdb("tt0093603".into()));
    assert_eq!(r.app.editor.changes().unwrap()[0].rename, Some(r.path("A film [imdbid-tt0093603].wav")));
    assert_eq!(r.app.editor.file_title().as_deref(), Some("A film"));
}

#[test]
fn a_new_version_waits_for_the_user() {
    use crate::update::{Msg, Step};
    use tagsmith_core::update::{Package, Update, Version};
    let mut new = Update::default();
    (new.tag, new.version, new.package) = ("v9.0.0".into(), Version::of_tag("v9.0.0").unwrap(), Package::AppImage);
    let up = |m: Msg| Message::Update(m);
    let mut r = Run::new();
    r.send(up(Msg::Found(false, Err("no connection".into()))));
    assert!(r.app.updates.new.is_none() && r.app.note.is_none(), "silent");
    r.send(up(Msg::Found(false, Ok(Some(new.clone())))));
    assert!(r.app.updates.new.is_some());

    // Loaded while something is typed: ask first.
    r.select(&["a.wav"]);
    r.send(Message::Edit(Field::Title, "New".into()));
    let file = r.path("none.AppImage");
    r.send(up(Msg::Got(Ok(file.clone()))));
    assert!(r.app.asking.is_some() && matches!(r.app.updates.step, Step::Loaded(_)));
    r.send(Message::Stay);
    assert!(r.app.editor.dirty() && matches!(r.app.updates.step, Step::Loaded(_)));
    // (The tests don't run from an AppImage.)
    r.send(up(Msg::Install(file)));
    r.send(Message::DiscardAndGo);
    assert!(r.app.note.as_ref().is_some_and(|n| n.1) && matches!(r.app.updates.step, Step::Offered));

    // It stays when another folder is opened, and goes with "Later".
    r.send(Message::Open(r.dir.path().into(), None));
    assert!(r.app.updates.new.is_some());
    r.send(up(Msg::Later));
    r.send(up(Msg::Found(false, Ok(Some(new.clone())))));
    assert!(r.app.updates.new.is_none());
    r.send(up(Msg::Found(true, Ok(Some(new)))));
    assert!(r.app.updates.new.is_some(), "asked for");

    r.send(Message::Setting(Opt::PreviewUpdates(true)));
    r.send(Message::Setting(Opt::LookForUpdates(false)));
    let kept = Settings::parse(&r.app.settings.to_text());
    assert!(kept.preview_updates && !kept.look_for_updates);
    r.send(Message::Setting(Opt::Reset));
    assert!(!r.app.settings.preview_updates && r.app.settings.look_for_updates);
}

/// The card in Settings: "Open", or "Get it" while Halo isn't there.
#[test]
fn halo_in_settings() {
    use crate::halo::Msg;
    let mut r = Run::new();
    r.send(Message::ShowSettings(true));
    r.send(Message::Halo(Msg::Found(true)));
    assert!(r.app.halo_installed);
    r.send(Message::Halo(Msg::Opened(Ok(false))));
    assert!(!r.app.halo_installed && r.app.note.is_none(), "taken away meanwhile: its page opened");
    r.send(Message::Halo(Msg::Opened(Err("No.".into()))));
    assert_eq!(r.app.note, Some(("No.".into(), true)));
}

/// The desktop finds a window's icon by the name of the menu entry.
#[test]
fn window_icon() {
    let entry = include_str!("../assets/halo-tagsmith.desktop");
    assert!(entry.lines().any(|l| l == format!("Icon={}", crate::APP_ID)));
    assert!(include_str!("../Cargo.toml").contains(&format!("/usr/share/applications/{}.desktop", crate::APP_ID)));
    assert!(crate::icon().is_some());
}

/// Started a second time, the open window gets its folder, and loses nothing.
#[test]
fn started_again() {
    use crate::once::Call;
    let version = format!("Halo Tagsmith {}", tagsmith_core::update::Version::this().label());
    let mut r = Run::new();
    let here = r.app.folder.clone();
    r.select(&["a.wav"]);
    r.send(Message::Edit(Field::Title, "New".into()));

    let mut call = Call { version, ..Call::default() };
    r.send(Message::StartedAgain(call.clone()));
    call.folder = here.clone();
    r.send(Message::StartedAgain(call.clone()));
    assert!(r.app.editor.dirty() && r.app.asking.is_none() && r.app.note.is_none());

    // Another folder: the edits come first.
    let other = tempfile::tempdir().unwrap();
    call.folder = Some(other.path().into());
    r.send(Message::StartedAgain(call.clone()));
    assert!(r.app.asking.is_some() && r.app.folder == here);
    r.send(Message::DiscardAndGo);
    assert_eq!(r.app.folder.as_deref(), Some(other.path()));

    // Another version was installed meanwhile.
    r.send(Message::StartedAgain(Call { version: "Halo Tagsmith 9".into(), ..Call::default() }));
    assert!(r.app.note.as_ref().is_some_and(|n| n.0.starts_with("Halo Tagsmith 9 is installed")));
}
