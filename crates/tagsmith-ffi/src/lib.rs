//! Tagsmith's core as the Android app sees it. No rules here: this passes on
//! what the user does to [`Editor`] and hands back plain values to draw.
//!
//! [`Session`] is the one object. Its calls are quick, but for those marked
//! "slow", which belong on a background thread; [`Session::working`] tells how
//! far such a one is. After any call that changes something, ask for what is
//! on screen again.

mod access;
mod types;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use tagsmith_core::crop::{Area, Crop, Grip, Shape};
use tagsmith_core::edit::{self, Change, NewCover, Saving};
use tagsmith_core::editor::{count, CoverEdit, Editor, Written, MAX_ROWS};
use tagsmith_core::columns::{self, Column};
use tagsmith_core::episode;
use tagsmith_core::folder::{self, Entry, FieldOrder, Progress};
use tagsmith_core::known::{self, Known, State};
use tagsmith_core::mode::{Mode, Shared};
use tagsmith_core::online::{self, Ask, Language, Spelling};
use tagsmith_core::rename::Renaming;
use tagsmith_core::settings::Settings;
use tagsmith_core::suggest::Suggestion;
use tagsmith_core::video::{self, SaveMode};
use tagsmith_core::update::{self, Update};
use tagsmith_core::{mend, names, storage, Field, Value};

pub use access::*;
pub use types::*;

uniffi::setup_scaffolding!();

/// Covers compared to tell whether the selected files have the same one.
const COVERS_COMPARED: usize = 20;

struct Inner {
    settings: Settings,
    known: Known,
    /// Of the folders mounted, by their made-up paths.
    real_names: HashMap<PathBuf, PathBuf>,
    editor: Editor,
    folder: Option<PathBuf>,
    hints: Vec<Suggestion>,
    new_cover: Option<NewCover>,
    crop: Option<(Crop, Arc<Vec<u8>>)>,
    renaming: Option<Renaming>,
    /// Other spellings found online, not answered yet.
    spelt: Vec<Spelt>,
    progress: Arc<Progress>,
    /// The version offered to the user.
    update: Option<Update>,
}

/// The open folder, the settings and the names memory.
#[derive(uniffi::Object)]
pub struct Session {
    inner: Mutex<Inner>,
    /// Held while files are read or written: never both at once.
    work: Mutex<()>,
    /// Counts up to stop a check of names.
    check: AtomicU64,
    /// Counts up when a cover still loading isn't wanted any more.
    loading: AtomicU64,
    stop_update: AtomicBool,
    files: PathBuf,
}

// ── The app's own files ───────────────────────────────────────────────────────

/// Best effort: the app works the same without these files. Through a second
/// file: cut off half way, the old one is still whole.
fn keep(file: &Path, text: &str) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let new = file.with_extension("new");
    let _ = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, file));
}

/// Undo on disk: Android closes apps in the background at any time.
#[derive(Serialize, Deserialize)]
struct UndoFile {
    folder: PathBuf,
    steps: Vec<(String, Vec<UndoOne>)>,
}

#[derive(Serialize, Deserialize)]
struct UndoOne {
    path: PathBuf,
    fields: Vec<(Field, Value)>,
    tracks: Vec<(u64, String)>,
    rename: Option<PathBuf>,
}

impl From<Change> for UndoOne {
    fn from(c: Change) -> UndoOne {
        UndoOne { path: c.path, fields: c.fields, tracks: c.tracks, rename: c.rename }
    }
}

impl From<UndoOne> for Change {
    fn from(c: UndoOne) -> Change {
        Change { path: c.path, fields: c.fields, tracks: c.tracks, rename: c.rename }
    }
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Inner {
    fn use_settings(&mut self) {
        names::set_style(self.settings.style());
        self.editor.tidy_names = self.settings.tidy_names;
    }

    /// Typed edits belong to the files selected now.
    fn no_edits(&self) -> Res<()> {
        if self.editor.dirty() { Err(Trouble::Unsaved) } else { Ok(()) }
    }

    fn mode(&self) -> Mode {
        self.editor.mode
    }

    fn discard(&mut self) {
        self.editor.discard();
        self.new_cover = None;
        self.crop = None;
    }

    fn form_field(&self, f: Field) -> FormField {
        let typed = self.editor.edits.get(&FieldOrder(f));
        let shared = if self.editor.rows_differ(f) { Shared::Mixed } else { self.editor.shared(f) };
        FormField {
            field: info(self.mode(), f),
            differs: typed.is_none() && shared == Shared::Mixed,
            text: match (typed, shared) {
                (Some(t), _) => t.clone(),
                (None, Shared::Same(s)) => s,
                (None, Shared::Mixed) => String::new(),
            },
            edited: self.editor.is_edited(f),
            per_file: self.editor.selected.len() > 1 && (f == Field::Title || f == self.mode().number()),
        }
    }

    fn row_text(&self, e: &Entry, f: Field) -> (String, bool) {
        match self.editor.row_edits.get(&(e.path.clone(), FieldOrder(f))) {
            Some(t) => (t.clone(), true),
            None => (names::to_text(&e.tags.get(f)), false),
        }
    }
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn working_alone(&self) -> MutexGuard<'_, ()> {
        self.work.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn covers(&self) -> PathBuf {
        self.files.join("covers")
    }

    fn keep_settings(&self, i: &Inner) {
        keep(&self.files.join("settings.json"), &i.settings.to_text());
    }

    fn keep_names(&self, i: &Inner) {
        keep(&self.files.join("names.json"), &i.known.to_text());
    }

    fn undo_file(&self) -> PathBuf {
        self.files.join("undo.json")
    }

    fn keep_undo(&self, i: &Inner) {
        let Some(folder) = i.folder.clone() else { return };
        let steps = i.editor.undo.iter().map(|(w, c)| (w.clone(), c.iter().cloned().map(UndoOne::from).collect())).collect();
        if let Ok(t) = serde_json::to_string(&UndoFile { folder, steps }) {
            keep(&self.undo_file(), &t);
        }
    }

    /// The undo steps of an earlier run, when they are this folder's.
    fn kept_undo(&self, folder: &Path) -> Option<Vec<(String, Vec<Change>)>> {
        let text = std::fs::read_to_string(self.undo_file()).ok()?;
        let f: UndoFile = serde_json::from_str(&text).ok()?;
        let steps = f.steps.into_iter().map(|(w, c)| (w, c.into_iter().map(Change::from).collect()));
        (f.folder == folder).then(|| steps.collect())
    }

    /// Read the folder again and show what is there now. (Holds `work`.)
    fn scan(&self, opened: Option<Option<Mode>>) -> Res<Option<String>> {
        let (root, before, progress) = {
            let mut i = self.lock();
            i.progress = Arc::default();
            (i.folder.clone().ok_or("No folder is open.")?, i.editor.entries.clone(), i.progress.clone())
        };
        let entries = folder::scan(&root, &before, &progress)?;
        let mut i = self.lock();
        let mut note = i.editor.load(entries, opened).map(String::from);
        let Inner { known, editor, .. } = &mut *i;
        // (Every type, so no `any`, which would stop at the first.)
        let new = Mode::ALL.into_iter().filter(|m| known.learn(*m, editor.of_type(*m))).count();
        if new > 0 {
            self.keep_names(&i);
        }
        if i.editor.refresh() {
            i.discard();
            note = Some("The files you were editing are gone, so the edits were dropped.".into());
        }
        Ok(note)
    }

    /// (Holds `work`.)
    fn write(&self, changes: Vec<Change>, written: Written) -> Res<Saved> {
        edit::check_all(&changes)?;
        let (saving, progress) = {
            let mut i = self.lock();
            i.progress = Arc::default();
            let video = if i.settings.video_direct { SaveMode::Direct } else { SaveMode::Copy };
            let saving = Saving { covers: self.covers(), journals: self.files.join("journals"), video, mend: i.settings.mend };
            (saving, i.progress.clone())
        };
        let outcome = edit::apply(&changes, &saving, &progress);
        let done = {
            let mut i = self.lock();
            let done = i.editor.saved(written, &outcome);
            if i.editor.cover_edit.is_none() {
                i.new_cover = None;
            }
            self.keep_undo(&i);
            done
        };
        let failed = outcome.failed.into_iter().map(|(p, why)| FailedFile {
            path: text(&p),
            file_name: name_of(&p),
            why,
            repairable: mend::problem(&p).is_some(),
        });
        let failed = failed.collect();
        // The files are written, whatever comes of reading them again.
        let note = match self.scan(None) {
            Err(Trouble::Say { why }) => format!("{} {why}", done.note),
            _ => done.note,
        };
        Ok(Saved { note, failed })
    }

    fn load_cover(&self, load: impl FnOnce() -> Result<NewCover, String>) -> Res<()> {
        let n = self.loading.load(Ordering::Relaxed);
        let new = load()?;
        if self.loading.load(Ordering::Relaxed) == n {
            self.set_new_cover(new);
        }
        Ok(())
    }

    fn set_new_cover(&self, new: NewCover) {
        let mut i = self.lock();
        i.editor.cover_edit = Some(CoverEdit::Set(new.file.clone()));
        i.new_cover = Some(new);
        i.crop = None;
    }

    fn need_selection(&self) -> Res<()> {
        if self.lock().editor.selected.is_empty() { Err("Select a file first.".into()) } else { Ok(()) }
    }
}

/// Only the first few are in sight on a phone, and the list of names starts
/// with the first.
fn filter_fields(m: Mode) -> Vec<Field> {
    let mut all = m.filters().to_vec();
    if m == Mode::Music {
        let first = [Field::Artists, Field::Album, Field::Composers, Field::Genres];
        all.sort_by_key(|f| first.iter().position(|g| g == f).unwrap_or(first.len()));
    }
    all
}

fn language(name: &str) -> Language {
    Language::ALL.into_iter().find(|l| l.to_string() == name).unwrap_or_default()
}

fn picture(f: online::Found) -> CoverPicture {
    CoverPicture { thumb: f.thumb, full: f.full, wide: f.wide, source: f.source.into(), more: f.more }
}

fn area(a: Area) -> CropArea {
    CropArea { x: a.x, y: a.y, width: a.w, height: a.h }
}

/// Languages for the cover search; the first is any.
#[uniffi::export]
pub fn languages() -> Vec<String> {
    Language::ALL.iter().map(Language::to_string).collect()
}

/// This version, for the user: "0.1.2 (Stable)".
#[uniffi::export]
pub fn this_version() -> String {
    update::Version::this().label()
}

/// Tell Rust where temporary files go. Once, before anything else.
#[uniffi::export]
pub fn prepare(folders: AppFolders) {
    let _ = std::fs::create_dir_all(&folders.cache);
    let _ = storage::set_temp_dir(Path::new(&folders.cache));
    // Left when Android closed the app in the middle of reading or saving.
    for old in std::fs::read_dir(&folders.cache).into_iter().flatten().flatten() {
        if old.file_name().to_string_lossy().starts_with("tagsmith") {
            let _ = std::fs::remove_file(old.path());
            // (A new version that was loaded.)
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
}

// ── Starting, opening, looking ────────────────────────────────────────────────

#[uniffi::export]
impl Session {
    /// Settings, names and undo are read from `folders.files`.
    #[uniffi::constructor]
    pub fn new(folders: AppFolders) -> Arc<Session> {
        let files = PathBuf::from(&folders.files);
        let read = |name: &str| std::fs::read_to_string(files.join(name)).unwrap_or_default();
        let mut inner = Inner {
            settings: Settings::parse(&read("settings.json")),
            known: Known::parse(&read("names.json")),
            real_names: HashMap::new(),
            editor: Editor::default(),
            folder: None,
            hints: Vec::new(),
            new_cover: None,
            crop: None,
            renaming: None,
            spelt: Vec::new(),
            progress: Arc::default(),
            update: None,
        };
        // Until the user chooses: a second copy of a film rarely fits on a phone.
        inner.settings.video_direct |= !files.join("settings.json").exists();
        inner.use_settings();
        Arc::new(Session { inner: Mutex::new(inner), work: Mutex::new(()), check: AtomicU64::new(0), loading: AtomicU64::new(0), stop_update: AtomicBool::new(false), files })
    }

    /// Reach a picked folder under the made-up path `under` ("/picked/3"), the
    /// same for it at every start. All of them first, then `recover`. Slow.
    pub fn mount(&self, under: String, access: Arc<dyn FolderAccess>) {
        let _alone = self.working_alone();
        let own: String = under.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        storage::mount(Path::new(&under), Arc::new(Picked(access)), &self.files.join("swaps").join(own));
    }

    /// The real path of the folder mounted at `under`, as far as it is known:
    /// folders have names of shows.
    pub fn call_folder(&self, under: String, real: String) {
        self.lock().real_names.insert(under.into(), real.into());
    }

    /// Put right what was cut off when the app was closed in the middle of a
    /// save. At the start, after `mount`. Slow.
    pub fn recover(&self) -> Vec<Recovered> {
        let _alone = self.working_alone();
        let all = video::recover(&self.files.join("journals"));
        all.into_iter().map(|(p, r)| Recovered { path: text(&p), problem: r.err() }).collect()
    }

    /// Open a folder; without a type, that of most of its files. Returns
    /// something to tell the user, if anything. Slow.
    pub fn open(&self, folder: String, file_type: Option<FileType>) -> Res<Option<String>> {
        let _alone = self.working_alone();
        let path = PathBuf::from(folder);
        let kept = self.kept_undo(&path);
        {
            let mut i = self.lock();
            i.no_edits()?;
            i.editor = Editor::default();
            i.editor.called = i.real_names.get(&path).map(|real| (path.clone(), real.clone()));
            (i.new_cover, i.crop, i.renaming) = (None, None, None);
            i.hints.clear();
            i.use_settings();
            i.editor.set_mode(file_type.map_or(Mode::Music, Mode::from));
            i.folder = Some(path.clone());
        }
        let note = match self.scan(Some(file_type.map(Mode::from))) {
            Ok(n) => n,
            Err(e) => {
                self.lock().folder = None;
                return Err(e);
            }
        };
        let mut i = self.lock();
        match kept {
            Some(steps) => i.editor.undo = steps,
            None => {
                // Another folder's undo ends here, and with it its old covers.
                let _ = std::fs::remove_file(self.undo_file());
                let _ = std::fs::remove_dir_all(self.covers());
            }
        }
        let mode = i.mode();
        i.editor.filter_by(filter_fields(mode)[0]);
        i.settings.opened(mode, &path);
        self.keep_settings(&i);
        Ok(note)
    }

    /// Look for changes made by others: when the app comes back to the front,
    /// or the user asks. Files that haven't changed aren't read again. Slow.
    pub fn rescan(&self) -> Res<Option<String>> {
        let _alone = self.working_alone();
        self.scan(None)
    }

    pub fn working(&self) -> Working {
        let p = self.lock().progress.clone();
        Working {
            found: p.found.load(Ordering::Relaxed) as u64,
            done: p.done.load(Ordering::Relaxed) as u64,
            total: p.total.load(Ordering::Relaxed) as u64,
            bytes: p.bytes.load(Ordering::Relaxed),
            bytes_total: p.bytes_total.load(Ordering::Relaxed),
        }
    }

    pub fn overview(&self) -> Overview {
        let i = self.lock();
        let e = &i.editor;
        Overview {
            folder: i.folder.as_deref().map(text),
            file_type: e.mode.into(),
            music: e.count_of(Mode::Music) as u32,
            audiobooks: e.count_of(Mode::Books) as u32,
            videos: e.count_of(Mode::Video) as u32,
            shown: e.shown.len() as u32,
            selected: e.selected.len() as u32,
            unsaved: e.dirty(),
            undo: e.undo.last().map(|(w, _)| w.clone()),
            query: e.query.clone(),
            sorting: e.sort.map(|(f, down)| Sorting { field: key(f), down }),
        }
    }

    pub fn set_type(&self, file_type: FileType) -> Res<()> {
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.set_mode(file_type.into());
        i.editor.refresh();
        let first = filter_fields(i.mode())[0];
        i.editor.filter_by(first);
        Ok(())
    }

    // ── Files ─────────────────────────────────────────────────────────────────

    pub fn files(&self) -> Vec<FileRow> {
        let i = self.lock();
        let e = &i.editor;
        let row = |x: &Entry| {
            let t = |f| names::to_text(&x.tags.get(f));
            FileRow {
                path: text(&x.path),
                file_name: x.file_name(),
                title: t(Field::Title),
                artist: t(if e.mode == Mode::Video { Field::Series } else { Field::Artists }),
                album: t(Field::Album),
                season: if e.mode == Mode::Video { t(Field::Disc) } else { String::new() },
                number: t(e.mode.number()),
                cells: columns::columns(e.mode).iter().map(|(c, _)| c.text(x)).collect(),
                size: x.size(),
                selected: e.selected.contains(&x.path),
                problem: x.error.clone(),
                repairable: x.repairable,
            }
        };
        e.shown.iter().map(|n| row(&e.entries[*n])).collect()
    }

    pub fn search(&self, query: String) -> Res<()> {
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.query = query;
        i.editor.refresh();
        Ok(())
    }

    /// Up, down, then as the files are.
    pub fn sort_by(&self, field_key: String) -> Res<()> {
        let f = field(&field_key)?;
        self.lock().editor.sort_by(f);
        Ok(())
    }

    /// As the files are: by folder and file name.
    pub fn sort_by_name(&self) {
        self.lock().editor.sort_by_name();
    }

    pub fn columns(&self) -> Vec<ColumnInfo> {
        let i = self.lock();
        let m = i.mode();
        let one = |((c, _), width): (&(Column, f32), f32)| {
            let field_key = match c {
                Column::FileName => String::new(),
                Column::Of(f) => info(m, *f).key,
            };
            ColumnInfo { field_key, label: c.label(m).into(), width }
        };
        columns::columns(m).iter().zip(columns::widths(&i.settings, m)).map(one).collect()
    }

    /// None = as they first were.
    pub fn set_columns(&self, widths: Vec<f32>) {
        let mut i = self.lock();
        let m = i.mode();
        *i.settings.columns(m) = widths;
        self.keep_settings(&i);
    }

    /// Select or unselect a file of the list, or (`range`) all from the last
    /// one to it.
    pub fn toggle(&self, row: u32, range: bool) -> Res<()> {
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.select(row as usize, true, range);
        Ok(())
    }

    pub fn select_only(&self, path: String) -> Res<()> {
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.select_path(path.into());
        Ok(())
    }

    pub fn select_all(&self) -> Res<()> {
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.select_all();
        Ok(())
    }

    pub fn select_none(&self) -> Res<()> {
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.selected.clear();
        i.editor.refresh();
        Ok(())
    }

    /// The tags of a file that others may share, for its menu.
    pub fn shared_tags(&self, path: String) -> Vec<SameTag> {
        let i = self.lock();
        let all = i.editor.values_of(Path::new(&path));
        all.into_iter().map(|(f, value)| SameTag { field: info(i.mode(), f), value }).collect()
    }

    /// Show and select every file with this tag; `add` to those shown.
    pub fn select_same(&self, field_key: String, value: String, add: bool) -> Res<()> {
        let f = field(&field_key)?;
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.show_same(f, &value, add);
        i.editor.refresh();
        i.editor.select_all();
        Ok(())
    }

    // ── Filtering by names ────────────────────────────────────────────────────

    /// The fields to filter and sort by, the most useful first.
    pub fn filter_fields(&self) -> Vec<FieldInfo> {
        let m = self.lock().mode();
        filter_fields(m).into_iter().map(|f| info(m, f)).collect()
    }

    pub fn filter_by(&self, field_key: String) -> Res<()> {
        let f = field(&field_key)?;
        self.lock().editor.filter_by(f);
        Ok(())
    }

    pub fn names(&self) -> NamesList {
        let i = self.lock();
        let e = &i.editor;
        let ticked = |n: &String| e.chosen().is_some_and(|c| c.contains(n));
        NamesList {
            field: info(e.mode, e.filter_field),
            names: e.names_shown.iter().map(|(n, c)| NameRow { name: n.clone(), files: *c as u32, ticked: ticked(n) }).collect(),
            search: e.name_search.clone(),
            rename_to: e.rename_to.clone(),
            rename_files: e.rename_count as u32,
        }
    }

    pub fn find_name(&self, query: String) {
        self.lock().editor.find_name(query);
    }

    pub fn tick_name(&self, name: String, range: bool) -> Res<()> {
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.tick(name, range);
        i.editor.refresh();
        Ok(())
    }

    /// Tick other spellings of the ticked names; were there any?
    pub fn tick_similar(&self) -> Res<bool> {
        let mut i = self.lock();
        i.no_edits()?;
        let any = i.editor.tick_similar();
        i.editor.refresh();
        Ok(any)
    }

    /// Every filter in use.
    pub fn filters(&self) -> Vec<Filter> {
        let i = self.lock();
        let used = i.editor.filters.iter().filter(|(_, c)| !c.is_empty());
        used.map(|(f, c)| Filter { field: info(i.mode(), f.0), names: c.iter().cloned().collect() }).collect()
    }

    pub fn drop_filter(&self, field_key: String) -> Res<()> {
        let f = field(&field_key)?;
        let mut i = self.lock();
        i.no_edits()?;
        i.editor.drop_filter(f);
        i.editor.refresh();
        Ok(())
    }

    pub fn type_rename(&self, to: String) {
        self.lock().editor.type_rename(to);
    }

    /// Write the new name for the ticked ones into the files shown. Slow.
    pub fn rename_names(&self) -> Res<Saved> {
        let _alone = self.working_alone();
        let (changes, what) = {
            let i = self.lock();
            i.no_edits()?;
            let e = &i.editor;
            (e.rename_changes(), format!("{} → {}", e.mode.label(e.filter_field), e.rename_to.trim()))
        };
        if changes.is_empty() {
            return Err("No file has another name than this one.".into());
        }
        self.write(changes, Written::Edit(what))
    }

    // ── The form ──────────────────────────────────────────────────────────────

    pub fn form(&self) -> Form {
        let i = self.lock();
        let m = i.mode();
        // On a phone the most used come first; the others are in `more`.
        use Field::*;
        let main: Vec<Field> = match m {
            Mode::Music => vec![Title, Artists, Album, AlbumArtists, Year, Genres, Composers],
            _ => m.main().to_vec(),
        };
        let more = m.main().iter().copied().chain(m.more()).filter(|f| !main.contains(f));
        let e = &i.editor;
        Form {
            more: more.map(|f| i.form_field(f)).collect(),
            main: main.iter().map(|f| i.form_field(*f)).collect(),
            file_name: e.file_edit.clone().or_else(|| e.file_stem()),
            file_name_edited: e.file_edit.is_some(),
            file_name_from_title: e.title_file(),
            title_from_file_name: e.file_title(),
            whole_album: e.whole_album,
            album_mates: e.album_mates().len() as u32,
            tracks_following: e.following() as u32,
            tracks_follow: e.tracks_follow,
            suggested: e.suggested(),
        }
    }

    /// Type into a field, for all the selected files.
    pub fn type_field(&self, field_key: String, value: String) -> Res<()> {
        let f = field(&field_key)?;
        self.need_selection()?;
        self.lock().editor.edit(f, value);
        Ok(())
    }

    /// Empty it in every file.
    pub fn clear_field(&self, field_key: String) -> Res<()> {
        let f = field(&field_key)?;
        self.need_selection()?;
        self.lock().editor.clear_field(f);
        Ok(())
    }

    /// As it is in the files.
    pub fn revert_field(&self, field_key: String) -> Res<()> {
        let f = field(&field_key)?;
        self.lock().editor.revert_field(f);
        Ok(())
    }

    /// Known names for what is typed in a field.
    pub fn name_hints(&self, field_key: String, typed: String) -> Vec<String> {
        let i = self.lock();
        match field(&field_key) {
            Ok(f) if i.settings.name_hints => i.known.matches(i.mode(), f, &typed),
            _ => Vec::new(),
        }
    }

    /// The text of the field once a hint is taken.
    pub fn take_hint(&self, field_key: String, typed: String, name: String) -> String {
        field(&field_key).map_or(typed.clone(), |f| known::complete(f, &typed, &name))
    }

    /// The selected files with a title and number for each.
    pub fn titles(&self) -> Vec<TitleRow> {
        let i = self.lock();
        let number = i.mode().number();
        let row = |e: &Entry| {
            let ((title, title_edited), (n, number_edited)) = (i.row_text(e, Field::Title), i.row_text(e, number));
            TitleRow { path: text(&e.path), file_name: e.file_name(), title, number: n, title_edited, number_edited }
        };
        i.editor.targets().take(MAX_ROWS).map(row).collect()
    }

    pub fn type_title(&self, path: String, title: String) {
        self.lock().editor.edit_row(path.into(), Field::Title, title);
    }

    pub fn type_number(&self, path: String, number: String) {
        let mut i = self.lock();
        let f = i.mode().number();
        i.editor.edit_row(path.into(), f, number);
    }

    /// 1, 2, 3 … in the order shown.
    pub fn number_in_order(&self) {
        self.lock().editor.number_rows();
    }

    /// What the names of the selected videos and their folders say, to be
    /// confirmed; `tracks`: with the title in audio and subtitle names too.
    pub fn plan_episodes(&self, titles: EpisodeTitles, tracks: bool) -> EpisodePlan {
        let i = self.lock();
        let row = |p: episode::Planned| EpisodeRow {
            file_name: name_of(&p.path),
            film: p.film,
            year: p.year,
            tracks: p.tracks,
            show: p.show,
            season: p.season,
            episode: p.episode,
            old_title: p.old_title,
            title: p.title,
        };
        EpisodePlan {
            titles: i.editor.episode_titles().into_iter().map(|(t, label)| TitleChoice { titles: t.into(), label: label.into() }).collect(),
            rows: i.editor.plan_episodes(episode::Fill { titles: titles.into(), tracks }).into_iter().map(row).collect(),
        }
    }

    /// Put that into the form.
    pub fn use_episodes(&self, titles: EpisodeTitles, tracks: bool) {
        self.lock().editor.use_episodes(episode::Fill { titles: titles.into(), tracks });
    }

    /// Note the film's IMDb number in the comments, and in the file name if
    /// the options say so.
    pub fn keep_imdb(&self, id: String) {
        let mut i = self.lock();
        let in_name = i.settings.imdb_in_name;
        i.editor.keep_imdb(&id, in_name);
    }

    pub fn imdb_state(&self, id: String) -> ImdbState {
        let i = self.lock();
        let in_name = i.settings.imdb_in_name;
        ImdbState { kept: i.editor.imdb_kept(&id, in_name), renames: i.editor.imdb_renames(&id, in_name) }
    }

    /// The number of a chosen film without one, from its `imdb_at`. Slow.
    pub fn imdb_of(&self, imdb_at: String) -> Option<String> {
        let key = self.lock().settings.tmdb_key.clone();
        online::imdb_of(&imdb_at, &key)
    }

    /// Without extension; one selected file.
    pub fn type_file_name(&self, name: String) {
        self.lock().editor.edit_file_name(name);
    }

    /// Picture, audio and subtitle tracks of the selected videos; none when they don't
    /// have the same ones.
    pub fn tracks(&self) -> Vec<TrackRow> {
        let i = self.lock();
        let e = &i.editor;
        let mut numbers = video::Numbers::default();
        let mut row = |t: &video::Track, name: Option<String>| {
            let typed = e.track_edits.get(&t.id).cloned();
            let new = typed.clone().or_else(|| e.followed_name(t.id));
            TrackRow {
                id: t.id,
                label: numbers.label(t.kind),
                language: t.language.clone(),
                codec: t.codec.clone(),
                differs: new.is_none() && name.is_none(),
                edited: new.is_some(),
                name: new.or(name).unwrap_or_default(),
            }
        };
        e.tracks().unwrap_or_default().into_iter().map(|(t, n)| row(t, n)).collect()
    }

    pub fn type_track(&self, id: u64, name: String) {
        self.lock().editor.edit_track(id, name);
    }

    /// Whether track names follow a changed title.
    pub fn follow_title(&self, on: bool) {
        self.lock().editor.tracks_follow = on;
    }

    /// Tags of the selected files that look wrong.
    pub fn suggestions(&self) -> Vec<Hint> {
        let mut i = self.lock();
        let e = &i.editor;
        let hints = if i.settings.show_suggestions {
            let fields = e.suggestions(&i.known).into_iter().filter(|s| !e.is_edited(s.field));
            fields.chain(e.track_suggestions(&i.known)).collect()
        } else {
            Vec::new()
        };
        i.hints = hints;
        let m = i.mode();
        let one = |(id, s): (usize, &Suggestion)| Hint {
            id: id as u32,
            label: s.track.as_ref().map_or_else(|| m.label(s.field).to_string(), |(_, l)| l.clone()),
            from: s.from.clone(),
            to: s.to.clone(),
            why: s.why.label().into(),
            files: s.files.len() as u32,
        };
        i.hints.iter().enumerate().map(one).collect()
    }

    /// Put suggestions into the form; Save writes them.
    pub fn accept(&self, ids: Vec<u32>) {
        let mut i = self.lock();
        for id in ids {
            if let Some(s) = i.hints.get(id as usize).cloned() {
                i.editor.accept(&s);
            }
        }
    }

    /// It's right as it is: don't suggest it again.
    pub fn keep_as_is(&self, id: u32) {
        let mut i = self.lock();
        if let Some(s) = i.hints.get(id as usize).cloned() {
            let m = i.mode();
            i.known.keep(m, s.field, &s.from, &s.to);
            self.keep_names(&i);
        }
    }

    // ── Saving ────────────────────────────────────────────────────────────────

    /// How many files Save would write.
    pub fn save_count(&self) -> u32 {
        self.lock().editor.changes().map_or(0, |c| c.len() as u32)
    }

    /// Slow.
    pub fn save(&self) -> Res<Saved> {
        let _alone = self.working_alone();
        let changes = self.lock().editor.changes()?;
        if changes.is_empty() {
            self.lock().discard();
            return Ok(Saved { note: "Nothing to save.".into(), failed: Vec::new() });
        }
        let what = format!("Edit of {}", count(changes.len()));
        self.write(changes, Written::Edit(what))
    }

    pub fn discard(&self) {
        self.lock().discard();
    }

    /// Take back the last save. Slow.
    pub fn undo(&self) -> Res<Saved> {
        let _alone = self.working_alone();
        let step = {
            let mut i = self.lock();
            i.no_edits()?;
            i.editor.undo.pop()
        };
        let (what, changes) = step.ok_or("There is nothing to undo.")?;
        self.write(changes.clone(), Written::Undo(what, changes))
    }

    /// Cut off what another program left around a file. Slow.
    pub fn repair(&self, path: String) -> Res<()> {
        let _alone = self.working_alone();
        mend::repair(Path::new(&path))?;
        self.scan(None).map(|_| ())
    }

    /// How long a song plays, from the file itself. Slow.
    pub fn length_ms(&self, path: String) -> Option<u64> {
        edit::length(Path::new(&path)).map(|d| d.as_millis() as u64)
    }

    // ── Covers ────────────────────────────────────────────────────────────────

    /// A file's own cover, for the list. Slow.
    pub fn cover_of(&self, path: String) -> Option<Vec<u8>> {
        edit::cover(Path::new(&path))
    }

    /// The cover in the form. Slow.
    pub fn cover(&self) -> CoverView {
        let paths: Vec<PathBuf> = {
            let i = self.lock();
            match i.editor.cover_edit {
                Some(CoverEdit::Set(_)) => {
                    return CoverView { picture: i.new_cover.as_ref().map(|c| c.data.clone()), is_new: true, differs: false }
                }
                Some(CoverEdit::Remove) => return CoverView { picture: None, is_new: true, differs: false },
                None => i.editor.targets().take(COVERS_COMPARED).map(|e| e.path.clone()).collect(),
            }
        };
        let mut all = paths.iter().map(|p| edit::cover(p));
        let picture = all.next().flatten();
        let differs = all.any(|c| c != picture);
        CoverView { picture, is_new: false, differs }
    }

    /// A picture the user picked, whole as it is in its file. Slow.
    pub fn set_cover(&self, picture: Vec<u8>) -> Res<()> {
        self.need_selection()?;
        self.set_new_cover(edit::stage_data(picture, &self.covers())?);
        Ok(())
    }

    /// The picture at a web address, or the one the page there shows. Slow.
    pub fn set_cover_from_link(&self, link: String) -> Res<()> {
        self.need_selection()?;
        if !online::is_address(&link) {
            return Err("This isn't a link. It starts with https://".into());
        }
        self.load_cover(|| online::cover(online::linked(&link), &self.covers()))
    }

    pub fn remove_cover(&self) -> Res<()> {
        self.need_selection()?;
        let mut i = self.lock();
        i.new_cover = None;
        i.editor.cover_edit = Some(CoverEdit::Remove);
        Ok(())
    }

    pub fn revert_cover(&self) {
        let mut i = self.lock();
        i.new_cover = None;
        i.editor.cover_edit = None;
    }

    /// The new cover is for the other files of the album too.
    pub fn cover_for_album(&self, on: bool) {
        self.lock().editor.whole_album = on;
    }

    /// The search filled in from the selected file.
    pub fn cover_search(&self) -> Res<CoverSearch> {
        let i = self.lock();
        let m = i.mode();
        let first = i.editor.targets().next().ok_or("Select a file first.")?;
        let (title, by) = online::suggest(m, first);
        Ok(CoverSearch {
            title,
            by,
            by_label: online::by_label(m).into(),
            year: online::year_of(m, first),
            language: i.settings.cover_language.to_string(),
            all_sources: false,
        })
    }

    /// Slow.
    pub fn find_covers(&self, search: CoverSearch) -> CoverAnswer {
        let ask = {
            let mut i = self.lock();
            let language = language(&search.language);
            if i.settings.cover_language != language {
                i.settings.cover_language = language;
                self.keep_settings(&i);
            }
            Ask {
                mode: i.mode(),
                title: search.title,
                by: search.by,
                year: search.year.chars().filter(char::is_ascii_digit).take(4).collect(),
                language,
                key: i.settings.tmdb_key.clone(),
                all: search.all_sources,
            }
        };
        let by_number = ask.mode == Mode::Video && online::imdb(&ask.title).is_some();
        let answer = online::search(&ask);
        let choices: Vec<CoverChoice> = online::choices(answer.found)
            .into_iter()
            .map(|c| CoverChoice {
                title: c.title,
                by: c.by,
                info: c.info,
                source: c.source.into(),
                imdb: c.imdb,
                imdb_at: c.imdb_at,
                pictures: c.pictures.into_iter().map(picture).collect(),
            })
            .collect();
        CoverAnswer { sure: by_number && !choices.is_empty(), choices, problem: answer.problem, more_sources: answer.more }
    }

    /// Others of the chosen film or series, for a picture whose `more` isn't
    /// empty. Slow.
    pub fn more_pictures(&self, of: CoverPicture) -> Vec<CoverPicture> {
        if of.more.is_empty() {
            return Vec::new();
        }
        let source = of.source;
        let found = online::Found { thumb: of.thumb, full: of.full, wide: of.wide, more: of.more, ..Default::default() };
        let all = online::more_pictures(&found).into_iter().map(picture);
        all.map(|p| CoverPicture { source: source.clone(), ..p }).collect()
    }

    /// Slow.
    pub fn thumbnail(&self, address: String) -> Option<Vec<u8>> {
        online::thumbnail(&address)
    }

    /// Slow.
    pub fn use_picture(&self, chosen: CoverPicture) -> Res<()> {
        self.need_selection()?;
        let get = |url: &str| online::cover(online::picture(url), &self.covers());
        // The large one is missing now and then.
        self.load_cover(|| get(&chosen.full).or_else(|_| get(&chosen.thumb)))
    }

    /// A cover still loading isn't wanted any more: by the time it is here,
    /// other files may be selected.
    pub fn stop_loading_cover(&self) {
        self.loading.fetch_add(1, Ordering::Relaxed);
    }

    /// Begin to crop the new cover, else the one in the file. Slow.
    pub fn crop_start(&self) -> Res<CropStart> {
        let (new, path, mode) = {
            let i = self.lock();
            let new = i.new_cover.as_ref().map(|c| c.original.clone());
            let path = i.editor.targets().next().map(|e| e.path.clone());
            (new, path, i.mode())
        };
        let path = path.ok_or("Select a file first.")?;
        let original = new.or_else(|| edit::cover(&path).map(Arc::new)).ok_or("There is no cover to crop.")?;
        let p = edit::preview(&original)?;
        let crop = Crop::new(p.size.0, p.size.1, Shape::first(mode, p.size.0, p.size.1));
        self.lock().crop = Some((crop, original));
        Ok(CropStart {
            width: p.size.0,
            height: p.size.1,
            shown: p.rgba,
            shown_width: p.shown.0,
            shown_height: p.shown.1,
            shapes: Shape::of(mode).iter().map(|s| (*s).into()).collect(),
            shape: crop.shape.into(),
            area: area(crop.area),
        })
    }

    pub fn crop_shape(&self, shape: CropShape) -> Option<CropArea> {
        let mut i = self.lock();
        let (c, _) = i.crop.as_mut()?;
        c.set_shape(shape.into());
        Some(area(c.area))
    }

    /// All of the picture.
    pub fn crop_whole(&self) -> Option<CropArea> {
        let mut i = self.lock();
        let (c, _) = i.crop.as_mut()?;
        *c = Crop::new(c.width as u32, c.height as u32, Shape::Free);
        Some(area(c.area))
    }

    /// A side or corner was dragged by (dx, dy) since the area was `from`:
    /// `side` -1 = left, 1 = right; `end` -1 = top, 1 = bottom; both 0 = move.
    pub fn crop_drag(&self, side: i8, end: i8, from: CropArea, dx: f32, dy: f32) -> Option<CropArea> {
        let mut i = self.lock();
        let (c, _) = i.crop.as_mut()?;
        let from = Area { x: from.x, y: from.y, w: from.width, h: from.height };
        c.drag(Grip { h: side.signum(), v: end.signum() }, from, dx, dy);
        Some(area(c.area))
    }

    /// The part chosen becomes the new cover. Slow.
    pub fn crop_apply(&self) -> Res<()> {
        let (crop, original) = self.lock().crop.clone().ok_or("There is nothing to crop.")?;
        self.set_new_cover(edit::stage_crop(original, &crop, &self.covers())?);
        Ok(())
    }

    // ── Renaming a book's files ───────────────────────────────────────────────

    /// Begin, with the selected files, or all shown when none is.
    pub fn rename_files_start(&self) -> Res<RenameView> {
        {
            let mut i = self.lock();
            i.no_edits()?;
            i.renaming = i.editor.renaming();
        }
        self.rename_files_view().ok_or("There are no files to rename.".into())
    }

    pub fn rename_files_view(&self) -> Option<RenameView> {
        let i = self.lock();
        let r = i.renaming.as_ref()?;
        let row = |(n, (path, number)): (usize, &(PathBuf, String))| {
            let to = r.to.get(n);
            RenameRow {
                file_name: name_of(path),
                number: number.clone(),
                new_name: to.and_then(|t| t.as_ref().ok()).map(|p| name_of(p)).unwrap_or_default(),
                problem: to.and_then(|t| t.as_ref().err()).cloned(),
            }
        };
        Some(RenameView {
            pattern: r.pattern.clone(),
            problem: r.error.clone(),
            rows: r.files.iter().enumerate().map(row).collect(),
            books: r.books as u32,
            ready: r.ready(),
        })
    }

    pub fn rename_files_pattern(&self, pattern: String) {
        if let Some(r) = &mut self.lock().renaming {
            r.set_pattern(pattern);
        }
    }

    pub fn rename_files_number(&self, row: u32, number: String) {
        if let Some(r) = &mut self.lock().renaming {
            r.set_number(row as usize, number);
        }
    }

    /// Leave this file as it is.
    pub fn rename_files_skip(&self, row: u32) {
        if let Some(r) = &mut self.lock().renaming {
            r.skip(row as usize);
        }
    }

    /// Slow.
    pub fn rename_files(&self) -> Res<Saved> {
        let _alone = self.working_alone();
        let r = {
            let mut i = self.lock();
            i.no_edits()?;
            i.renaming.take_if(|r| r.ready()).ok_or("Not every file has a new name yet.")?
        };
        self.write(r.changes(), Written::Edit(format!("Rename to {}", r.pattern.trim())))
    }

    // ── The page of known names ───────────────────────────────────────────────

    pub fn known_fields(&self, file_type: FileType) -> Vec<FieldInfo> {
        let m = file_type.into();
        known::fields(m).map(|f| info(m, f)).collect()
    }

    pub fn known_names(&self, file_type: FileType, field_key: String) -> Res<Vec<KnownName>> {
        let f = field(&field_key)?;
        let i = self.lock();
        let state = |s| match s {
            State::New => NameState::New,
            State::Right => NameState::Right,
            State::Unknown => NameState::Unknown,
        };
        Ok(i.known.list(file_type.into(), f).map(|(n, s)| KnownName { name: n.into(), state: state(s) }).collect())
    }

    pub fn forget_name(&self, file_type: FileType, field_key: String, name: String) -> Res<()> {
        let f = field(&field_key)?;
        let mut i = self.lock();
        i.known.forget(file_type.into(), f, &name);
        self.keep_names(&i);
        Ok(())
    }

    /// Names a check would look up.
    pub fn names_to_check(&self) -> u32 {
        self.to_check().len() as u32
    }

    /// Look the new names up online, until done or `stop_check`. The names are
    /// sent to Wikipedia and MusicBrainz: only when the user asks. Very slow.
    pub fn check_names(&self) -> Res<()> {
        let me = self.check.fetch_add(1, Ordering::SeqCst) + 1;
        let mut queue = self.to_check();
        let all: Vec<String> = queue.iter().map(|(_, n)| n.clone()).collect();
        for (name, s) in online::check_names(&all) {
            queue.retain(|(_, q)| *q != name);
            self.checked(name, s);
        }
        self.keep_names(&self.lock());
        let mut result = Ok(());
        for (n, (m, name)) in queue.iter().enumerate() {
            if self.check.load(Ordering::SeqCst) != me {
                break;
            }
            match online::check_name(*m, name) {
                Ok(s) => self.checked(name.clone(), s),
                Err(e) => {
                    let left = queue.len() - n;
                    result = Err(format!("The check stopped with {left} names left: {e}. Press Check again later to go on.").into());
                    break;
                }
            }
            if n % 10 == 9 {
                self.keep_names(&self.lock());
            }
        }
        self.keep_names(&self.lock());
        result
    }

    pub fn stop_check(&self) {
        self.check.fetch_add(1, Ordering::SeqCst);
    }

    /// Other spellings found, to be answered with `pick_spelling`.
    pub fn found_spellings(&self) -> Vec<Spelt> {
        self.lock().spelt.clone()
    }

    pub fn pick_spelling(&self, found: Spelt, use_online: bool) {
        let mut i = self.lock();
        let before = i.spelt.len();
        i.spelt.retain(|s| *s != found);
        if i.spelt.len() < before {
            i.known.pick(&found.name, if use_online { &found.online } else { &found.name });
            self.keep_names(&i);
        }
    }

    /// Files in the folder with a name the user has picked another spelling
    /// for.
    pub fn respell_count(&self) -> u32 {
        let i = self.lock();
        i.editor.respelled(&i.known).len() as u32
    }

    /// Write the picked spellings into them. Slow.
    pub fn respell(&self) -> Res<Saved> {
        let _alone = self.working_alone();
        let changes = {
            let i = self.lock();
            i.no_edits()?;
            i.editor.respelled(&i.known)
        };
        if changes.is_empty() {
            return Err("No file here has one of these names.".into());
        }
        self.write(changes, Written::Edit("Spelling of names".into()))
    }

    // ── Settings ──────────────────────────────────────────────────────────────

    pub fn options(&self) -> Options {
        let s = &self.lock().settings;
        Options {
            light: s.light,
            splits: s.splits().into_iter().map(|x| NameSplit { text: x.text, label: x.label, on: x.on, own: x.own }).collect(),
            joiners: s.joiners().into_iter().map(|(text, label)| NameJoiner { text, label }).collect(),
            name_separator: s.name_separator.clone(),
            tidy_names: s.tidy_names,
            name_hints: s.name_hints,
            show_suggestions: s.show_suggestions,
            video_direct: s.video_direct,
            mend: s.mend,
            cover_language: s.cover_language.to_string(),
            imdb_in_name: s.imdb_in_name,
            tmdb_key: s.tmdb_key.clone(),
            volume: s.volume.unwrap_or(1.0),
            look_for_updates: s.look_for_updates,
            preview_updates: s.preview_updates,
        }
    }

    /// Let this separate names, or no longer; one of the user's own is gone
    /// then.
    pub fn set_split(&self, text: String, on: bool) -> Res<()> {
        let mut i = self.lock();
        i.settings.set_split(&text, on)?;
        self.settings_changed(i);
        Ok(())
    }

    /// `joiners` and `splits` are only for reading.
    pub fn set_options(&self, o: Options) {
        let mut i = self.lock();
        let s = &mut i.settings;
        s.light = o.light;
        s.name_separator = o.name_separator;
        s.tidy_names = o.tidy_names;
        s.name_hints = o.name_hints;
        s.show_suggestions = o.show_suggestions;
        s.video_direct = o.video_direct;
        s.mend = o.mend;
        s.cover_language = language(&o.cover_language);
        s.imdb_in_name = o.imdb_in_name;
        s.tmdb_key = o.tmdb_key.trim().into();
        s.volume = Some(o.volume.clamp(0.0, 1.0));
        s.look_for_updates = o.look_for_updates;
        if s.preview_updates != o.preview_updates {
            (s.preview_updates, s.last_look) = (o.preview_updates, 0);
        }
        self.settings_changed(i);
    }

    /// Every option as it first was; folders and the TMDB key stay.
    pub fn reset_options(&self) {
        let mut i = self.lock();
        i.settings.reset();
        i.settings.video_direct = true;
        self.settings_changed(i);
    }

    // ── Newer versions ────────────────────────────────────────────────────────

    /// A newer version of the app, if there is one. When the user didn't ask,
    /// it looks once a day at most, if that is wanted. Slow.
    pub fn look_for_update(&self, asked: bool) -> Res<Option<NewVersion>> {
        let previews = {
            let i = self.lock();
            if !asked && !update::due(&i.settings) {
                return Ok(None);
            }
            i.settings.preview_updates
        };
        let result = update::look(update::Package::Apk, previews);
        let mut i = self.lock();
        let found = update::found(&mut i.settings, asked, result).map_err(|e| format!("Can't look for new versions: {e}."))?;
        self.keep_settings(&i);
        i.update = found;
        Ok(i.update.as_ref().map(|u| NewVersion { label: u.version.label(), page: u.page() }))
    }

    /// Load the version that was found into `folder`, which is emptied first.
    /// Returns the APK. Slow; `working` tells the bytes.
    pub fn download_update(&self, folder: String) -> Res<String> {
        let _alone = self.working_alone();
        let (new, progress) = {
            let mut i = self.lock();
            // Android closes the app to replace it.
            if i.editor.dirty() {
                return Err(Trouble::Unsaved);
            }
            i.progress = Arc::default();
            (i.update.clone().ok_or("There is no new version.")?, i.progress.clone())
        };
        self.stop_update.store(false, Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(&folder);
        Ok(text(&update::download(&new, Path::new(&folder), &progress, &self.stop_update)?))
    }

    pub fn stop_update(&self) {
        self.stop_update.store(true, Ordering::Relaxed);
    }

    /// The user doesn't want the version that was found.
    pub fn skip_update(&self) {
        let mut i = self.lock();
        if let Some(u) = i.update.take() {
            i.settings.skipped_version = u.tag;
            self.keep_settings(&i);
        }
    }

    /// Folders opened before, newest first.
    pub fn recent_folders(&self, file_type: FileType) -> Vec<String> {
        self.lock().settings.folders(file_type.into()).iter().map(|p| text(p)).collect()
    }

    pub fn forget_folder(&self, file_type: FileType, folder: String) {
        let mut i = self.lock();
        i.settings.forget(file_type.into(), Path::new(&folder));
        self.keep_settings(&i);
    }
}

impl Session {
    fn settings_changed(&self, mut i: MutexGuard<'_, Inner>) {
        i.use_settings();
        self.keep_settings(&i);
        // What is shown follows the new names style.
        i.editor.refresh();
    }

    /// Names not checked online yet, nor waiting for the user's pick.
    fn to_check(&self) -> Vec<(Mode, String)> {
        let i = self.lock();
        let mut all = i.known.unchecked();
        all.retain(|(_, n)| !i.spelt.iter().any(|s| s.name == *n));
        all
    }

    fn checked(&self, name: String, s: Spelling) {
        let mut i = self.lock();
        match s {
            Spelling::Right => i.known.set(&name, State::Right),
            Spelling::Unknown => i.known.set(&name, State::Unknown),
            Spelling::Other(online) => i.spelt.push(Spelt { name, online }),
            Spelling::Later => {}
        }
    }
}
