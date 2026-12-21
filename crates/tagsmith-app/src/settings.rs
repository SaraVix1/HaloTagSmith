//! What the app remembers between runs, and where its files live.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const APP: &str = "com.saravix.halotagsmith";
const RECENT: usize = 6;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub light: bool,
    /// Folders opened before, newest first.
    pub recent: Vec<PathBuf>,
    /// Relative column widths of the file list; empty = the defaults.
    pub music_columns: Vec<f32>,
    pub book_columns: Vec<f32>,
}

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join(APP).join("settings.json"))
}

impl Settings {
    pub fn load() -> Settings {
        let text = file().and_then(|f| std::fs::read_to_string(f).ok());
        text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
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

    pub fn opened(&mut self, folder: &Path) {
        self.recent.retain(|r| r != folder);
        self.recent.insert(0, folder.to_path_buf());
        self.recent.truncate(RECENT);
    }
}

/// Where this run keeps replaced covers for undo; removed on exit.
pub fn covers_dir() -> PathBuf {
    let base = dirs::cache_dir().map(|c| c.join(APP)).unwrap_or_else(|| std::env::temp_dir().join(APP));
    base.join(format!("undo-{}", std::process::id()))
}
