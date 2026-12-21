//! What the app remembers between runs, and where its files live.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::form::Mode;
use crate::online::Language;

const APP: &str = "com.saravix.halotagsmith";
const HISTORY: usize = 50;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub light: bool,
    /// Folders opened before, newest first.
    pub music_folders: Vec<PathBuf>,
    pub book_folders: Vec<PathBuf>,
    pub video_folders: Vec<PathBuf>,
    /// From before there was a list per type.
    #[serde(skip_serializing)]
    recent: Vec<PathBuf>,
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
}

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join(APP).join("settings.json"))
}

impl Settings {
    pub fn load() -> Settings {
        let text = file().and_then(|f| std::fs::read_to_string(f).ok());
        text.map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Settings {
        let mut s: Settings = serde_json::from_str(text).unwrap_or_default();
        // It isn't known which they were: list them under both.
        for r in std::mem::take(&mut s.recent) {
            for list in [&mut s.music_folders, &mut s.book_folders] {
                if !list.contains(&r) {
                    list.push(r.clone());
                }
            }
        }
        s
    }

    /// Best effort: the app works the same without it.
    pub fn save(&self) {
        // Tests must not touch the user's settings.
        if cfg!(test) {
            return;
        }
        let Some(f) = file() else { return };
        let Ok(text) = serde_json::to_string_pretty(self) else { return };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&f, text) {
            eprintln!("Can't save {}: {e}", f.display());
        }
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

/// Where this run keeps replaced covers for undo; removed on exit.
pub fn covers_dir() -> PathBuf {
    let base = dirs::cache_dir().map(|c| c.join(APP)).unwrap_or_else(|| std::env::temp_dir().join(APP));
    base.join(format!("undo-{}", std::process::id()))
}

/// Where video saves keep what is needed after a crash (see `video::recover`).
pub fn journals_dir() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
    base.join(APP).join("journals")
}
