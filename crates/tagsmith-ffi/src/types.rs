//! What the screens get and give: plain values. Fields go by a key ("Album"),
//! the name tags have in core.

use tagsmith_core::episode::Titles;
use tagsmith_core::crop::Shape;
use tagsmith_core::mode::Mode;
use tagsmith_core::{Field, Kind};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum Trouble {
    /// Edits aren't saved: ask the user to save or discard them first.
    Unsaved,
    /// To be shown as it is.
    Say { why: String },
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Unsaved => f.write_str("There are unsaved changes."),
            Trouble::Say { why } => f.write_str(why),
        }
    }
}

impl std::error::Error for Trouble {}

impl From<String> for Trouble {
    fn from(why: String) -> Trouble {
        Trouble::Say { why }
    }
}

impl From<&str> for Trouble {
    fn from(why: &str) -> Trouble {
        why.to_string().into()
    }
}

pub type Res<T> = Result<T, Trouble>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FileType {
    Music,
    Audiobooks,
    Video,
}

impl From<FileType> for Mode {
    fn from(t: FileType) -> Mode {
        match t {
            FileType::Music => Mode::Music,
            FileType::Audiobooks => Mode::Books,
            FileType::Video => Mode::Video,
        }
    }
}

impl From<Mode> for FileType {
    fn from(m: Mode) -> FileType {
        match m {
            Mode::Music => FileType::Music,
            Mode::Books => FileType::Audiobooks,
            Mode::Video => FileType::Video,
        }
    }
}

pub fn key(f: Field) -> String {
    format!("{f:?}")
}

pub fn field(key: &str) -> Res<Field> {
    Field::ALL.into_iter().find(|f| format!("{f:?}") == key).ok_or_else(|| format!("There is no field {key}.").into())
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FieldInfo {
    pub key: String,
    pub label: String,
    pub is_number: bool,
    /// Holds several names.
    pub is_list: bool,
}

pub fn info(m: Mode, f: Field) -> FieldInfo {
    FieldInfo { key: key(f), label: m.label(f).into(), is_number: f.kind() == Kind::Number, is_list: f.kind() == Kind::List }
}

/// The app's own folders.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AppFolders {
    /// Kept (`filesDir`).
    pub files: String,
    /// For temporary files (`cacheDir`).
    pub cache: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FileRow {
    pub path: String,
    pub file_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Videos only.
    pub season: String,
    /// Track, chapter or episode.
    pub number: String,
    /// For each of `Session::columns`.
    pub cells: Vec<String>,
    pub size: u64,
    pub selected: bool,
    /// Why its tags can't be read; it can't be edited then.
    pub problem: Option<String>,
    /// Repair would help.
    pub repairable: bool,
}

/// Of the file list, where there is room for a table.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ColumnInfo {
    /// Empty = the file name.
    pub field_key: String,
    pub label: String,
    /// Compared with the others.
    pub width: f32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NameRow {
    /// Empty = files without one.
    pub name: String,
    pub files: u32,
    pub ticked: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NamesList {
    pub field: FieldInfo,
    pub names: Vec<NameRow>,
    pub search: String,
    pub rename_to: String,
    /// Files a rename would change.
    pub rename_files: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Filter {
    pub field: FieldInfo,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Sorting {
    pub field: String,
    pub down: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Overview {
    pub folder: Option<String>,
    pub file_type: FileType,
    pub music: u32,
    pub audiobooks: u32,
    pub videos: u32,
    pub shown: u32,
    pub selected: u32,
    pub unsaved: bool,
    /// What Undo would take back.
    pub undo: Option<String>,
    pub query: String,
    pub sorting: Option<Sorting>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FormField {
    pub field: FieldInfo,
    /// In the box: what is typed, else what the files have.
    pub text: String,
    /// The files have different values and nothing is typed.
    pub differs: bool,
    pub edited: bool,
    /// Set for each file in the list of titles instead (several selected).
    pub per_file: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Form {
    /// Always shown, in this order.
    pub main: Vec<FormField>,
    /// Behind "More fields".
    pub more: Vec<FormField>,
    /// Of one selected file: its name without extension.
    pub file_name: Option<String>,
    pub file_name_edited: bool,
    /// The file name that the title gives, if it isn't that already.
    pub file_name_from_title: Option<String>,
    pub title_from_file_name: Option<String>,
    pub whole_album: bool,
    pub album_mates: u32,
    /// Typed names that will go into the tracks because the title changed.
    pub tracks_following: u32,
    pub tracks_follow: bool,
    /// The button that offers what the names of the videos say.
    pub suggested: Option<String>,
}

/// An IMDb number and the selected files.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct ImdbState {
    /// It is in them already (saved or not).
    pub kept: bool,
    /// Keeping it changes the file name too.
    pub renames: bool,
}

/// The titles to give episodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EpisodeTitles {
    Show,
    Name,
    Keep,
}

impl From<EpisodeTitles> for Titles {
    fn from(t: EpisodeTitles) -> Titles {
        match t {
            EpisodeTitles::Show => Titles::Show,
            EpisodeTitles::Name => Titles::Name,
            EpisodeTitles::Keep => Titles::Keep,
        }
    }
}

impl From<Titles> for EpisodeTitles {
    fn from(t: Titles) -> EpisodeTitles {
        match t {
            Titles::Show => EpisodeTitles::Show,
            Titles::Name => EpisodeTitles::Name,
            Titles::Keep => EpisodeTitles::Keep,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TitleChoice {
    pub titles: EpisodeTitles,
    pub label: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EpisodeRow {
    pub file_name: String,
    /// No episode: only the title and year count.
    pub film: bool,
    pub year: String,
    /// The new names of audio and subtitles.
    pub tracks: Vec<String>,
    /// Empty when it isn't known, as is the season.
    pub show: String,
    pub season: String,
    pub episode: String,
    pub old_title: String,
    pub title: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EpisodePlan {
    pub titles: Vec<TitleChoice>,
    pub rows: Vec<EpisodeRow>,
}

/// One line of the list of titles and numbers.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TitleRow {
    pub path: String,
    pub file_name: String,
    pub title: String,
    pub number: String,
    pub title_edited: bool,
    pub number_edited: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TrackRow {
    pub id: u64,
    /// "Video", "Audio 1"
    pub label: String,
    pub language: String,
    pub codec: String,
    pub name: String,
    pub differs: bool,
    pub edited: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Hint {
    /// To accept or keep it; good until something else changes.
    pub id: u32,
    pub label: String,
    pub from: String,
    pub to: String,
    pub why: String,
    pub files: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SameTag {
    pub field: FieldInfo,
    pub value: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FailedFile {
    pub path: String,
    pub file_name: String,
    pub why: String,
    pub repairable: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Saved {
    pub note: String,
    /// Their edits are still there.
    pub failed: Vec<FailedFile>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Recovered {
    pub path: String,
    /// None = its old tags are back.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct Working {
    /// Files found so far, while `total` isn't known yet (0).
    pub found: u64,
    pub done: u64,
    pub total: u64,
    /// Within the file, for a large one.
    pub bytes: u64,
    pub bytes_total: u64,
}

// ── Covers ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, uniffi::Record)]
pub struct CoverView {
    /// None = no cover.
    pub picture: Option<Vec<u8>>,
    /// Not saved yet.
    pub is_new: bool,
    /// The selected files have different ones; the first is shown.
    pub differs: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CoverSearch {
    pub title: String,
    /// Artist, author, or a video's year (see `by_label`).
    pub by: String,
    pub by_label: String,
    /// Music and audiobooks.
    pub year: String,
    /// "Any language" or one of `languages()`.
    pub language: String,
    /// Ask every source.
    pub all_sources: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CoverPicture {
    pub thumb: String,
    pub full: String,
    pub wide: bool,
    pub source: String,
    /// Where more pictures of it are; for `more_pictures`.
    pub more: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CoverChoice {
    pub title: String,
    pub by: String,
    pub info: String,
    pub source: String,
    /// Its IMDb number; else `imdb_at` may tell where to ask.
    pub imdb: String,
    pub imdb_at: String,
    pub pictures: Vec<CoverPicture>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CoverAnswer {
    pub choices: Vec<CoverChoice>,
    pub problem: Option<String>,
    /// There are sources that weren't asked.
    pub more_sources: bool,
    /// Found by its IMDb number: the first choice is the one.
    pub sure: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CropShape {
    Free,
    Square,
    Vertical,
    Horizontal,
}

impl From<CropShape> for Shape {
    fn from(s: CropShape) -> Shape {
        match s {
            CropShape::Free => Shape::Free,
            CropShape::Square => Shape::Square,
            CropShape::Vertical => Shape::Vertical,
            CropShape::Horizontal => Shape::Horizontal,
        }
    }
}

impl From<Shape> for CropShape {
    fn from(s: Shape) -> CropShape {
        match s {
            Shape::Free => CropShape::Free,
            Shape::Square => CropShape::Square,
            Shape::Vertical => CropShape::Vertical,
            Shape::Horizontal => CropShape::Horizontal,
        }
    }
}

/// In the picture's own pixels.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct CropArea {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CropStart {
    /// Of the picture itself.
    pub width: u32,
    pub height: u32,
    /// To draw: four bytes a pixel, red first.
    pub shown: Vec<u8>,
    pub shown_width: u32,
    pub shown_height: u32,
    pub shapes: Vec<CropShape>,
    pub shape: CropShape,
    pub area: CropArea,
}

// ── Renaming a book's files, names page, settings ─────────────────────────────

#[derive(Debug, Clone, uniffi::Record)]
pub struct RenameRow {
    pub file_name: String,
    pub number: String,
    pub new_name: String,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct RenameView {
    pub pattern: String,
    pub problem: Option<String>,
    pub rows: Vec<RenameRow>,
    /// More than one = probably not meant.
    pub books: u32,
    pub ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NameState {
    New,
    Right,
    Unknown,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct KnownName {
    pub name: String,
    pub state: NameState,
}

/// Another spelling found online, for the user to pick.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Spelt {
    pub name: String,
    pub online: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NameSplit {
    pub text: String,
    pub label: String,
    pub on: bool,
    /// Added by the user.
    pub own: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NameJoiner {
    pub text: String,
    pub label: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Options {
    pub light: bool,
    /// What can separate names; changed with `set_split`.
    pub splits: Vec<NameSplit>,
    /// What can be written between names.
    pub joiners: Vec<NameJoiner>,
    /// Written between names.
    pub name_separator: String,
    pub tidy_names: bool,
    pub name_hints: bool,
    pub show_suggestions: bool,
    pub video_direct: bool,
    pub mend: bool,
    pub cover_language: String,
    /// An IMDb number that is kept goes into the file name too.
    pub imdb_in_name: bool,
    pub tmdb_key: String,
    /// 0 to 1.
    pub volume: f32,
    /// Look for a newer version of the app at the start.
    pub look_for_updates: bool,
    /// Offer previews too.
    pub preview_updates: bool,
}

/// A newer version of the app.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NewVersion {
    /// "0.1.2 (Stable)"
    pub label: String,
    /// Where one can read what is new.
    pub page: String,
}
