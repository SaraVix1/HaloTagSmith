//! The window's state and what each message does to it. No drawing here (see
//! `view.rs`), and no rules about tags: those are in `tagsmith_core::editor`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use iced::keyboard::{self, Modifiers};
use iced::widget::{image, text_editor};
use iced::{mouse, window, Subscription, Task};
use tagsmith_core::columns;
use tagsmith_core::crop::{Area, Crop, Shape};
use tagsmith_core::edit::{self, check_all, Change, NewCover, Outcome, Preview, Saving};
use tagsmith_core::editor::{count, CoverEdit, Editor, Written};
use tagsmith_core::folder::{self, Entry, FieldOrder, Progress};
use tagsmith_core::known::{self, Known, State};
use tagsmith_core::mode::{Mode, Shared};
use tagsmith_core::episode::Fill;
use tagsmith_core::online::{self, Answer, Ask, Choice, Found, Language, Spelling};
use tagsmith_core::rename::Renaming;
use tagsmith_core::settings::Settings;
use tagsmith_core::suggest::Suggestion;
use tagsmith_core::update as new_version;
use tagsmith_core::video::{self, SaveMode};
use tagsmith_core::{watch, Field};

use crate::halo;
use crate::once::Call;
use crate::player::{self, Player};
use crate::settings::{self, covers_dir, journals_dir};
use crate::theme;
use crate::update::{self, After, Msg, Step, Updates};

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
    /// Tagsmith was started a second time.
    StartedAgain(Call),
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
    SortByName,
    RowClicked(usize),
    /// Where the right button was pressed, then on which file.
    RightAt(iced::Point),
    RowMenu(PathBuf),
    CloseMenu,
    /// Filter by this value and select its files; Ctrl adds to the ticked.
    SelectSame(Field, String),
    /// Select this one file and play it.
    PlayOnly(PathBuf),
    /// Cut off what another program left around a file, then read it again.
    Repair(PathBuf),
    Repaired(Result<(), String>),
    /// The player's volume while dragged, then kept.
    Volume(f32),
    VolumeSet,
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
    /// Show what the names of files and folders say; `None` closes it.
    Episodes(Option<Fill>),
    UseEpisodes,
    Description(text_editor::Action),
    ToggleMore,
    PickCover,
    CoverPicked(Result<NewCover, String>),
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
    OnlineYear(String),
    OnlineSearch,
    /// Ask the sources left out as well.
    OnlineMore,
    OnlineLanguage(Language),
    OnlineFound(u64, Answer),
    /// This is the film or album meant: load its pictures. `None` = back.
    OnlineChoose(Option<usize>),
    /// Search, choice, picture.
    OnlineThumb(u64, usize, usize, Option<image::Handle>),
    /// More pictures of the chosen one.
    OnlineOthers(u64, usize, Vec<Found>),
    OnlinePick(usize),
    OnlinePicked(u64, Result<NewCover, String>),
    /// The TMDB key as typed; saved (and used) by `SaveKey`, empty = none.
    OnlineKey(String),
    SaveKey(String),
    OnlineImdb(u64, usize, String),
    KeepImdb(String),
    CopyText(String),
    CloseOnline,
    RemoveCover,
    RevertCover,
    // Suggestions for tags that look wrong.
    Accept(Suggestion),
    AcceptAll,
    /// It's right as it is.
    KeepTag(Suggestion),
    /// A known name for the one being typed.
    UseName(String),

    // The page of known names.
    ShowNames(bool),
    NamesOf(Mode),
    NamesIn(Field),
    FindKnown(String),
    KnownScrolled(f32),
    ForgetName(String),
    CheckNames,
    StopCheck,
    /// What the lookup of all of them together could tell.
    NamesLookedUp(u64, Vec<(String, Spelling)>),
    NameChecked(u64, Result<Spelling, String>),
    /// The user's answer for one of the found spellings: that one, or their own.
    PickSpelling(usize, bool),
    /// Write the picked spellings into the open folder's files.
    Respell,

    /// The cover large, over the window.
    Enlarge(bool),
    /// Crop the new cover, else the one in the file.
    OpenCrop,
    CropReady(u64, Result<(Arc<Vec<u8>>, Preview), String>),
    CropShape(Shape),
    CropTo(Area),
    CropWhole,
    ApplyCrop,
    Cropped(u64, Result<NewCover, String>),
    CloseCrop,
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
    /// The Settings page.
    ShowSettings(bool),
    Setting(Opt),
    /// A newer version of Tagsmith.
    Update(Msg),
    /// Halo Music Player, on the Settings page.
    Halo(halo::Msg),
    CloseNote,
    CloseFailed,
    Modifiers(Modifiers),
    Dropped(PathBuf),
    Escape,
    Tick,
    CloseWindow,
    Nothing,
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
    /// Music and books (a video's year is `by`).
    pub year: String,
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

/// A column divider being dragged.
#[derive(Debug, Clone)]
pub struct Drag {
    pub column: usize,
    scale: f32,
    from: Option<f32>,
    widths: Vec<f32>,
}

/// What is being typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    Form(Field),
    /// The new name for the ticked ones.
    Rename,
}

/// The page of known names.
pub struct NamesPage {
    pub open: bool,
    pub mode: Mode,
    pub field: Field,
    pub search: String,
    pub offset: f32,
    /// Names still to be checked online, the one being asked for first.
    pub queue: Vec<(Mode, String)>,
    pub total: usize,
    check: u64,
    /// Names written otherwise online, until the user has picked.
    pub found: Vec<(String, String)>,
    /// Files of the open folder that have names with another picked spelling.
    pub respell: usize,
}

impl Default for NamesPage {
    fn default() -> NamesPage {
        NamesPage {
            open: false,
            mode: Mode::Music,
            field: Mode::Music.filters()[0],
            search: String::new(),
            offset: 0.0,
            queue: Vec::new(),
            total: 0,
            check: 0,
            found: Vec::new(),
            respell: 0,
        }
    }
}

/// The crop dialog.
pub struct Cropping {
    /// Which opening of the dialog this is.
    n: u64,
    /// The picture, once it is loaded.
    pub ready: Option<(image::Handle, Crop)>,
    original: Arc<Vec<u8>>,
    pub busy: bool,
    pub error: Option<String>,
}

/// A change on the Settings page.
#[derive(Debug, Clone)]
pub enum Opt {
    ImdbInName(bool),
    /// This separates names, or doesn't.
    Split(String, bool),
    /// The field for one's own separator.
    SplitTyped(String),
    /// Written between names.
    Separator(String),
    TidyNames(bool),
    NameHints(bool),
    Suggestions(bool),
    Mend(bool),
    LookForUpdates(bool),
    PreviewUpdates(bool),
    /// The TMDB key field.
    KeyTyped(String),
    /// Empty the list of folders opened for a type of files.
    ForgetAll(Mode),
    Reset,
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
    pub folders_open: bool,
    pub settings_open: bool,
    /// Halo Music Player is installed (looked up when Settings opens).
    pub halo_installed: bool,
    /// What is typed in Settings' TMDB key field.
    pub key_typed: String,
    pub split_typed: String,
    /// Why what was typed can't be a separator.
    pub split_problem: Option<String>,
    pub editor: Editor,
    pub modifiers: Modifiers,

    pub names_offset: f32,

    pub table_offset: f32,
    pub drag: Option<Drag>,

    pub description: text_editor::Content,
    pub more: bool,
    pub cover: Option<image::Handle>,
    pub covers_differ: bool,
    cover_token: u64,
    /// The picture of a `CoverEdit::Set`, and what it was made of.
    pub new_cover: Option<(image::Handle, Arc<Vec<u8>>)>,
    pub known: Known,
    pub names: NamesPage,
    suggestions: Vec<Suggestion>,
    /// Known names for what is being typed.
    pub matches: Option<(Typing, Vec<String>)>,
    pub enlarged: bool,
    /// The right-click menu: for which file, and where.
    pub menu: Option<(PathBuf, iced::Point)>,
    pointer: iced::Point,
    pub crop: Option<Cropping>,
    crops: u64,
    pub renaming: Option<Renaming>,
    pub rename_offset: f32,
    pub online: Option<Online>,
    /// Asking whether to fill in what the names say.
    pub episodes: Option<Fill>,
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
    pub note: Option<(String, bool)>,
    pub failed: Vec<(PathBuf, String)>,
    pub updates: Updates,
    covers: PathBuf,
    journals: PathBuf,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| format!("Something went wrong: {e}"))
}

/// Load the small pictures of a choice, the first of which is number `first`.
fn load_thumbs(n: u64, c: usize, first: usize, pictures: &[Found]) -> Task<Message> {
    Task::batch(pictures.iter().enumerate().map(|(i, f)| {
        let url = f.thumb.clone();
        Task::perform(blocking(move || online::thumbnail(&url)), move |r| {
            Message::OnlineThumb(n, c, first + i, r.ok().flatten().map(image::Handle::from_bytes))
        })
    }))
}

impl App {
    pub fn new(settings: Settings) -> App {
        let mut app = App::with(settings);
        app.use_settings();
        app
    }

    /// Make every part follow `settings`.
    fn use_settings(&mut self) {
        let s = &self.settings;
        theme::set_dark(!s.light);
        self.player.set_volume(s.volume.unwrap_or(1.0));
        tagsmith_core::names::set_style(s.style());
        self.editor.tidy_names = s.tidy_names;
        if !s.name_hints {
            self.matches = None;
        }
    }

    fn with(settings: Settings) -> App {
        let player = Player::default();
        App {
            settings,
            folder: None,
            picked: None,
            guess: false,
            folders_open: false,
            settings_open: false,
            halo_installed: false,
            key_typed: String::new(),
            split_typed: String::new(),
            split_problem: None,
            editor: Editor::default(),
            modifiers: Modifiers::default(),
            names_offset: 0.0,
            table_offset: 0.0,
            drag: None,
            description: text_editor::Content::new(),
            more: false,
            cover: None,
            covers_differ: false,
            cover_token: 0,
            new_cover: None,
            known: Known::default(),
            names: NamesPage::default(),
            suggestions: Vec::new(),
            matches: None,
            enlarged: false,
            menu: None,
            pointer: iced::Point::ORIGIN,
            crop: None,
            crops: 0,
            renaming: None,
            rename_offset: 0.0,
            online: None,
            episodes: None,
            player,
            listen_to: None,
            listen_again: None,
            searches: 0,
            job: None,
            rescan: false,
            after: None,
            asking: None,
            note: None,
            failed: Vec::new(),
            updates: Updates::default(),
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
        let (known, names) = (std::mem::take(&mut self.known), std::mem::take(&mut self.names));
        let names = NamesPage { open: false, ..names };
        let updates = std::mem::take(&mut self.updates);
        *self = App { updates, covers, journals, known, names, modifiers: self.modifiers, searches: self.searches, crops: self.crops, ..App::new(settings) };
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

    /// Relative widths of the file list's columns.
    pub fn widths(&self) -> Vec<f32> {
        columns::widths(&self.settings, self.editor.mode)
    }

    fn set_widths(&mut self, widths: Vec<f32>) {
        *self.settings.columns(self.editor.mode) = widths;
    }

    // ── Update ────────────────────────────────────────────────────────────────

    pub fn update(&mut self, message: Message) -> Task<Message> {
        // Typed edits belong to the files selected now: before those change,
        // ask what to do with them.
        if self.editor.dirty() && moves_on(&message) {
            self.asking = Some(Box::new(message));
            return Task::none();
        }
        if let (Message::UseName(name), Some((t, _))) = (&message, self.matches.take_if(|_| matches!(message, Message::UseName(_)))) {
            let (f, text) = self.typed(t);
            let text = known::complete(f, text, name);
            match t {
                Typing::Form(f) => self.editor.edit(f, text),
                Typing::Rename => self.editor.type_rename(text),
            }
            return Task::none();
        }
        if !matches!(message, Message::Tick | Message::Modifiers(_) | Message::Nothing | Message::FolderChanged) {
            self.matches = None;
        }
        match message {
            Message::Nothing | Message::UseName(_) => {}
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
                settings::save(&self.settings);
            }
            Message::PickFolder => {
                let mode = if self.folder.is_some() { self.editor.mode } else { self.picked.unwrap_or(self.editor.mode) };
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
            Message::StartedAgain(call) => {
                if call.version != format!("Halo Tagsmith {}", new_version::Version::this().label()) {
                    let new = format!("{} is installed. Close this window and start Tagsmith again to use it.", call.version);
                    self.note = Some((new, false));
                }
                let front = crate::once::to_front(call.pass);
                // The folder that is open stays as it is.
                let new = call.folder.filter(|f| self.folder.as_ref() != Some(f));
                let open = new.map_or(Task::none(), |f| self.update(Message::Open(f, None)));
                return Task::batch([front, open]);
            }
            Message::Scanned(root, result) => {
                if self.folder.as_ref() != Some(&root) {
                    return Task::none(); // Another folder was opened meanwhile.
                }
                let first = self.job.as_ref().is_some_and(|j| !j.quiet);
                self.job = None;
                match result {
                    Ok(entries) => {
                        let opened = first.then_some(if self.guess { None } else { Some(self.editor.mode) });
                        if let Some(n) = self.editor.load(entries, opened) {
                            self.note = Some((n.into(), false));
                        }
                        if first {
                            self.settings.opened(self.editor.mode, &root);
                            settings::save(&self.settings);
                        }
                        self.learn();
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
            Message::Repair(path) => {
                self.player.release();
                return Task::perform(blocking(move || tagsmith_core::mend::repair(&path)), |r| Message::Repaired(r.and_then(|r| r)));
            }
            Message::Repaired(Ok(())) => {
                self.note = Some(("Repaired. The sound is as it was.".into(), false));
                return self.update(Message::FolderChanged);
            }
            Message::Repaired(Err(e)) => self.note = Some((e, true)),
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
                self.editor.filter_by(f);
                self.names_offset = 0.0;
            }
            Message::SearchNames(s) => self.editor.find_name(s),
            Message::NameClicked(name) => {
                self.editor.tick(name, self.modifiers.shift());
                return self.refresh();
            }
            Message::AddSimilar => {
                if !self.editor.tick_similar() {
                    self.note = Some(("No similar names found.".into(), false));
                }
                return self.refresh();
            }
            Message::ClearNames => return self.update(Message::DropFilter(self.editor.filter_field)),
            Message::DropFilter(f) => {
                self.editor.drop_filter(f);
                return self.refresh();
            }
            Message::RenameTo(s) => {
                self.editor.type_rename(s);
                self.match_names(Typing::Rename);
            }
            Message::Rename => {
                let changes = self.editor.rename_changes();
                if changes.is_empty() {
                    return Task::none();
                }
                if let Err(e) = check_all(&changes) {
                    self.note = Some((e, true));
                    return Task::none();
                }
                let what = format!("{} → {}", self.editor.mode.label(self.editor.filter_field), self.editor.rename_to.trim());
                return self.write(changes, Written::Edit(what), Message::Rename);
            }

            // ── Files ──
            Message::Search(q) => {
                self.editor.query = q;
                return self.refresh();
            }
            Message::SortBy(f) => self.editor.sort_by(f),
            Message::SortByName => self.editor.sort_by_name(),
            Message::RowClicked(i) => {
                self.editor.select(i, self.modifiers.command(), self.modifiers.shift());
                return self.refresh_form();
            }
            // (Not behind an open dialog, unseen.)
            Message::Shortcut(c) => {
                let dialog = self.asking.is_some()
                    || !self.failed.is_empty()
                    || self.renaming.is_some()
                    || self.online.is_some()
                    || self.episodes.is_some()
                    || self.crop.is_some()
                    || self.enlarged
                    || self.names.open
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
            Message::RightAt(p) => {
                self.pointer = p;
                self.menu = None;
            }
            Message::RowMenu(path) => self.menu = Some((path, self.pointer)),
            Message::CloseMenu => self.menu = None,
            Message::SelectSame(f, value) => {
                self.menu = None;
                self.editor.show_same(f, &value, self.modifiers.command());
                self.names_offset = 0.0;
                let _ = self.refresh();
                self.editor.select_all();
                return self.refresh_form();
            }
            Message::PlayOnly(path) => {
                self.menu = None;
                self.editor.select_path(path.clone());
                let shown = self.refresh_form();
                return Task::batch([shown, self.update(Message::Listen(path))]);
            }
            Message::SelectAll => {
                self.menu = None;
                self.editor.select_all();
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
                settings::save(&self.settings);
            }
            Message::ResetColumns => {
                self.drag = None;
                self.set_widths(Vec::new());
                settings::save(&self.settings);
            }
            Message::NamesScrolled(y) => self.names_offset = y,

            // ── Form ──
            Message::Edit(f, text) => {
                self.editor.edit(f, text);
                self.match_names(Typing::Form(f));
            }
            Message::Accept(s) => self.editor.accept(&s),
            Message::AcceptAll => {
                for s in self.suggestions() {
                    self.editor.accept(&s);
                }
            }
            Message::KeepTag(s) => {
                self.known.keep(self.editor.mode, s.field, &s.from, &s.to);
                settings::save_names(&self.known);
                self.suggestions.retain(|o| *o != s);
                // (Those for tracks are worked out again, and now left out.)
            }
            Message::ClearField(f) => {
                self.editor.clear_field(f);
                if f == Field::Description {
                    self.description = text_editor::Content::new();
                }
            }
            Message::RevertField(f) => {
                self.editor.revert_field(f);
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
            Message::EditRow(path, f, text) => self.editor.edit_row(path, f, text),
            Message::NumberRows => self.editor.number_rows(),
            Message::Episodes(titles) => self.episodes = titles,
            Message::UseEpisodes => {
                if let Some(t) = self.episodes.take() {
                    self.editor.use_episodes(t);
                }
            }
            Message::ToggleMore => self.more = !self.more,
            Message::PickCover => {
                let covers = self.covers.clone();
                let start = self.editor.targets().next().and_then(|e| e.path.parent()).map(Path::to_path_buf);
                return Task::perform(
                    async move {
                        let mut d = rfd::AsyncFileDialog::new()
                            .set_title("Choose a cover")
                            .add_filter("Pictures", &["jpg", "jpeg", "png", "webp", "gif", "bmp"]);
                        if let Some(s) = start {
                            d = d.set_directory(s);
                        }
                        let file = d.pick_file().await?.path().to_path_buf();
                        Some(blocking(move || edit::stage_cover(&file, &covers)).await.and_then(|r| r))
                    },
                    |r| r.map_or(Message::Nothing, Message::CoverPicked),
                );
            }
            Message::CoverPicked(Ok(c)) => {
                self.crop = None;
                if !self.editor.selected.is_empty() {
                    self.editor.cover_edit = Some(CoverEdit::Set(c.file));
                    self.new_cover = Some((image::Handle::from_bytes(c.data), c.original));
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
            Message::Volume(v) => self.player.set_volume(v),
            Message::VolumeSet => {
                self.settings.volume = Some(self.player.volume());
                settings::save(&self.settings);
            }
            Message::ListenTo(s) => self.listen_to = Some(s),
            Message::ListenFrom => {
                if let Some(s) = self.listen_to.take() {
                    self.player.seek(Duration::from_secs_f32(s.max(0.0)));
                }
            }
            Message::OpenOnline => {
                let Some(first) = self.editor.targets().next() else { return Task::none() };
                let (title, by) = online::suggest(self.editor.mode, first);
                let year = online::year_of(self.editor.mode, first);
                self.online = Some(Online { title, by, year, ..Default::default() });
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
            Message::OnlineYear(s) => {
                if let Some(o) = &mut self.online {
                    o.year = s.chars().filter(char::is_ascii_digit).take(4).collect();
                }
            }
            Message::OnlineSearch => return self.search_online(false),
            Message::OnlineMore => return self.search_online(true),
            Message::OnlineLanguage(l) => {
                self.settings.cover_language = l;
                settings::save(&self.settings);
                return self.search_online(false);
            }
            Message::OnlineFound(n, Answer { found: list, problem, more }) => {
                let Some(o) = self.online.as_mut().filter(|o| o.search == n) else { return Task::none() };
                (o.error, o.more) = (problem, more);
                // Names only: pictures come once the user says which one it is.
                let list = online::choices(list);
                let sure = online::imdb(&o.title).is_some() && self.editor.mode == Mode::Video && !list.is_empty();
                o.found = Some(list);
                if sure {
                    // Its IMDb number has already said which one.
                    return self.update(Message::OnlineChoose(Some(0)));
                }
            }
            Message::OnlineChoose(c) => {
                let Some(o) = &mut self.online else { return Task::none() };
                let Some((c, choice)) = c.and_then(|c| Some((c, o.found.as_ref()?.get(c)?))) else {
                    (o.chosen, o.picking, o.error) = (None, None, None);
                    return Task::none();
                };
                let n = o.search;
                let mut load = load_thumbs(n, c, 0, &choice.pictures);
                if let Some(f) = choice.pictures.iter().find(|f| !f.more.is_empty()).cloned() {
                    let more = blocking(move || online::more_pictures(&f));
                    load = Task::batch([load, Task::perform(more, move |r| Message::OnlineOthers(n, c, r.unwrap_or_default()))]);
                }
                if choice.imdb.is_empty() && !choice.imdb_at.is_empty() {
                    let (at, key) = (choice.imdb_at.clone(), self.settings.tmdb_key.clone());
                    let ask = Task::perform(blocking(move || online::imdb_of(&at, &key)), move |r| Message::OnlineImdb(n, c, r.ok().flatten().unwrap_or_default()));
                    load = Task::batch([load, ask]);
                }
                (o.thumbs, o.chosen, o.error) = (vec![None; choice.pictures.len()], Some(c), None);
                return load;
            }
            Message::OnlineOthers(n, c, others) => {
                let o = self.online.as_mut().filter(|o| o.search == n && o.chosen == Some(c));
                let Some(o) = o else { return Task::none() };
                let Some(choice) = o.found.as_mut().and_then(|l| l.get_mut(c)) else { return Task::none() };
                choice.pictures.iter_mut().for_each(|f| f.more.clear());
                let first = choice.pictures.len();
                choice.pictures.extend(others);
                o.thumbs.resize(choice.pictures.len(), None);
                return load_thumbs(n, c, first, &choice.pictures[first..]);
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
                    let get = |url: &str| online::cover(online::picture(url), &covers);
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
                settings::save(&self.settings);
                self.key_typed.clear();
                if let Some(o) = &mut self.online {
                    o.key.clear();
                }
                return self.search_online(false);
            }
            Message::OnlineImdb(n, c, id) => {
                let o = self.online.as_mut().filter(|o| o.search == n);
                if let Some(choice) = o.and_then(|o| o.found.as_mut()?.get_mut(c)) {
                    choice.imdb = id;
                }
            }
            Message::KeepImdb(id) => self.editor.keep_imdb(&id, self.settings.imdb_in_name),
            Message::CopyText(s) => return iced::clipboard::write(s),
            Message::CloseOnline => self.online = None,
            Message::RemoveCover => self.editor.cover_edit = Some(CoverEdit::Remove),
            Message::RevertCover => self.editor.cover_edit = None,
            Message::Enlarge(on) => self.enlarged = on && self.shown_cover().is_some(),
            Message::OpenCrop => {
                let new = self.new_cover.as_ref().filter(|_| matches!(self.editor.cover_edit, Some(CoverEdit::Set(_))));
                let new = new.map(|(_, original)| original.clone());
                let Some(path) = self.editor.targets().next().map(|e| e.path.clone()) else { return Task::none() };
                self.crops += 1;
                let n = self.crops;
                self.enlarged = false;
                self.crop = Some(Cropping { n, ready: None, original: Arc::default(), busy: false, error: None });
                let load = move || {
                    let original = new.or_else(|| edit::cover(&path).map(Arc::new)).ok_or("There is no cover to crop.")?;
                    let p = edit::preview(&original)?;
                    Ok((original, p))
                };
                return Task::perform(blocking(load), move |r| Message::CropReady(n, r.and_then(|r| r)));
            }
            Message::CropReady(n, result) => {
                let mode = self.editor.mode;
                let Some(c) = self.crop.as_mut().filter(|c| c.n == n) else { return Task::none() };
                match result {
                    Ok((original, p)) => {
                        let (w, h) = p.size;
                        c.original = original;
                        c.ready = Some((image::Handle::from_rgba(p.shown.0, p.shown.1, p.rgba), Crop::new(w, h, Shape::first(mode, w, h))));
                    }
                    Err(e) => c.error = Some(e),
                }
            }
            Message::CropShape(s) => {
                if let Some((_, c)) = self.crop.as_mut().and_then(|c| c.ready.as_mut()) {
                    c.set_shape(s);
                }
            }
            Message::CropTo(area) => {
                if let Some((_, c)) = self.crop.as_mut().and_then(|c| c.ready.as_mut()) {
                    c.area = area;
                }
            }
            Message::CropWhole => {
                if let Some((_, c)) = self.crop.as_mut().and_then(|c| c.ready.as_mut()) {
                    *c = Crop::new(c.width as u32, c.height as u32, Shape::Free);
                }
            }
            Message::ApplyCrop => {
                let covers = self.covers.clone();
                let Some(c) = self.crop.as_mut().filter(|c| !c.busy) else { return Task::none() };
                let Some((_, crop)) = c.ready else { return Task::none() };
                c.busy = true;
                let (n, original) = (c.n, c.original.clone());
                return Task::perform(blocking(move || edit::stage_crop(original, &crop, &covers)), move |r| {
                    Message::Cropped(n, r.and_then(|r| r))
                });
            }
            Message::Cropped(n, result) => {
                let Some(c) = self.crop.as_mut().filter(|c| c.n == n) else { return Task::none() };
                match result {
                    Ok(new) => return self.update(Message::CoverPicked(Ok(new))),
                    Err(e) => (c.busy, c.error) = (false, Some(e)),
                }
            }
            Message::CloseCrop => self.crop = None,
            Message::WholeAlbum(on) => self.editor.whole_album = on,
            Message::CoverLoaded(token, cover, differ) => {
                if token == self.cover_token {
                    self.cover = cover;
                    self.covers_differ = differ;
                }
            }
            Message::EditTrack(id, name) => self.editor.edit_track(id, name),
            Message::EditFileName(name) => self.editor.edit_file_name(name),
            Message::FileFromTitle => {
                if let Some(name) = self.editor.title_file() {
                    return self.update(Message::EditFileName(name));
                }
            }
            Message::TracksFollow(on) => self.editor.tracks_follow = on,
            Message::TitleFromFile => {
                if let Some(name) = self.editor.file_title() {
                    return self.update(Message::Edit(Field::Title, name));
                }
            }
            Message::SaveDirectly(on) => {
                self.settings.video_direct = on;
                settings::save(&self.settings);
            }

            // ── Renaming files ──
            Message::OpenRename => {
                self.renaming = self.editor.renaming();
                self.rename_offset = 0.0;
            }
            Message::RenamePattern(p) => {
                if let Some(r) = &mut self.renaming {
                    r.set_pattern(p);
                }
            }
            Message::RenameNumber(i, n) => {
                if let Some(r) = &mut self.renaming {
                    r.set_number(i, n);
                }
            }
            Message::RenameSkip(i) => {
                if let Some(r) = &mut self.renaming {
                    r.skip(i);
                }
            }
            Message::RenameScrolled(y) => self.rename_offset = y,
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
                if self.menu.take().is_some() {
                    return Task::none();
                }
                self.online = None;
                self.episodes = None;
                self.crop = None;
                self.enlarged = false;
                self.renaming = None;
                // One thing at a time: the page is under the dialogs.
                self.names.open &= self.folders_open;
                self.settings_open &= self.folders_open;
                self.folders_open = false;
            }

            Message::Dropped(path) => {
                if path.is_dir() {
                    return self.update(Message::Open(path, None));
                }
                if self.editor.selected.is_empty() {
                    return Task::none();
                }
                let covers = self.covers.clone();
                return Task::perform(blocking(move || edit::stage_cover(&path, &covers)), |r| Message::CoverPicked(r.and_then(|r| r)));
            }

            // ── Known names ──
            Message::ShowNames(on) => {
                self.names.open = on;
                self.settings_open &= !on;
                self.folders_open = false;
                if on && self.folder.is_some() && self.names.mode != self.editor.mode {
                    return self.update(Message::NamesOf(self.editor.mode));
                }
            }
            Message::NamesOf(m) => (self.names.mode, self.names.field, self.names.offset) = (m, m.filters()[0], 0.0),
            Message::NamesIn(f) => (self.names.field, self.names.offset) = (f, 0.0),
            Message::FindKnown(s) => (self.names.search, self.names.offset) = (s, 0.0),
            Message::KnownScrolled(y) => self.names.offset = y,
            Message::ForgetName(n) => {
                self.known.forget(self.names.mode, self.names.field, &n);
                settings::save_names(&self.known);
            }
            Message::CheckNames => {
                if !self.names.queue.is_empty() {
                    return Task::none();
                }
                let queue = self.to_check();
                self.names.total = queue.len();
                self.names.check += 1;
                let n = self.names.check;
                let all: Vec<String> = queue.iter().map(|(_, n)| n.clone()).collect();
                self.names.queue = queue;
                let look = blocking(move || online::check_names(&all));
                return Task::perform(look, move |r| Message::NamesLookedUp(n, r.unwrap_or_default()));
            }
            Message::StopCheck => {
                self.names.check += 1;
                self.names.queue.clear();
            }
            Message::NamesLookedUp(n, known) => {
                if n != self.names.check {
                    return Task::none();
                }
                for (name, s) in known {
                    self.names.queue.retain(|(_, q)| *q != name);
                    self.name_checked(name, s);
                }
                settings::save_names(&self.known);
                return self.check_next();
            }
            Message::NameChecked(n, result) => {
                if n != self.names.check || self.names.queue.is_empty() {
                    return Task::none();
                }
                let (_, name) = self.names.queue.remove(0);
                match result {
                    Ok(s) => self.name_checked(name, s),
                    Err(e) => {
                        let left = self.names.queue.len() + 1;
                        self.names.queue.clear();
                        self.note = Some((format!("The check stopped with {left} names left: {e}. Press Check again later to go on."), true));
                    }
                }
                // (Not after each of thousands.)
                if self.names.queue.len().is_multiple_of(10) {
                    settings::save_names(&self.known);
                }
                return self.check_next();
            }
            Message::PickSpelling(i, online) => {
                if i < self.names.found.len() {
                    let (wrong, right) = self.names.found.remove(i);
                    self.known.pick(&wrong, if online { &right } else { &wrong });
                    settings::save_names(&self.known);
                    self.suggest();
                }
            }
            Message::Respell => {
                let changes = self.editor.respelled(&self.known);
                if changes.is_empty() {
                    return Task::none();
                }
                if let Err(e) = check_all(&changes) {
                    self.note = Some((e, true));
                    return Task::none();
                }
                return self.write(changes, Written::Edit("Spelling of names".into()), Message::Respell);
            }

            // ── Saving ──
            Message::Save => {
                if !self.editor.dirty() {
                    return Task::none();
                }
                match self.editor.changes().and_then(|c| check_all(&c).map(|()| c)) {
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
                if let Some((what, changes)) = self.editor.undo.pop() {
                    return self.write(changes.clone(), Written::Undo(what, changes), Message::Undo);
                }
            }
            Message::Saved(written, outcome) => {
                self.job = None;
                let done = self.editor.saved(written, &outcome);
                if done.again {
                    self.after = None;
                }
                if !self.editor.edits.contains_key(&FieldOrder(Field::Description)) {
                    self.reset_description();
                }
                self.note = Some((done.note, false));
                if let Some((mut path, at, playing)) = self.listen_again.take() {
                    if let Some(c) = outcome.undo.iter().find(|c| c.rename.as_ref() == Some(&path)) {
                        path = c.path.clone();
                    }
                    if self.editor.selected.contains(&path) {
                        self.player.load(path, at, playing);
                    }
                }
                self.failed = outcome.failed;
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
                settings::save(&self.settings);
            }
            Message::ShowSettings(on) => {
                self.settings_open = on;
                if on {
                    (self.names.open, self.folders_open) = (false, false);
                    return Task::perform(blocking(|| halo::find().is_some()), |r| Message::Halo(halo::Msg::Found(r.unwrap_or(false))));
                }
            }
            Message::Halo(m) => match m {
                halo::Msg::Open => return Task::perform(blocking(halo::open), |r| Message::Halo(halo::Msg::Opened(r.and_then(|r| r)))),
                halo::Msg::Found(is) | halo::Msg::Opened(Ok(is)) => self.halo_installed = is,
                halo::Msg::Opened(Err(e)) => self.note = Some((e, true)),
            },
            Message::Setting(o) => {
                let s = &mut self.settings;
                match o {
                    Opt::Split(text, on) => match s.set_split(&text, on) {
                        Ok(()) => (self.split_typed, self.split_problem) = (String::new(), None),
                        Err(why) => {
                            self.split_problem = Some(why);
                            return Task::none();
                        }
                    },
                    Opt::SplitTyped(text) => {
                        (self.split_typed, self.split_problem) = (text, None);
                        return Task::none();
                    }
                    Opt::Separator(sep) => s.name_separator = sep,
                    Opt::TidyNames(on) => s.tidy_names = on,
                    Opt::NameHints(on) => s.name_hints = on,
                    Opt::Suggestions(on) => s.show_suggestions = on,
                    Opt::Mend(on) => s.mend = on,
                    Opt::LookForUpdates(on) => s.look_for_updates = on,
                    Opt::PreviewUpdates(on) => {
                        (s.preview_updates, s.last_look) = (on, 0);
                        self.updates.said = None;
                    }
                    Opt::ImdbInName(on) => s.imdb_in_name = on,
                    Opt::KeyTyped(k) => {
                        self.key_typed = k;
                        return Task::none();
                    }
                    Opt::ForgetAll(m) => {
                        for f in s.folders(m).clone() {
                            s.forget(m, &f);
                        }
                    }
                    Opt::Reset => s.reset(),
                }
                self.use_settings();
                settings::save(&self.settings);
                // What the form shows follows the new names style.
                return self.refresh();
            }
            Message::Update(m) => return self.update_app(m),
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

    /// Finding, loading and installing a newer version.
    fn update_app(&mut self, m: Msg) -> Task<Message> {
        let u = &mut self.updates;
        match m {
            Msg::Look(asked) => {
                if u.looking || (!asked && !new_version::due(&self.settings)) {
                    return Task::none();
                }
                (u.looking, u.said) = (true, None);
                let previews = self.settings.preview_updates;
                let look = blocking(move || new_version::look(update::package(), previews));
                return Task::perform(look, move |r| Message::Update(Msg::Found(asked, r.and_then(|r| r))));
            }
            Msg::Found(asked, result) => {
                u.looking = false;
                // It is being loaded, or in place already.
                if !matches!(u.step, Step::Offered) {
                    return Task::none();
                }
                let found = new_version::found(&mut self.settings, asked, result);
                settings::save(&self.settings);
                match found {
                    Ok(new) => {
                        u.said = Some(match &new {
                            Some(n) => format!("{} is out.", n.version.label()),
                            None => "You have the newest version.".into(),
                        });
                        u.new = new;
                    }
                    Err(e) => u.said = Some(format!("Can't look for new versions: {e}.")),
                }
            }
            Msg::WhatsNew => {
                if let Some(Err(e)) = u.new.as_ref().map(|n| update::show(n.page())) {
                    self.note = Some((e, true));
                }
            }
            Msg::Later => {
                if let Some(n) = u.new.take() {
                    self.settings.skipped_version = n.tag;
                    settings::save(&self.settings);
                }
                (u.step, u.said) = (Step::Offered, None);
            }
            Msg::Get => {
                let Some(new) = u.new.clone().filter(|_| matches!(u.step, Step::Offered)) else { return Task::none() };
                if new.package == new_version::Package::Page {
                    return self.update_app(Msg::WhatsNew);
                }
                if !update::can_replace(new.package) {
                    self.note = Some(("Tagsmith can't be replaced where it is now: download the new version from its page.".into(), true));
                    return self.update_app(Msg::WhatsNew);
                }
                let (progress, stop) = (Arc::new(Progress::default()), Arc::new(AtomicBool::new(false)));
                u.step = Step::Loading(progress.clone(), stop.clone());
                let work = move || {
                    update::tidy();
                    new_version::download(&new, &update::folder(new.package), &progress, &stop)
                };
                return Task::perform(blocking(work), |r| Message::Update(Msg::Got(r.and_then(|r| r))));
            }
            Msg::Stop => {
                if let Step::Loading(_, stop) = &u.step {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            Msg::Got(Ok(file)) => {
                u.step = Step::Loaded(file.clone());
                return self.update(Message::Update(Msg::Install(file)));
            }
            Msg::Got(Err(e)) => {
                u.step = Step::Offered;
                if e != new_version::STOPPED {
                    self.note = Some((e, true));
                }
            }
            Msg::Install(file) => {
                // Not in the middle of writing files.
                if self.writing() {
                    self.after = Some(Box::new(Message::Update(Msg::Install(file))));
                    return Task::none();
                }
                let Some(package) = self.updates.new.as_ref().map(|n| n.package) else { return Task::none() };
                self.updates.step = Step::Offered;
                match update::install(package, &file) {
                    Ok(After::Quit) => return self.update(Message::CloseWindow),
                    Ok(After::Restart) => self.updates.step = Step::Restart,
                    Ok(After::Say(what)) => self.note = Some((what.into(), false)),
                    Err(e) => self.note = Some((e, true)),
                }
            }
            Msg::Restart => {
                if self.writing() {
                    self.after = Some(Box::new(Message::Update(Msg::Restart)));
                    return Task::none();
                }
                match update::restart() {
                    Ok(()) => return self.update(Message::CloseWindow),
                    Err(e) => self.note = Some((e, true)),
                }
            }
        }
        Task::none()
    }

    fn set_mode(&mut self, m: Mode) {
        self.editor.set_mode(m);
        self.names_offset = 0.0;
        self.table_offset = 0.0;
    }

    fn discard(&mut self) {
        self.editor.discard();
        self.reset_description();
    }

    /// Look for what is typed in the online dialog; the web address of a
    /// picture is loaded instead.
    fn search_online(&mut self, all: bool) -> Task<Message> {
        let (mode, covers, key) = (self.editor.mode, self.covers.clone(), self.settings.tmdb_key.clone());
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
        let (title, by, year) = (o.title.trim().to_string(), o.by.clone(), o.year.clone());
        let number = mode == Mode::Video && online::imdb(&title).is_some();
        // (Also from the dialog for links: its pictures are shown to choose from.)
        o.link &= !number;
        if online::is_address(&title) && !number {
            return Task::perform(blocking(move || online::cover(online::linked(&title), &covers)), move |r| {
                Message::OnlinePicked(n, r.and_then(|r| r))
            });
        }
        if o.link {
            o.found = Some(Vec::new());
            o.error = Some("This isn't a link. It starts with https://".into());
            return Task::none();
        }
        let ask = Ask { mode, title, by, year, language, key, all };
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
        let known = self.editor.entries.clone();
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
        let saving = Saving { covers: self.covers.clone(), journals: self.journals.clone(), video, mend: self.settings.mend };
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

    // ── What is shown ─────────────────────────────────────────────────────────

    fn refresh(&mut self) -> Task<Message> {
        if self.editor.refresh() {
            self.reset_description();
            self.note = Some(("The files you were editing are gone, so the edits were dropped.".into(), true));
        }
        self.refresh_form()
    }

    /// The selected files one can listen to.
    pub fn listenable(&self) -> impl Iterator<Item = &Entry> {
        self.editor.targets().filter(|e| self.editor.mode != Mode::Video && e.error.is_none() && player::can_play(&e.path))
    }

    /// Suggestions for the selected files, without those for what is edited;
    /// those for track names as the form stands.
    pub fn suggestions(&self) -> Vec<Suggestion> {
        if !self.settings.show_suggestions {
            return Vec::new();
        }
        let fields = self.suggestions.iter().filter(|s| !self.editor.is_edited(s.field)).cloned();
        fields.chain(self.editor.track_suggestions(&self.known)).collect()
    }

    fn suggest(&mut self) {
        self.suggestions = self.editor.suggestions(&self.known);
        self.names.respell = self.editor.respelled(&self.known).len();
    }

    /// Remember the names in the open folder's files.
    fn learn(&mut self) {
        let mut new = false;
        for m in Mode::ALL {
            new |= self.known.learn(m, self.editor.of_type(m));
        }
        if new {
            settings::save_names(&self.known);
        }
    }

    /// Names not checked online yet, nor waiting for the user's pick.
    pub fn to_check(&self) -> Vec<(Mode, String)> {
        let mut all = self.known.unchecked();
        all.retain(|(_, n)| !self.names.found.iter().any(|(wrong, _)| wrong == n));
        all
    }

    fn typed(&self, t: Typing) -> (Field, &str) {
        match t {
            Typing::Form(f) => (f, self.editor.edits.get(&FieldOrder(f)).map(String::as_str).unwrap_or("")),
            Typing::Rename => (self.editor.filter_field, &self.editor.rename_to),
        }
    }

    fn match_names(&mut self, t: Typing) {
        let (f, text) = self.typed(t);
        let found = if self.settings.name_hints { self.known.matches(self.editor.mode, f, text) } else { Vec::new() };
        self.matches = (!found.is_empty()).then_some((t, found));
    }

    fn name_checked(&mut self, name: String, s: Spelling) {
        match s {
            Spelling::Right => self.known.set(&name, State::Right),
            Spelling::Unknown => self.known.set(&name, State::Unknown),
            Spelling::Other(right) => self.names.found.push((name, right)),
            Spelling::Later => {}
        }
    }

    /// Ask for the next name of the queue.
    fn check_next(&mut self) -> Task<Message> {
        self.names.check += 1;
        let n = self.names.check;
        let Some((mode, name)) = self.names.queue.first().cloned() else { return Task::none() };
        Task::perform(blocking(move || online::check_name(mode, &name)), move |r| Message::NameChecked(n, r.and_then(|r| r)))
    }

    /// The cover the form shows: the new one, or that of the files.
    pub fn shown_cover(&self) -> Option<&image::Handle> {
        match self.editor.cover_edit {
            Some(CoverEdit::Set(_)) => self.new_cover.as_ref().map(|c| &c.0),
            Some(CoverEdit::Remove) => None,
            None => self.cover.as_ref(),
        }
    }

    /// The selection or its files changed: work out the form again.
    fn refresh_form(&mut self) -> Task<Message> {
        // It plays what is being edited, nothing else.
        if self.player.now().path.is_some_and(|p| !self.editor.selected.contains(&p)) {
            self.player.stop();
        }
        if !self.editor.edits.contains_key(&FieldOrder(Field::Description)) {
            self.reset_description();
        }
        self.suggest();
        self.cover_token += 1;
        let token = self.cover_token;
        let paths: Vec<PathBuf> = self.editor.targets().take(COVERS_COMPARED).map(|e| e.path.clone()).collect();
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
        let text = match self.editor.shared(Field::Description) {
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
        if self.job.as_ref().is_some_and(|j| !j.quiet) || matches!(self.updates.step, Step::Loading(..)) {
            all.push(iced::time::every(Duration::from_millis(100)).map(|_| Message::Tick));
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
        Message::Open(..)
            | Message::Home
            | Message::OpenRename
            | Message::SetMode(_)
            | Message::NameClicked(_)
            | Message::AddSimilar
            | Message::ClearNames
            | Message::DropFilter(_)
            | Message::Rename
            | Message::Respell
            | Message::Undo
            | Message::Search(_)
            | Message::RowClicked(_)
            | Message::SelectSame(..)
            | Message::PlayOnly(_)
            | Message::SelectAll
            | Message::CloseWindow
            | Message::Update(Msg::Install(_) | Msg::Restart)
    )
}

pub fn folder_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}
