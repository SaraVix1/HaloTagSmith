//! What is remembered between runs. Where that is kept is up to each app.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::mode::Mode;
use crate::online::Language;

const HISTORY: usize = 50;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
}

impl Settings {
    /// From the text of a settings file; what it lacks gets its default.
    pub fn parse(text: &str) -> Settings {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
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
