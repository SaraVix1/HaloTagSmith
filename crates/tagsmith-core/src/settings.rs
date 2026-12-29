//! What is remembered between runs. Where that is kept is up to each app.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::mode::Mode;
use crate::online::Language;

const HISTORY: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub light: bool,
    /// Folders opened before, newest first.
    pub music_folders: Vec<PathBuf>,
    pub book_folders: Vec<PathBuf>,
    pub video_folders: Vec<PathBuf>,
    /// Relative column widths of the file list; empty = the defaults.
    pub music_columns: Vec<f32>,
    pub book_columns: Vec<f32>,
    pub video_columns: Vec<f32>,
    /// Save videos in the file itself instead of through a copy.
    pub video_direct: bool,
    /// The user's own key for posters from TMDB.
    pub tmdb_key: String,
    /// Of the covers searched online.
    pub cover_language: Language,
    /// Of the player, 0 to 1; none = full.
    pub volume: Option<f32>,
    /// The characters that separate names inside a value.
    pub split_at: String,
    /// What is written between names when saving.
    pub name_separator: String,
    /// A saved file's other name fields are written with `name_separator` too.
    pub tidy_names: bool,
    /// Names known from other files are offered while typing.
    pub name_hints: bool,
    /// Tags that look wrong are pointed out above the form.
    pub show_suggestions: bool,
    /// Files other programs left damaged are mended while saving.
    pub mend: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            light: false,
            music_folders: Vec::new(),
            book_folders: Vec::new(),
            video_folders: Vec::new(),
            music_columns: Vec::new(),
            book_columns: Vec::new(),
            video_columns: Vec::new(),
            video_direct: false,
            tmdb_key: String::new(),
            cover_language: Language::default(),
            volume: None,
            split_at: crate::names::DELIMITERS.iter().collect(),
            name_separator: crate::names::SEPARATOR.to_string(),
            tidy_names: true,
            name_hints: true,
            show_suggestions: true,
            mend: true,
        }
    }
}

impl Settings {
    /// From the text of a settings file; what it lacks gets its default.
    pub fn parse(text: &str) -> Settings {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Every option as it first was; the folders opened, column widths and
    /// TMDB key stay.
    pub fn reset(&mut self) {
        let keep = std::mem::take(self);
        *self = Settings {
            music_folders: keep.music_folders,
            book_folders: keep.book_folders,
            video_folders: keep.video_folders,
            music_columns: keep.music_columns,
            book_columns: keep.book_columns,
            video_columns: keep.video_columns,
            tmdb_key: keep.tmdb_key,
            ..Settings::default()
        };
    }

    /// How names are split and joined, as these settings say.
    pub fn style(&self) -> crate::names::Style {
        crate::names::Style::new(&self.split_at, &self.name_separator)
    }

    pub fn folders(&self, m: Mode) -> &Vec<PathBuf> {
        match m {
            Mode::Music => &self.music_folders,
            Mode::Books => &self.book_folders,
            Mode::Video => &self.video_folders,
        }
    }

    fn folders_mut(&mut self, m: Mode) -> &mut Vec<PathBuf> {
        match m {
            Mode::Music => &mut self.music_folders,
            Mode::Books => &mut self.book_folders,
            Mode::Video => &mut self.video_folders,
        }
    }

    pub fn opened(&mut self, m: Mode, folder: &Path) {
        self.forget(m, folder);
        let list = self.folders_mut(m);
        list.insert(0, folder.to_path_buf());
        list.truncate(HISTORY);
    }

    pub fn forget(&mut self, m: Mode, folder: &Path) {
        self.folders_mut(m).retain(|r| r != folder);
    }

    pub fn columns(&mut self, m: Mode) -> &mut Vec<f32> {
        match m {
            Mode::Music => &mut self.music_columns,
            Mode::Books => &mut self.book_columns,
            Mode::Video => &mut self.video_columns,
        }
    }
}
