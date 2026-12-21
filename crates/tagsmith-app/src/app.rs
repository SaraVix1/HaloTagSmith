//! The app's state and what each message does to it. No drawing here.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use iced::keyboard::{self, Modifiers};
use iced::widget::{image, text_editor};
use iced::{mouse, window, Subscription, Task};
use tagsmith_core::edit::{self, Change, Outcome, Saving, FRONT_COVER};
use tagsmith_core::folder::{self, Entry, FieldOrder, Filters, Progress};
use tagsmith_core::video::{self, SaveMode, Track, TrackKind};
use tagsmith_core::{names, rename, watch, Field, Value};

use crate::form::{shared, Mode, Shared};
use crate::online::{self, Answer, Ask, Choice, Language};
use crate::player::{self, Player};
use crate::settings::{covers_dir, journals_dir, Settings};
use crate::theme;

/// Undo steps kept.
const UNDO: usize = 30;
/// The per-song list in the form stops here (one input pair per file).
pub const MAX_ROWS: usize = 200;
/// Files compared to tell whether the selection shares one cover.
const COVERS_COMPARED: usize = 40;

#[derive(Debug, Clone)]
pub enum Message {
    /// The start page: a type of files, or back to the choice of types.
    Choose(Option<Mode>),
    Home,
    /// The list of folders over an open folder.
    ShowFolders(bool),
    Forget(Mode, PathBuf),
    PickFolder,
    /// With no type given, it is the one most of the files are.
    Open(PathBuf, Option<Mode>),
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
    /// Ctrl with this key.
    Shortcut(char),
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
    /// Play this file, or pause / go on when it is the loaded one.
    Listen(PathBuf),
    /// The position bar is dragged (seconds) / let go.
    ListenTo(f32),
    ListenFrom,
    // Covers online. The number tells an answer for a closed dialog or an
    // earlier search from the current one.
    OpenOnline,
    /// The dialog for a picture's link; a copied link is filled in.
    OpenLink,
    Copied(Option<String>),
    OnlineTitle(String),
    OnlineBy(String),
    OnlineSearch,
    /// Ask the sources left out as well.
    OnlineMore,
    OnlineLanguage(Language),
    OnlineFound(u64, Answer),
    /// This is the film or album meant: load its pictures. `None` = back.
    OnlineChoose(Option<usize>),
    /// Search, choice, picture.
    OnlineThumb(u64, usize, usize, Option<image::Handle>),
    OnlinePick(usize),
    OnlinePicked(u64, Result<(PathBuf, Vec<u8>), String>),
    /// The TMDB key as typed; saved (and used) by `SaveKey`, empty = none.
    OnlineKey(String),
    SaveKey(String),
    CloseOnline,
    RemoveCover,
    RevertCover,
    WholeAlbum(bool),
    CoverLoaded(u64, Option<image::Handle>, bool),
    EditTrack(u64, String),
    /// Whether track names follow a changed title.
    TracksFollow(bool),
    /// New name of the one selected file, without extension.
    EditFileName(String),
    /// File name = the title.
    FileFromTitle,
    /// Title = the file's name.
    TitleFromFile,
    SaveDirectly(bool),

    // Renaming the files of a book.
    OpenRename,
    RenamePattern(String),
    RenameNumber(usize, String),
    RenameSkip(usize),
    RenameScrolled(f32),
    RenameFiles,
    CloseRename,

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
    Escape,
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

/// Where a link is typed.
pub const LINK_FIELD: &str = "link";

/// The dialog for finding a cover online.
#[derive(Debug, Clone, Default)]
pub struct Online {
    /// Only asks for a picture's link.
    pub link: bool,
    pub title: String,
    pub by: String,
    /// `None` = searching.
    pub found: Option<Vec<Choice>>,
    /// The confirmed one, and its pictures as they come in (`Some(None)` =
    /// there is none).
    pub chosen: Option<usize>,
    pub thumbs: Vec<Option<Option<image::Handle>>>,
    pub error: Option<String>,
    pub more: bool,
    /// The one being loaded.
    pub picking: Option<usize>,
    pub key: String,
    search: u64,
}

/// The dialog for renaming files.
#[derive(Debug, Clone, Default)]
pub struct Renaming {
    /// With the number as typed.
    pub files: Vec<(PathBuf, String)>,
    pub pattern: String,
    /// Each file's new path; empty while the pattern is wrong.
    pub to: Vec<Result<PathBuf, String>>,
    pub error: Option<String>,
    /// How many different books the files are from.
    pub books: usize,
    pub offset: f32,
}

impl Renaming {
    fn numbered(&self) -> Vec<(PathBuf, Option<u32>)> {
        // Chapter numbers have 16 bits in most tag formats.
        self.files.iter().map(|(p, n)| (p.clone(), n.trim().parse::<u16>().ok().map(u32::from))).collect()
    }

    fn work_out(&mut self) {
        self.error = rename::check(&self.pattern).err();
        self.to = match self.error {
            None => rename::plan(&self.numbered(), &self.pattern),
            Some(_) => Vec::new(),
        };
    }

    pub fn problems(&self) -> usize {
        self.to.iter().filter(|t| t.is_err()).count()
    }

    pub fn ready(&self) -> bool {
        self.error.is_none() && !self.files.is_empty() && self.problems() == 0
    }

    pub fn changes(&self) -> Vec<Change> {
        let files = self.numbered().into_iter().zip(&self.to);
        files
            .filter_map(|((path, n), to)| {
                let (n, to) = (n?, to.as_ref().ok()?.clone());
                let title = Value::Text(Some(rename::name(&self.pattern, n)));
                let fields = vec![(Field::Title, title), (Field::Track, Value::Number(Some(n)))];
                Some(Change { path, fields, rename: Some(to), ..Default::default() })
            })
            .collect()
    }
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
    /// The type chosen on the start page.
    pub picked: Option<Mode>,
    /// Opened without a type: choose it by the files.
    guess: bool,
    /// Opened as audiobooks, but no file is marked as one: all audio is.
    all_books: bool,
    pub folders_open: bool,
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
    /// New names of video tracks, by track number.
    pub track_edits: BTreeMap<u64, String>,
    /// See `Message::EditFileName`.
    pub file_edit: Option<String>,
    /// The old title in the other track names changes with the title.
    pub tracks_follow: bool,
    pub renaming: Option<Renaming>,
    pub online: Option<Online>,
    pub player: Player,
    /// Where the position bar is being dragged to.
    pub listen_to: Option<f32>,
    /// The file being saved goes on playing after that.
    listen_again: Option<(PathBuf, Duration, bool)>,
    pub searches: u64,

    pub job: Option<Job>,
    rescan: bool,
    /// What to do when the running job ends / when the dialog is answered.
    after: Option<Box<Message>>,
    pub asking: Option<Box<Message>>,
    pub undo: Vec<(String, Vec<Change>)>,
    pub note: Option<(String, bool)>,
    pub failed: Vec<(PathBuf, String)>,
    covers: PathBuf,
    journals: PathBuf,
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
            picked: None,
            guess: false,
            all_books: false,
            folders_open: false,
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
            track_edits: BTreeMap::new(),
            file_edit: None,
            tracks_follow: true,
            renaming: None,
            online: None,
            player: Player::default(),
            listen_to: None,
            listen_again: None,
            searches: 0,
            job: None,
            rescan: false,
            after: None,
            asking: None,
            undo: Vec::new(),
            note: None,
            failed: Vec::new(),
            covers: covers_dir(),
            journals: journals_dir(),
        }
    }

    /// At start: finish what a crash during a video save left behind.
    pub fn recover(&mut self) {
        let all = video::recover(&self.journals);
        let bad = all.iter().find_map(|(p, r)| r.as_ref().err().map(|e| (p, e)));
        self.note = match (bad, all.first()) {
            (Some((p, e)), _) => {
                Some((format!("Saving {} was cut off, and its old tags couldn't be put back: {e}", folder_name(p)), true))
            }
            (None, Some((p, _))) => Some((format!("Saving {} was cut off; its old tags are back.", folder_name(p)), false)),
            _ => None,
        };
    }

    /// A fresh state that keeps what belongs to the run, not the folder.
    fn reset(&mut self) {
        let settings = std::mem::take(&mut self.settings);
        let (covers, journals) = (self.covers.clone(), self.journals.clone());
        *self = App { covers, journals, modifiers: self.modifiers, searches: self.searches, ..App::new(settings) };
    }

    fn writing(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.label != "Reading")
    }

    pub fn title(&self) -> String {
        match &self.folder {
            Some(f) => format!("{} — Halo Tagsmith", folder_name(f)),
            None => "Halo Tagsmith".into(),
        }
    }

    pub fn dirty(&self) -> bool {
        !self.edits.is_empty() || !self.row_edits.is_empty() || self.cover_edit.is_some() || !self.track_edits.is_empty() || self.file_edit.is_some()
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
            Mode::Video => &self.settings.video_columns,
        };
        let usable = saved.len() == columns.len() && saved.iter().all(|w| w.is_finite() && *w > 0.0);
        if usable { saved.clone() } else { columns.iter().map(|(_, w)| *w).collect() }
    }

    fn set_widths(&mut self, widths: Vec<f32>) {
        *self.settings.columns(self.mode) = widths;
    }

    /// The selected files, in table order.
    pub fn targets(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().map(|i| &self.entries[*i]).filter(|e| self.selected.contains(&e.path))
    }

    pub fn count_of(&self, m: Mode) -> usize {
        self.entries.iter().filter(|e| self.is_in(m, e)).count()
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
            Message::Choose(m) => {
                self.picked = m;
                self.note = None;
            }
            Message::Home => {
                if self.writing() {
                    self.after = Some(Box::new(Message::Home));
                    return Task::none();
                }
                self.reset();
            }
            Message::ShowFolders(on) => {
                if self.folder.is_none() && self.picked.is_some() && on {
                    return self.update(Message::PickFolder);
                }
                self.folders_open = on && self.folder.is_some();
            }
            Message::Forget(m, path) => {
                self.settings.forget(m, &path);
                self.settings.save();
            }
            Message::PickFolder => {
                let mode = if self.folder.is_some() { self.mode } else { self.picked.unwrap_or(self.mode) };
                let start = self.folder.clone().or_else(|| self.settings.folders(mode).first().cloned());
                return Task::perform(
                    async move {
                        let mut d = rfd::AsyncFileDialog::new().set_title(format!("Open a folder: {}", mode.name()));
                        if let Some(s) = start {
                            d = d.set_directory(s);
                        }
                        d.pick_folder().await.map(|f| f.path().to_path_buf())
                    },
                    move |f| f.map_or(Message::Nothing, |f| Message::Open(f, Some(mode))),
                );
            }
            Message::Open(path, mode) => {
                if self.writing() {
                    self.after = Some(Box::new(Message::Open(path, mode)));
                    return Task::none();
                }
                self.reset();
                self.set_mode(mode.unwrap_or(Mode::Music));
                self.picked = mode;
                self.guess = mode.is_none();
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
                            if self.guess {
                                // (The last of equals wins: Music.)
                                let most = Mode::ALL.into_iter().rev().max_by_key(|m| self.count_of(*m));
                                self.set_mode(most.unwrap_or(Mode::Music));
                            } else if self.mode == Mode::Books && self.count_of(Mode::Books) == 0 && self.count_of(Mode::Music) > 0 {
                                self.all_books = true;
                                let n = "No file here is marked as an audiobook, so all are shown as one. Give them the genre Audiobook for Halo to know too.";
                                self.note = Some((n.into(), false));
                            }
                            self.settings.opened(self.mode, &root);
                            self.settings.save();
                        }
                    }
                    Err(e) => {
                        self.note = Some((e, true));
                        if first {
                            // It stays in the list: its disk may just not be
                            // plugged in.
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
            // (A folder that didn't open at all has its own message.)
            Message::WatchFailed(_) if self.folder.is_none() => {}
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
            // (Not behind an open dialog, unseen.)
            Message::Shortcut(c) => {
                let dialog = self.asking.is_some()
                    || !self.failed.is_empty()
                    || self.renaming.is_some()
                    || self.online.is_some()
                    || self.folders_open;
                return match c {
                    _ if dialog => Task::none(),
                    's' => self.update(Message::Save),
                    'o' => self.update(Message::ShowFolders(true)),
                    'a' => self.update(Message::SelectAll),
                    ' ' => {
                        let first = self.listenable().next().map(|e| e.path.clone());
                        match self.player.now().path.or(first) {
                            Some(p) => self.update(Message::Listen(p)),
                            None => Task::none(),
                        }
                    }
                    _ => Task::none(),
                };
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
                    self.edit_row(p, self.mode.number(), (i + 1).to_string());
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
            Message::Listen(path) => {
                self.listen_to = None;
                let now = self.player.now();
                match now.path.as_ref() == Some(&path) && now.error.is_none() {
                    // (Loaded again after its end.)
                    true if now.playing => self.player.pause(true),
                    true if !now.position.is_zero() => self.player.pause(false),
                    _ => self.player.load(path, Duration::ZERO, true),
                }
            }
            Message::ListenTo(s) => self.listen_to = Some(s),
            Message::ListenFrom => {
                if let Some(s) = self.listen_to.take() {
                    self.player.seek(Duration::from_secs_f32(s.max(0.0)));
                }
            }
            Message::OpenOnline => {
                let Some(first) = self.targets().next() else { return Task::none() };
                let (title, by) = online::suggest(self.mode, first);
                self.online = Some(Online { title, by, ..Default::default() });
                return self.search_online(false);
            }
            Message::OpenLink => {
                self.online = Some(Online { link: true, found: Some(Vec::new()), ..Default::default() });
                return Task::batch([iced::clipboard::read().map(Message::Copied), iced::widget::operation::focus(LINK_FIELD)]);
            }
            Message::Copied(s) => {
                if let Some(o) = self.online.as_mut().filter(|o| o.link && o.title.is_empty()) {
                    o.title = s.filter(|s| online::is_address(s)).map(|s| s.trim().to_string()).unwrap_or_default();
                }
            }
            Message::OnlineTitle(s) => {
                if let Some(o) = &mut self.online {
                    o.title = s;
                }
            }
            Message::OnlineBy(s) => {
                if let Some(o) = &mut self.online {
                    o.by = s;
                }
            }
            Message::OnlineSearch => return self.search_online(false),
            Message::OnlineMore => return self.search_online(true),
            Message::OnlineLanguage(l) => {
                self.settings.cover_language = l;
                self.settings.save();
                return self.search_online(false);
            }
            Message::OnlineFound(n, Answer { found: list, problem, more }) => {
                let Some(o) = self.online.as_mut().filter(|o| o.search == n) else { return Task::none() };
                (o.error, o.more) = (problem, more);
                // Names only: pictures come once the user says which one it is.
                o.found = Some(online::choices(list));
            }
            Message::OnlineChoose(c) => {
                let Some(o) = &mut self.online else { return Task::none() };
                let Some((c, choice)) = c.and_then(|c| Some((c, o.found.as_ref()?.get(c)?))) else {
                    (o.chosen, o.picking, o.error) = (None, None, None);
                    return Task::none();
                };
                let n = o.search;
                let load = choice.pictures.iter().enumerate().map(|(i, f)| {
                    let url = f.thumb.clone();
                    Task::perform(blocking(move || online::thumbnail(&url)), move |r| {
                        Message::OnlineThumb(n, c, i, r.ok().flatten().map(image::Handle::from_bytes))
                    })
                });
                let load = Task::batch(load.collect::<Vec<_>>());
                (o.thumbs, o.chosen, o.error) = (vec![None; choice.pictures.len()], Some(c), None);
                return load;
            }
            Message::OnlineThumb(n, c, i, h) => {
                let o = self.online.as_mut().filter(|o| o.search == n && o.chosen == Some(c));
                if let Some(slot) = o.and_then(|o| o.thumbs.get_mut(i)) {
                    *slot = Some(h);
                }
            }
            Message::OnlinePick(i) => {
                let covers = self.covers.clone();
                let Some(o) = self.online.as_mut().filter(|o| o.picking.is_none()) else { return Task::none() };
                let choice = o.found.as_ref().and_then(|l| l.get(o.chosen?));
                let Some(f) = choice.and_then(|c| c.pictures.get(i)).cloned() else { return Task::none() };
                o.picking = Some(i);
                o.error = None;
                let n = o.search;
                // The large one is missing now and then.
                let load = move || {
                    let get = |url: &str| online_cover(online::picture(url), &covers);
                    get(&f.full).or_else(|_| get(&f.thumb))
                };
                return Task::perform(blocking(load), move |r| Message::OnlinePicked(n, r.and_then(|r| r)));
            }
            Message::OnlinePicked(n, result) => {
                // (Went back to the list meanwhile: not wanted any more.)
                let wanted = |o: &&mut Online| o.search == n && (o.chosen.is_none() || o.picking.is_some());
                let Some(o) = self.online.as_mut().filter(wanted) else { return Task::none() };
                match result {
                    Ok(cover) => {
                        self.online = None;
                        return self.update(Message::CoverPicked(Ok(cover)));
                    }
                    Err(e) => {
                        o.picking = None;
                        o.error = Some(e);
                        o.found.get_or_insert_default();
                    }
                }
            }
            Message::OnlineKey(s) => {
                if let Some(o) = &mut self.online {
                    o.key = s;
                }
            }
            Message::SaveKey(k) => {
                self.settings.tmdb_key = k.trim().to_string();
                self.settings.save();
                if let Some(o) = &mut self.online {
                    o.key.clear();
                }
                return self.search_online(false);
            }
            Message::CloseOnline => self.online = None,
            Message::RemoveCover => self.cover_edit = Some(CoverEdit::Remove),
            Message::RevertCover => self.cover_edit = None,
            Message::WholeAlbum(on) => self.whole_album = on,
            Message::CoverLoaded(token, cover, differ) => {
                if token == self.cover_token {
                    self.cover = cover;
                    self.covers_differ = differ;
                }
            }
            Message::EditTrack(id, name) => {
                let old = self.tracks().and_then(|t| t.into_iter().find(|(t, _)| t.id == id)).and_then(|(_, n)| n);
                // As with fields: typing the old name back, or emptying
                // differing ones, is no edit.
                // Typed back though the title changed: the name must stay.
                let follows = self.targets().any(|e| e.tracks.iter().any(|t| t.id == id && self.followed(e, t).is_some()));
                match !follows && old.unwrap_or_default() == name {
                    true => self.track_edits.remove(&id),
                    false => self.track_edits.insert(id, name),
                };
            }
            Message::EditFileName(name) => {
                self.file_edit = Some(name).filter(|n| self.file_stem().is_some_and(|old| old != *n));
            }
            Message::FileFromTitle => {
                if let Some(name) = self.title_file() {
                    return self.update(Message::EditFileName(name));
                }
            }
            Message::TracksFollow(on) => self.tracks_follow = on,
            Message::TitleFromFile => {
                if let Some(name) = self.file_title() {
                    return self.update(Message::Edit(Field::Title, name));
                }
            }
            Message::SaveDirectly(on) => {
                self.settings.video_direct = on;
                self.settings.save();
            }

            // ── Renaming files ──
            Message::OpenRename => {
                let all = self.selected.is_empty();
                let files: Vec<&Entry> =
                    if all { self.shown.iter().map(|i| &self.entries[*i]).collect() } else { self.targets().collect() };
                let Some(first) = files.first() else { return Task::none() };
                let books = files.iter().map(|e| e.album_key()).collect::<HashSet<_>>().len();
                let album = first.tags.album.clone();
                let paths: Vec<PathBuf> = files.iter().map(|e| e.path.clone()).collect();
                let numbers = rename::numbers(&paths);
                let pattern = rename::suggest(&paths, album.as_deref());
                let mut files: Vec<_> = paths.into_iter().zip(numbers).collect();
                // In the order of the numbers; those without one first, to be
                // noticed.
                files.sort_by(|(a, m), (b, n)| (m, a).cmp(&(n, b)));
                let files = files.into_iter().map(|(p, n)| (p, n.map(|n| n.to_string()).unwrap_or_default())).collect();
                let mut r = Renaming { files, pattern, books, ..Default::default() };
                r.work_out();
                self.renaming = Some(r);
            }
            Message::RenamePattern(p) => {
                if let Some(r) = &mut self.renaming {
                    r.pattern = p;
                    r.work_out();
                }
            }
            Message::RenameNumber(i, n) => {
                if let Some(r) = &mut self.renaming {
                    if let Some(f) = r.files.get_mut(i) {
                        f.1 = n;
                    }
                    r.work_out();
                }
            }
            Message::RenameSkip(i) => {
                if let Some(r) = self.renaming.as_mut().filter(|r| i < r.files.len()) {
                    r.files.remove(i);
                    r.work_out();
                }
            }
            Message::RenameScrolled(y) => {
                if let Some(r) = &mut self.renaming {
                    r.offset = y;
                }
            }
            Message::RenameFiles => {
                let Some(r) = self.renaming.as_ref().filter(|r| r.ready()) else { return Task::none() };
                let (changes, what) = (r.changes(), format!("Rename to {}", r.pattern.trim()));
                if self.job.is_none() {
                    self.renaming = None;
                }
                return self.write(changes, Written::Edit(what), Message::RenameFiles);
            }
            Message::CloseRename => self.renaming = None,
            Message::Escape => {
                if self.asking.take().is_some() || !std::mem::take(&mut self.failed).is_empty() {
                    return Task::none();
                }
                self.online = None;
                self.renaming = None;
                self.folders_open = false;
            }

            Message::Dropped(path) => {
                if path.is_dir() {
                    return self.update(Message::Open(path, None));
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
                let mut renamed = 0;
                for c in &outcome.undo {
                    let Some(old) = &c.rename else { continue };
                    renamed += 1;
                    if let Some((p, ..)) = self.listen_again.as_mut().filter(|(p, ..)| p == old) {
                        *p = c.path.clone();
                    }
                    if self.selected.remove(old) {
                        self.selected.insert(c.path.clone());
                    }
                }
                if let Some((path, at, playing)) = self.listen_again.take().filter(|(p, ..)| self.selected.contains(p)) {
                    self.player.load(path, at, playing);
                }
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
                        let did = if renamed > 0 { "Renamed" } else { "Saved" };
                        self.note = Some((format!("{did} {}.", count(done)), false));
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
                if self.writing() {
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

    /// Look for what is typed in the online dialog; the web address of a
    /// picture is loaded instead.
    fn search_online(&mut self, all: bool) -> Task<Message> {
        let (mode, covers, key) = (self.mode, self.covers.clone(), self.settings.tmdb_key.clone());
        let language = self.settings.cover_language;
        let Some(o) = self.online.as_mut().filter(|o| !o.title.trim().is_empty()) else {
            // Nothing to look for yet: wait for the user to type.
            if let Some(o) = &mut self.online {
                o.found = Some(Vec::new());
            }
            return Task::none();
        };
        self.searches += 1;
        let n = self.searches;
        (o.search, o.found, o.error, o.picking, o.chosen) = (n, None, None, None, None);
        let (title, by) = (o.title.trim().to_string(), o.by.clone());
        if online::is_address(&title) {
            return Task::perform(blocking(move || online_cover(online::linked(&title), &covers)), move |r| {
                Message::OnlinePicked(n, r.and_then(|r| r))
            });
        }
        if o.link {
            o.found = Some(Vec::new());
            o.error = Some("This isn't a link. It starts with https://".into());
            return Task::none();
        }
        let ask = Ask { mode, title, by, language, key, all };
        Task::perform(blocking(move || online::search(&ask)), move |r| {
            Message::OnlineFound(n, r.unwrap_or_else(|e| Answer { problem: Some(e), ..Default::default() }))
        })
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
        let video = if self.settings.video_direct { SaveMode::Direct } else { SaveMode::Copy };
        let saving = Saving { covers: self.covers.clone(), journals: self.journals.clone(), video };
        let paths: Vec<PathBuf> = changes.iter().map(|c| c.path.clone()).collect();
        let now = self.player.now();
        let held = now.path.filter(|p| paths.contains(p));
        let player = held.is_some().then(|| self.player.clone());
        self.listen_again = held.map(|p| (p, now.position, now.playing));
        let work = move || {
            if let Some(p) = player {
                p.release();
            }
            edit::apply(&changes, &saving, &progress)
        };
        Task::perform(blocking(work), move |r| {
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
            for f in [self.mode.number(), Field::Title] {
                if let Some(text) = self.row_edits.get(&(e.path.clone(), FieldOrder(f))) {
                    fields.push((f, names::from_text(f, text)?));
                }
            }
            let named = |t: &Track| match self.track_edits.get(&t.id) {
                Some(n) => Some((t.id, n.trim().to_string())),
                None if self.tracks_follow => self.followed(e, t).map(|n| (t.id, n)),
                None => None,
            };
            let tracks = e.tracks.iter().filter_map(named).filter(|(id, n)| !e.tracks.iter().any(|t| t.id == *id && t.name == *n)).collect();
            let rename = match &self.file_edit {
                Some(name) if self.selected.len() == 1 => Some(rename::to(&e.path, name)?),
                _ => None,
            };
            out.push(Change { path: e.path.clone(), fields, tracks, rename });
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
                out.push(Change { path, fields: vec![(Field::Cover, Value::Pictures(pictures.clone()))], ..Default::default() });
            }
        }
        out.retain(|c| !c.fields.is_empty() || !c.tracks.is_empty() || c.rename.is_some());
        Ok(out)
    }

    /// The other files of the selected files' albums, when the cover is for the
    /// whole album.
    pub fn album_mates(&self) -> Vec<PathBuf> {
        if !self.whole_album || self.mode == Mode::Video {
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
                Some(Change { path: e.path.clone(), fields: vec![(f, v)], ..Default::default() })
            })
            .collect()
    }

    fn discard(&mut self) {
        self.edits.clear();
        self.row_edits.clear();
        self.cover_edit = None;
        self.track_edits.clear();
        self.file_edit = None;
        self.tracks_follow = true;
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
        self.is_in(self.mode, e)
    }

    fn is_in(&self, m: Mode, e: &Entry) -> bool {
        match self.all_books && !e.is_video() {
            true => m == Mode::Books,
            false => m.has(e),
        }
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
                let n = match v {
                    Value::Number(n) => n.unwrap_or(0),
                    // Its text can be "2.5", but is a whole number mostly.
                    _ if f == Field::SeriesPart => text.parse().unwrap_or(0),
                    _ => 0,
                };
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

    /// The name a track gets because it holds the title being changed (or the
    /// file's name).
    fn followed(&self, e: &Entry, t: &Track) -> Option<String> {
        if self.mode != Mode::Video || !matches!(t.kind, TrackKind::Audio | TrackKind::Subtitle) {
            return None;
        }
        let row = self.row_edits.get(&(e.path.clone(), FieldOrder(Field::Title)));
        let title = row.or_else(|| self.edits.get(&FieldOrder(Field::Title)));
        let file = self.file_edit.as_ref().filter(|_| self.selected.len() == 1);
        let stem = e.path.file_stem().map(|s| s.to_string_lossy().into_owned());
        // Either name can be in there; each becomes its own new one, or else
        // the only new one.
        let mut old = [(e.tags.title.clone(), title.or(file)), (stem, file.or(title))];
        old.sort_by_key(|(o, _)| std::cmp::Reverse(o.as_ref().map_or(0, String::len)));
        old.into_iter().find_map(|(o, new)| names::retitle(&t.name, &o?, new?))
    }

    /// How many track names the changed title is in.
    pub fn following(&self) -> usize {
        self.targets().map(|e| e.tracks.iter().filter(|t| !self.track_edits.contains_key(&t.id) && self.followed(e, t).is_some()).count()).sum()
    }

    /// What the form shows for a track not typed in: its new name when that
    /// follows the title. `None` = no change, or not the same in all files.
    pub fn followed_name(&self, id: u64) -> Option<String> {
        if !self.tracks_follow {
            return None;
        }
        let mut all = self.targets().map(|e| self.followed(e, e.tracks.iter().find(|t| t.id == id)?));
        let first = all.next()??;
        all.all(|n| n.as_ref() == Some(&first)).then_some(first)
    }

    /// The selected files one can listen to.
    pub fn listenable(&self) -> impl Iterator<Item = &Entry> {
        self.targets().filter(|e| self.mode != Mode::Video && e.error.is_none() && player::can_play(&e.path))
    }

    fn one(&self) -> Option<&Entry> {
        self.targets().next().filter(|_| self.selected.len() == 1)
    }

    /// The one selected file's name without extension.
    pub fn file_stem(&self) -> Option<String> {
        self.one()?.path.file_stem()?.to_str().map(String::from)
    }

    /// The one selected file's name (as typed), unless that is its title
    /// already.
    pub fn file_title(&self) -> Option<String> {
        let name = self.file_edit.clone().or_else(|| self.file_stem())?;
        let title = self.edits.get(&FieldOrder(Field::Title)).or(self.one()?.tags.title.as_ref());
        (title != Some(&name)).then_some(name)
    }

    /// The other way round: its title, as far as file names can hold it.
    pub fn title_file(&self) -> Option<String> {
        let title = self.edits.get(&FieldOrder(Field::Title)).or(self.one()?.tags.title.as_ref())?;
        let title = rename::clean(title);
        let name = self.file_edit.clone().or_else(|| self.file_stem())?;
        (!title.is_empty() && title != name).then_some(title)
    }

    /// Audio and subtitle tracks of the selected videos with their name (`None`
    /// = differs); `None` when the videos don't have the same tracks.
    pub fn tracks(&self) -> Option<Vec<(&Track, Option<String>)>> {
        let named = |e: &'_ Entry| -> Vec<(u64, TrackKind)> { e.tracks.iter().map(|t| (t.id, t.kind)).collect() };
        let files: Vec<&Entry> = self.targets().collect();
        let first = files.first()?;
        if files.iter().any(|e| named(e) != named(first)) {
            return None;
        }
        let list = first.tracks.iter().enumerate().filter(|(_, t)| matches!(t.kind, TrackKind::Audio | TrackKind::Subtitle));
        Some(list.map(|(i, t)| (t, files.iter().all(|e| e.tracks[i].name == t.name).then(|| t.name.clone()))).collect())
    }

    /// The selection or its files changed: work out the form again.
    fn refresh_form(&mut self) -> Task<Message> {
        // It plays what is being edited, nothing else.
        if self.player.now().path.is_some_and(|p| !self.selected.contains(&p)) {
            self.player.stop();
        }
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
                    "s" => Some(Message::Shortcut('s')),
                    "o" => Some(Message::Shortcut('o')),
                    // In a text field Ctrl+A selects its text.
                    "a" if status == iced::event::Status::Ignored => Some(Message::Shortcut('a')),
                    _ => None,
                }
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Space), .. })
                if status == iced::event::Status::Ignored =>
            {
                Some(Message::Shortcut(' '))
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape), ..
            }) => Some(Message::Escape),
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
        if self.player.now().playing {
            // Only to draw the position again.
            all.push(iced::time::every(Duration::from_millis(250)).map(|_| Message::Tick));
        }
        if self.job.as_ref().is_some_and(|j| !j.quiet) {
            all.push(iced::time::every(Duration::from_millis(100)).map(|_| Message::Tick));
        }
        Subscription::batch(all)
    }
}

fn online_cover(picture: Result<Vec<u8>, String>, covers: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    edit::stage_data(online::fit(picture?)?, covers)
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
        Message::Open(..)
            | Message::Home
            | Message::OpenRename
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
