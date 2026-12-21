//! The app's state and what each message does to it. No drawing here.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use iced::keyboard::{self, Modifiers};
use iced::widget::{image, text_editor};
use iced::{mouse, window, Subscription, Task};
use tagsmith_core::edit::{self, Change, Outcome, FRONT_COVER};
use tagsmith_core::folder::{self, Entry, FieldOrder, Filters, Progress};
use tagsmith_core::{names, watch, Field, Value};

use crate::form::{shared, Mode, Shared};
use crate::settings::{covers_dir, Settings};
use crate::theme;

/// Undo steps kept.
const UNDO: usize = 30;
/// The per-song list in the form stops here (one input pair per file).
pub const MAX_ROWS: usize = 200;
/// Files compared to tell whether the selection shares one cover.
const COVERS_COMPARED: usize = 40;

#[derive(Debug, Clone)]
pub enum Message {
    PickFolder,
    Open(PathBuf),
    Scanned(PathBuf, Result<Vec<Entry>, String>),
    FolderChanged,
    WatchFailed(String),

    SetMode(Mode),
    FilterBy(Field),
    SearchNames(String),
    NameClicked(String),
    AddSimilar,
    ClearNames,
    DropFilter(Field),
    RenameTo(String),
    Rename,

    Search(String),
    SortBy(Field),
    RowClicked(usize),
    SelectAll,
    TableScrolled(f32),
    /// A divider in the header was pressed: the column left of it, and how many
    /// pixels a width of 1 is.
    ResizeColumn(usize, f32),
    ResizeTo(f32),
    ResizeDone,
    ResetColumns,
    NamesScrolled(f32),

    Edit(Field, String),
    ClearField(Field),
    RevertField(Field),
    EditRow(PathBuf, Field, String),
    NumberRows,
    Description(text_editor::Action),
    ToggleMore,
    PickCover,
    CoverPicked(Result<(PathBuf, Vec<u8>), String>),
    RemoveCover,
    RevertCover,
    WholeAlbum(bool),
    CoverLoaded(u64, Option<image::Handle>, bool),

    Save,
    Saved(Written, Outcome),
    Undo,
    Discard,
    /// The unsaved-changes dialog: save, then go on / drop the edits, go on / stay.
    SaveAndGo,
    DiscardAndGo,
    Stay,

    ToggleTheme,
    CloseNote,
    CloseFailed,
    Modifiers(Modifiers),
    Dropped(PathBuf),
    Tick,
    CloseWindow,
    Nothing,
}

/// What a finished write was.
#[derive(Debug, Clone)]
pub enum Written {
    Edit(String),
    /// With what it was to restore, to keep the files that failed.
    Undo(String, Vec<Change>),
}

#[derive(Debug, Clone)]
pub enum CoverEdit {
    Set(PathBuf, image::Handle),
    Remove,
}

/// The one background job. Scans and writes never overlap, so a scan can't
/// bring back tags from before a save.
#[derive(Debug, Clone)]
pub struct Job {
    pub label: &'static str,
    /// Re-reading after a change: nothing to show.
    pub quiet: bool,
    pub progress: Arc<Progress>,
}

/// A column divider being dragged.
#[derive(Debug, Clone)]
pub struct Drag {
    pub column: usize,
    scale: f32,
    from: Option<f32>,
    widths: Vec<f32>,
}

/// Columns can't get narrower than this (pixels).
const MIN_COLUMN: f32 = 36.0;

pub struct App {
    pub settings: Settings,
    pub folder: Option<PathBuf>,
    pub entries: Vec<Entry>,
    pub mode: Mode,
    pub modifiers: Modifiers,

    // Left: names of one field.
    pub filter_field: Field,
    pub filters: Filters,
    pub name_search: String,
    /// All names of `filter_field`, with counts; `names_shown` = those matching
    /// the search.
    names: Vec<(String, usize)>,
    pub names_shown: Vec<(String, usize)>,
    name_anchor: Option<String>,
    pub rename_to: String,
    rename_typed: bool,
    /// Files a rename would change.
    pub rename_count: usize,
    pub names_offset: f32,

    // Middle: files (indices into `entries`).
    pub query: String,
    pub sort: Option<(Field, bool)>,
    pub shown: Vec<usize>,
    pub selected: BTreeSet<PathBuf>,
    anchor: Option<PathBuf>,
    pub table_offset: f32,
    pub drag: Option<Drag>,

    // Right: the form for the selected files.
    pub form: Vec<(Field, Shared)>,
    pub edits: BTreeMap<FieldOrder, String>,
    pub row_edits: BTreeMap<(PathBuf, FieldOrder), String>,
    pub description: text_editor::Content,
    pub more: bool,
    pub cover: Option<image::Handle>,
    pub covers_differ: bool,
    cover_token: u64,
    pub cover_edit: Option<CoverEdit>,
    pub whole_album: bool,

    pub job: Option<Job>,
    rescan: bool,
    /// What to do when the running job ends / when the dialog is answered.
    after: Option<Box<Message>>,
    pub asking: Option<Box<Message>>,
    pub undo: Vec<(String, Vec<Change>)>,
    pub note: Option<(String, bool)>,
    pub failed: Vec<(PathBuf, String)>,
    covers: PathBuf,
}

pub fn count(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| format!("Something went wrong: {e}"))
}

impl App {
    pub fn new(settings: Settings) -> App {
        theme::set_dark(!settings.light);
        App {
            settings,
            folder: None,
            entries: Vec::new(),
            mode: Mode::Music,
            modifiers: Modifiers::default(),
            filter_field: Field::Composers,
            filters: Filters::new(),
            name_search: String::new(),
            names: Vec::new(),
            names_shown: Vec::new(),
            name_anchor: None,
            rename_to: String::new(),
            rename_typed: false,
            rename_count: 0,
            names_offset: 0.0,
            query: String::new(),
            sort: None,
            shown: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            table_offset: 0.0,
            drag: None,
            form: Vec::new(),
            edits: BTreeMap::new(),
            row_edits: BTreeMap::new(),
            description: text_editor::Content::new(),
            more: false,
            cover: None,
            covers_differ: false,
            cover_token: 0,
            cover_edit: None,
            whole_album: false,
            job: None,
            rescan: false,
            after: None,
            asking: None,
            undo: Vec::new(),
            note: None,
            failed: Vec::new(),
            covers: covers_dir(),
        }
    }

    pub fn title(&self) -> String {
        match &self.folder {
            Some(f) => format!("{} — Halo Tagsmith", folder_name(f)),
            None => "Halo Tagsmith".into(),
        }
    }

    pub fn dirty(&self) -> bool {
        !self.edits.is_empty() || !self.row_edits.is_empty() || self.cover_edit.is_some()
    }

    pub fn chosen(&self) -> Option<&BTreeSet<String>> {
        self.filters.get(&FieldOrder(self.filter_field)).filter(|c| !c.is_empty())
    }

    /// Relative widths of the file list's columns.
    pub fn widths(&self) -> Vec<f32> {
        let columns = self.mode.columns();
        let saved = match self.mode {
            Mode::Music => &self.settings.music_columns,
            Mode::Books => &self.settings.book_columns,
        };
        let usable = saved.len() == columns.len() && saved.iter().all(|w| w.is_finite() && *w > 0.0);
        if usable { saved.clone() } else { columns.iter().map(|(_, w)| *w).collect() }
    }

    fn set_widths(&mut self, widths: Vec<f32>) {
        match self.mode {
            Mode::Music => self.settings.music_columns = widths,
            Mode::Books => self.settings.book_columns = widths,
        }
    }

    /// The selected files, in table order.
    pub fn targets(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().map(|i| &self.entries[*i]).filter(|e| self.selected.contains(&e.path))
    }

    pub fn books(&self) -> usize {
        self.entries.iter().filter(|e| e.is_book()).count()
    }

    // ── Update ────────────────────────────────────────────────────────────────

    pub fn update(&mut self, message: Message) -> Task<Message> {
        // Typed edits belong to the files selected now: before those change,
        // ask what to do with them.
        if self.dirty() && moves_on(&message) {
            self.asking = Some(Box::new(message));
            return Task::none();
        }
        match message {
            Message::Nothing => {}
            Message::Tick => {}
            Message::Modifiers(m) => self.modifiers = m,

            // ── Folder ──
            Message::PickFolder => {
                let start = self.folder.clone().or_else(|| self.settings.recent.first().cloned());
                return Task::perform(
                    async move {
                        let mut d = rfd::AsyncFileDialog::new().set_title("Open a music or audiobook folder");
                        if let Some(s) = start {
                            d = d.set_directory(s);
                        }
                        d.pick_folder().await.map(|f| f.path().to_path_buf())
                    },
                    |f| f.map_or(Message::Nothing, Message::Open),
                );
            }
            Message::Open(path) => {
                if self.job.as_ref().is_some_and(|j| j.label != "Reading") {
                    self.after = Some(Box::new(Message::Open(path)));
                    return Task::none();
                }
                let settings = std::mem::take(&mut self.settings);
                let covers = self.covers.clone();
                let modifiers = self.modifiers;
                *self = App { covers, modifiers, ..App::new(settings) };
                self.folder = Some(path);
                return self.scan(false);
            }
            Message::Scanned(root, result) => {
                if self.folder.as_ref() != Some(&root) {
                    return Task::none(); // Another folder was opened meanwhile.
                }
                let first = self.job.as_ref().is_some_and(|j| !j.quiet);
                self.job = None;
                match result {
                    Ok(entries) => {
                        self.entries = entries;
                        if first {
                            self.settings.opened(&root);
                            self.settings.save();
                            // A folder of only audiobooks opens as audiobooks.
                            let books = self.books();
                            if books > 0 && books == self.entries.len() {
                                self.set_mode(Mode::Books);
                            }
                        }
                    }
                    Err(e) => {
                        self.note = Some((e, true));
                        if first {
                            self.settings.recent.retain(|r| *r != root);
                            self.settings.save();
                            self.folder = None;
                        }
                    }
                }
                let load = self.refresh();
                return Task::batch([load, self.next_job()]);
            }
            Message::FolderChanged => {
                self.rescan = true;
                return self.next_job();
            }
            Message::WatchFailed(e) => {
                self.note = Some((format!("Changes made outside Tagsmith won't show up by themselves: {e}"), true));
            }

            // ── Names ──
            Message::SetMode(m) => {
                self.set_mode(m);
                return self.refresh();
            }
            Message::FilterBy(f) => {
                self.filter_field = f;
                self.name_search.clear();
                self.name_anchor = None;
                self.rename_typed = false;
                self.names_offset = 0.0;
                self.refresh_names();
            }
            Message::SearchNames(s) => {
                self.name_search = s;
                self.search_names();
            }
            Message::NameClicked(name) => {
                let range = self.modifiers.shift().then(|| self.name_range(&name)).flatten();
                let chosen = self.filters.entry(FieldOrder(self.filter_field)).or_default();
                match range {
                    Some(r) => chosen.extend(r),
                    None => {
                        if !chosen.remove(&name) {
                            chosen.insert(name.clone());
                        }
                    }
                }
                self.name_anchor = Some(name);
                self.rename_typed = false;
                return self.refresh();
            }
            Message::AddSimilar => {
                let Some(chosen) = self.chosen().cloned() else { return Task::none() };
                let more: Vec<String> = self
                    .names
                    .iter()
                    .map(|(n, _)| n)
                    .filter(|n| !chosen.contains(*n) && chosen.iter().any(|c| names::alike(c, n)))
                    .cloned()
                    .collect();
                if more.is_empty() {
                    self.note = Some(("No similar names found.".into(), false));
                }
                self.filters.entry(FieldOrder(self.filter_field)).or_default().extend(more);
                self.rename_typed = false;
                return self.refresh();
            }
            Message::ClearNames => return self.update(Message::DropFilter(self.filter_field)),
            Message::DropFilter(f) => {
                self.filters.remove(&FieldOrder(f));
                self.rename_typed = false;
                return self.refresh();
            }
            Message::RenameTo(s) => {
                self.rename_to = s;
                self.rename_typed = true;
                self.rename_count = self.rename_changes().len();
            }
            Message::Rename => {
                let changes = self.rename_changes();
                if changes.is_empty() {
                    return Task::none();
                }
                if let Err(e) = check_all(&changes) {
                    self.note = Some((e, true));
                    return Task::none();
                }
                let what = format!("{} → {}", self.mode.label(self.filter_field), self.rename_to.trim());
                return self.write(changes, Written::Edit(what), Message::Rename);
            }

            // ── Files ──
            Message::Search(q) => {
                self.query = q;
                return self.refresh();
            }
            Message::SortBy(f) => {
                self.sort = match self.sort {
                    Some((s, false)) if s == f => Some((f, true)),
                    Some((s, true)) if s == f => None,
                    _ => Some((f, false)),
                };
                self.refresh_files();
            }
            Message::RowClicked(i) => {
                let Some(path) = self.shown.get(i).map(|e| self.entries[*e].path.clone()) else {
                    return Task::none();
                };
                let at = |p: &PathBuf| self.shown.iter().position(|e| self.entries[*e].path == *p);
                let from = self.anchor.as_ref().filter(|_| self.modifiers.shift()).and_then(at);
                if let Some(from) = from {
                    let range = &self.shown[from.min(i)..=from.max(i)];
                    let range: Vec<PathBuf> = range.iter().map(|e| self.entries[*e].path.clone()).collect();
                    if !self.modifiers.command() {
                        self.selected.clear();
                    }
                    self.selected.extend(range);
                } else {
                    if self.modifiers.command() {
                        if !self.selected.remove(&path) {
                            self.selected.insert(path.clone());
                        }
                    } else {
                        self.selected = BTreeSet::from([path.clone()]);
                    }
                    self.anchor = Some(path);
                }
                return self.refresh_form();
            }
            Message::SelectAll => {
                self.selected = self.shown.iter().map(|i| self.entries[*i].path.clone()).collect();
                return self.refresh_form();
            }
            Message::TableScrolled(y) => self.table_offset = y,
            Message::ResizeColumn(column, scale) => {
                self.drag = Some(Drag { column, scale, from: None, widths: self.widths() });
            }
            Message::ResizeTo(x) => {
                let Some(d) = &mut self.drag else { return Task::none() };
                let from = *d.from.get_or_insert(x);
                // What one column gains, its neighbour gives: the list always
                // fits the window.
                let (a, b) = (d.widths[d.column], d.widths[d.column + 1]);
                let min = (MIN_COLUMN / d.scale).min(a).min(b);
                let by = ((x - from) / d.scale).clamp(min - a, b - min);
                let mut widths = d.widths.clone();
                widths[d.column] = a + by;
                widths[d.column + 1] = b - by;
                self.set_widths(widths);
            }
            Message::ResizeDone => {
                self.drag = None;
                self.settings.save();
            }
            Message::ResetColumns => {
                self.drag = None;
                self.set_widths(Vec::new());
                self.settings.save();
            }
            Message::NamesScrolled(y) => self.names_offset = y,

            // ── Form ──
            Message::Edit(f, text) => {
                let unchanged = match self.shared(f) {
                    Shared::Same(s) => s == text,
                    // Emptied again after typing: leave the files' own values.
                    // Clearing them all is its own button.
                    Shared::Mixed => text.is_empty(),
                };
                match unchanged {
                    true => self.edits.remove(&FieldOrder(f)),
                    false => self.edits.insert(FieldOrder(f), text),
                };
            }
            Message::ClearField(f) => {
                if self.shared(f) != Shared::Same(String::new()) {
                    self.edits.insert(FieldOrder(f), String::new());
                }
                if f == Field::Description {
                    self.description = text_editor::Content::new();
                }
            }
            Message::RevertField(f) => {
                self.edits.remove(&FieldOrder(f));
                if f == Field::Description {
                    self.reset_description();
                }
            }
            Message::Description(action) => {
                let edit = action.is_edit();
                self.description.perform(action);
                if edit {
                    let text = self.description.text();
                    return self.update(Message::Edit(Field::Description, text.trim_end().to_string()));
                }
            }
            Message::EditRow(path, f, text) => self.edit_row(path, f, text),
            Message::NumberRows => {
                let paths: Vec<PathBuf> = self.targets().take(MAX_ROWS).map(|e| e.path.clone()).collect();
                for (i, p) in paths.into_iter().enumerate() {
                    self.edit_row(p, Field::Track, (i + 1).to_string());
                }
            }
            Message::ToggleMore => self.more = !self.more,
            Message::PickCover => {
                let covers = self.covers.clone();
                let start = self.targets().next().and_then(|e| e.path.parent()).map(Path::to_path_buf);
                return Task::perform(
                    async move {
                        let mut d = rfd::AsyncFileDialog::new()
                            .set_title("Choose a cover")
                            .add_filter("Pictures", &["jpg", "jpeg", "png"]);
                        if let Some(s) = start {
                            d = d.set_directory(s);
                        }
                        let file = d.pick_file().await?.path().to_path_buf();
                        Some(blocking(move || edit::stage_cover(&file, &covers)).await.and_then(|r| r))
                    },
                    |r| r.map_or(Message::Nothing, Message::CoverPicked),
                );
            }
            Message::CoverPicked(Ok((file, data))) => {
                if !self.selected.is_empty() {
                    self.cover_edit = Some(CoverEdit::Set(file, image::Handle::from_bytes(data)));
                }
            }
            Message::CoverPicked(Err(e)) => self.note = Some((e, true)),
            Message::RemoveCover => self.cover_edit = Some(CoverEdit::Remove),
            Message::RevertCover => self.cover_edit = None,
            Message::WholeAlbum(on) => self.whole_album = on,
            Message::CoverLoaded(token, cover, differ) => {
                if token == self.cover_token {
                    self.cover = cover;
                    self.covers_differ = differ;
                }
            }
            Message::Dropped(path) => {
                if path.is_dir() {
                    return self.update(Message::Open(path));
                }
                if self.selected.is_empty() {
                    return Task::none();
                }
                return self.update(Message::CoverPicked(edit::stage_cover(&path, &self.covers)));
            }

            // ── Saving ──
            Message::Save => {
                if !self.dirty() {
                    return Task::none();
                }
                match self.changes().and_then(|c| check_all(&c).map(|()| c)) {
                    Ok(c) => {
                        let what = format!("Edit of {}", count(c.len()));
                        return self.write(c, Written::Edit(what), Message::Save);
                    }
                    Err(e) => {
                        self.after = None;
                        self.note = Some((e, true));
                    }
                }
            }
            Message::Undo => {
                if self.job.is_some() {
                    self.after = Some(Box::new(Message::Undo));
                    return Task::none();
                }
                if let Some((what, changes)) = self.undo.pop() {
                    return self.write(changes.clone(), Written::Undo(what, changes), Message::Undo);
                }
            }
            Message::Saved(written, outcome) => {
                self.job = None;
                let done = outcome.undo.len();
                let failed: HashSet<PathBuf> = outcome.failed.iter().map(|(p, _)| p.clone()).collect();
                match written {
                    Written::Edit(what) => {
                        if done > 0 {
                            self.undo.push((what, outcome.undo));
                            if self.undo.len() > UNDO {
                                self.undo.remove(0);
                            }
                        }
                        // The edits stay when something failed, to try again.
                        if failed.is_empty() {
                            self.discard();
                        } else {
                            self.after = None;
                        }
                        self.note = Some((format!("Saved {}.", count(done)), false));
                    }
                    Written::Undo(what, mut changes) => {
                        changes.retain(|c| failed.contains(&c.path));
                        if !changes.is_empty() {
                            self.undo.push((what, changes));
                        }
                        self.note = Some((format!("Restored {}.", count(done)), false));
                    }
                }
                self.failed = outcome.failed;
                self.rename_typed = false;
                self.rescan = true;
                return self.next_job();
            }
            Message::Discard => self.discard(),
            Message::SaveAndGo => {
                self.after = self.asking.take();
                return self.update(Message::Save);
            }
            Message::DiscardAndGo => {
                self.discard();
                if let Some(m) = self.asking.take() {
                    return self.update(*m);
                }
            }
            Message::Stay => self.asking = None,

            // ── Window ──
            Message::ToggleTheme => {
                self.settings.light = !self.settings.light;
                theme::set_dark(!self.settings.light);
                self.settings.save();
            }
            Message::CloseNote => self.note = None,
            Message::CloseFailed => self.failed.clear(),
            Message::CloseWindow => {
                // Never quit in the middle of writing files.
                if self.job.as_ref().is_some_and(|j| j.label != "Reading") {
                    self.after = Some(Box::new(Message::CloseWindow));
                    return Task::none();
                }
                let _ = std::fs::remove_dir_all(&self.covers);
                return iced::exit();
            }
        }
        Task::none()
    }

    fn set_mode(&mut self, m: Mode) {
        self.mode = m;
        self.filter_field = m.filters()[0].field;
        self.filters.clear();
        self.name_search.clear();
        self.name_anchor = None;
        self.rename_typed = false;
        self.sort = None;
        self.selected.clear();
        self.names_offset = 0.0;
        self.table_offset = 0.0;
    }

    // ── Jobs ──────────────────────────────────────────────────────────────────

    /// A job ended or a change came in: start what is waiting.
    fn next_job(&mut self) -> Task<Message> {
        if self.job.is_some() || self.folder.is_none() {
            return Task::none();
        }
        if self.rescan {
            self.rescan = false;
            return self.scan(true);
        }
        match self.after.take() {
            Some(m) => self.update(*m),
            None => Task::none(),
        }
    }

    fn scan(&mut self, quiet: bool) -> Task<Message> {
        let Some(root) = self.folder.clone() else { return Task::none() };
        let progress = Arc::new(Progress::default());
        self.job = Some(Job { label: "Reading", quiet, progress: progress.clone() });
        let known = self.entries.clone();
        let r = root.clone();
        Task::perform(blocking(move || folder::scan(&r, &known, &progress)), move |result| {
            Message::Scanned(root.clone(), result.and_then(|r| r))
        })
    }

    /// Write `changes`, or do `again` once the running job is over.
    fn write(&mut self, changes: Vec<Change>, written: Written, again: Message) -> Task<Message> {
        if self.job.is_some() {
            // `after` may hold what follows this save: keep that instead of
            // losing it, by going on from the save itself.
            let next = self.after.take().map(|m| *m);
            self.after = Some(Box::new(match next {
                Some(m) => {
                    self.asking = Some(Box::new(m));
                    Message::SaveAndGo
                }
                None => again,
            }));
            return Task::none();
        }
        let progress = Arc::new(Progress::default());
        let label = if matches!(written, Written::Undo(..)) { "Restoring" } else { "Saving" };
        self.job = Some(Job { label, quiet: false, progress: progress.clone() });
        let covers = self.covers.clone();
        let paths: Vec<PathBuf> = changes.iter().map(|c| c.path.clone()).collect();
        Task::perform(blocking(move || edit::apply(&changes, &covers, &progress)), move |r| {
            let outcome = r.unwrap_or_else(|e| Outcome {
                undo: Vec::new(),
                failed: paths.iter().map(|p| (p.clone(), e.clone())).collect(),
            });
            Message::Saved(written.clone(), outcome)
        })
    }

    /// What Save writes.
    pub fn changes(&self) -> Result<Vec<Change>, String> {
        let mut common = Vec::new();
        for (f, text) in &self.edits {
            common.push((f.0, names::from_text(f.0, text)?));
        }
        let mut out: Vec<Change> = Vec::new();
        for e in self.targets() {
            let mut fields = common.clone();
            for f in [Field::Track, Field::Title] {
                if let Some(text) = self.row_edits.get(&(e.path.clone(), FieldOrder(f))) {
                    fields.push((f, names::from_text(f, text)?));
                }
            }
            out.push(Change { path: e.path.clone(), fields });
        }
        if let Some(c) = &self.cover_edit {
            let pictures = match c {
                CoverEdit::Set(file, _) => vec![(file.to_string_lossy().into_owned(), FRONT_COVER)],
                CoverEdit::Remove => Vec::new(),
            };
            for c in &mut out {
                c.fields.push((Field::Cover, Value::Pictures(pictures.clone())));
            }
            for path in self.album_mates() {
                out.push(Change { path, fields: vec![(Field::Cover, Value::Pictures(pictures.clone()))] });
            }
        }
        out.retain(|c| !c.fields.is_empty());
        Ok(out)
    }

    /// The other files of the selected files' albums, when the cover is for the
    /// whole album.
    pub fn album_mates(&self) -> Vec<PathBuf> {
        if !self.whole_album {
            return Vec::new();
        }
        let albums: HashSet<_> = self.targets().filter_map(Entry::album_key).collect();
        let mates = self.entries.iter().filter(|e| {
            !self.selected.contains(&e.path) && e.error.is_none() && e.album_key().is_some_and(|k| albums.contains(&k))
        });
        mates.map(|e| e.path.clone()).collect()
    }

    fn rename_changes(&self) -> Vec<Change> {
        let Some(chosen) = self.chosen() else { return Vec::new() };
        let f = self.filter_field;
        let files = self.shown.iter().map(|i| &self.entries[*i]);
        files
            .filter_map(|e| {
                let v = names::rename(&e.tags, f, chosen, &self.rename_to)?;
                Some(Change { path: e.path.clone(), fields: vec![(f, v)] })
            })
            .collect()
    }

    fn discard(&mut self) {
        self.edits.clear();
        self.row_edits.clear();
        self.cover_edit = None;
        self.reset_description();
    }

    fn edit_row(&mut self, path: PathBuf, f: Field, text: String) {
        let Some(e) = self.entries.iter().find(|e| e.path == path) else { return };
        let same = names::to_text(&e.tags.get(f)) == text;
        let key = (path, FieldOrder(f));
        match same {
            true => self.row_edits.remove(&key),
            false => self.row_edits.insert(key, text),
        };
    }

    // ── What is shown ─────────────────────────────────────────────────────────

    fn in_mode(&self, e: &Entry) -> bool {
        e.is_book() == (self.mode == Mode::Books)
    }

    fn refresh(&mut self) -> Task<Message> {
        // Names that no file has any more (just renamed) can't be unticked.
        let mut filters = std::mem::take(&mut self.filters);
        for (f, chosen) in &mut filters {
            let have: HashSet<String> = folder::facet(self.entries.iter().filter(|e| self.in_mode(e)), f.0)
                .into_iter()
                .map(|(n, _)| n)
                .collect();
            chosen.retain(|c| have.contains(c));
        }
        filters.retain(|_, c| !c.is_empty());
        self.filters = filters;
        self.refresh_files();
        self.refresh_names();
        let shown: HashSet<&PathBuf> = self.shown.iter().map(|i| &self.entries[*i].path).collect();
        self.selected.retain(|p| shown.contains(p));
        if self.selected.is_empty() && self.dirty() {
            self.discard();
            self.note = Some(("The files you were editing are gone, so the edits were dropped.".into(), true));
        }
        self.row_edits.retain(|(p, _), _| self.selected.contains(p));
        self.refresh_form()
    }

    fn refresh_files(&mut self) {
        let query = self.query.to_lowercase();
        let mut shown: Vec<usize> = (0..self.entries.len())
            .filter(|i| {
                let e = &self.entries[*i];
                self.in_mode(e) && folder::passes(e, &self.filters, None) && folder::matches(e, &query)
            })
            .collect();
        if let Some((f, down)) = self.sort {
            // Empty values last, numbers as numbers.
            shown.sort_by_cached_key(|i| {
                let v = self.entries[*i].tags.get(f);
                let text = names::to_text(&v).to_lowercase();
                let n = if let Value::Number(Some(n)) = v { n } else { 0 };
                (text.is_empty() != down, n, text)
            });
            if down {
                shown.reverse();
            }
        }
        self.shown = shown;
    }

    fn refresh_names(&mut self) {
        let f = self.filter_field;
        let query = self.query.to_lowercase();
        // This field's own ticks don't hide its other names.
        let files = self
            .entries
            .iter()
            .filter(|e| self.in_mode(e) && folder::passes(e, &self.filters, Some(f)) && folder::matches(e, &query));
        self.names = folder::facet(files, f);
        self.search_names();
        if !self.rename_typed {
            // Suggest the most used of the ticked spellings.
            let chosen = self.chosen().cloned().unwrap_or_default();
            let best = self.names.iter().filter(|(n, _)| !n.is_empty() && chosen.contains(n)).max_by_key(|(_, c)| *c);
            self.rename_to = best.map(|(n, _)| n.clone()).unwrap_or_default();
        }
        self.rename_count = self.rename_changes().len();
    }

    fn search_names(&mut self) {
        let q = self.name_search.trim().to_lowercase();
        let key = names::key(&q);
        let hit = |n: &str| q.is_empty() || n.to_lowercase().contains(&q) || !key.is_empty() && names::key(n).contains(&key);
        self.names_shown = self.names.iter().filter(|(n, _)| hit(n)).cloned().collect();
    }

    fn name_range(&self, to: &str) -> Option<Vec<String>> {
        let at = |n: &str| self.names_shown.iter().position(|(m, _)| m == n);
        let (a, b) = (at(self.name_anchor.as_deref()?)?, at(to)?);
        Some(self.names_shown[a.min(b)..=a.max(b)].iter().map(|(n, _)| n.clone()).collect())
    }

    pub fn shared(&self, f: Field) -> Shared {
        self.form.iter().find(|(g, _)| *g == f).map_or(Shared::Same(String::new()), |(_, s)| s.clone())
    }

    /// The selection or its files changed: work out the form again.
    fn refresh_form(&mut self) -> Task<Message> {
        self.form = Field::ALL.into_iter().map(|f| (f, shared(self.targets(), f))).collect();
        if !self.edits.contains_key(&FieldOrder(Field::Description)) {
            self.reset_description();
        }
        self.cover_token += 1;
        let token = self.cover_token;
        let paths: Vec<PathBuf> = self.targets().take(COVERS_COMPARED).map(|e| e.path.clone()).collect();
        if paths.is_empty() {
            self.cover = None;
            self.covers_differ = false;
            return Task::none();
        }
        let load = move || {
            let mut covers = paths.iter().map(|p| edit::cover(p));
            let first = covers.next().flatten();
            let id = first.as_ref().map(|c| edit::hash(c));
            let differ = covers.any(|c| c.map(|c| edit::hash(&c)) != id);
            (first.map(image::Handle::from_bytes), differ)
        };
        Task::perform(blocking(load), move |r| {
            let (cover, differ) = r.unwrap_or_default();
            Message::CoverLoaded(token, cover, differ)
        })
    }

    fn reset_description(&mut self) {
        let text = match self.shared(Field::Description) {
            Shared::Same(s) => s,
            Shared::Mixed => String::new(),
        };
        self.description = text_editor::Content::with_text(&text);
    }

    // ── Events ────────────────────────────────────────────────────────────────

    pub fn subscription(&self) -> Subscription<Message> {
        let events = iced::event::listen_with(|event, status, _| match event {
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(m)),
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Character(c), modifiers, .. })
                if modifiers.command() =>
            {
                match c.as_str() {
                    "s" => Some(Message::Save),
                    "o" => Some(Message::PickFolder),
                    // In a text field Ctrl+A selects its text.
                    "a" if status == iced::event::Status::Ignored => Some(Message::SelectAll),
                    _ => None,
                }
            }
            iced::Event::Window(window::Event::FileDropped(p)) => Some(Message::Dropped(p)),
            _ => None,
        });
        let mut all = vec![events, window::close_requests().map(|_| Message::CloseWindow)];
        if let Some(f) = &self.folder {
            all.push(Subscription::run_with(f.clone(), |f| watch_folder(f.clone())));
        }
        if self.drag.is_some() {
            all.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::ResizeTo(position.x)),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::ResizeDone),
                _ => None,
            }));
        }
        if self.job.as_ref().is_some_and(|j| !j.quiet) {
            all.push(iced::time::every(std::time::Duration::from_millis(100)).map(|_| Message::Tick));
        }
        Subscription::batch(all)
    }
}

/// Reports changes under `folder` for as long as it is open.
fn watch_folder(folder: PathBuf) -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(4, async move |mut out| {
        use iced::futures::SinkExt;
        let mut tx = out.clone();
        // A full queue already holds the news.
        let changed = move || tx.try_send(Message::FolderChanged).map_or_else(|e| !e.is_disconnected(), |()| true);
        match blocking(move || watch::start(&folder, changed)).await.and_then(|r| r) {
            Ok(_watch) => iced::futures::future::pending::<()>().await,
            Err(e) => {
                let _ = out.send(Message::WatchFailed(e)).await;
            }
        }
    })
}

/// Does this message change which files the form is about?
fn moves_on(m: &Message) -> bool {
    matches!(
        m,
        Message::Open(_)
            | Message::SetMode(_)
            | Message::NameClicked(_)
            | Message::AddSimilar
            | Message::ClearNames
            | Message::DropFilter(_)
            | Message::Rename
            | Message::Undo
            | Message::Search(_)
            | Message::RowClicked(_)
            | Message::SelectAll
            | Message::CloseWindow
    )
}

/// Refuse the whole save when a value doesn't fit one of the files: better
/// than finding out halfway.
fn check_all(changes: &[Change]) -> Result<(), String> {
    for c in changes {
        for (f, v) in &c.fields {
            edit::check(&c.path, *f, v).map_err(|e| {
                format!("Nothing was saved. {}: {e}", c.path.file_name().unwrap_or_default().to_string_lossy())
            })?;
        }
    }
    Ok(())
}

pub fn folder_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}
