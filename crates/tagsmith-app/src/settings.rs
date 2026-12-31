//! Where the desktop app's files live.

use std::path::PathBuf;

use tagsmith_core::known::Known;
use tagsmith_core::settings::Settings;

const APP: &str = "com.saravix.halotagsmith";

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join(APP).join("settings.json"))
}

pub fn load() -> Settings {
    let text = file().and_then(|f| std::fs::read_to_string(f).ok());
    text.map(|t| Settings::parse(&t)).unwrap_or_default()
}

pub fn save(settings: &Settings) {
    write(file(), settings.to_text());
}

/// The names memory has its own file.
fn names_file() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join(APP).join("names.json"))
}

pub fn load_names() -> Known {
    let text = names_file().and_then(|f| std::fs::read_to_string(f).ok());
    text.map(|t| Known::parse(&t)).unwrap_or_default()
}

pub fn save_names(known: &Known) {
    write(names_file(), known.to_text());
}

/// Best effort: the app works the same without these files.
fn write(file: Option<PathBuf>, text: String) {
    // Tests must not touch the user's files.
    if cfg!(test) {
        return;
    }
    let Some(f) = file else { return };
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Through a second file: cut off half way, the old one is still whole.
    let new = f.with_extension("new");
    if let Err(e) = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &f)) {
        eprintln!("Can't save {}: {e}", f.display());
    }
}

/// Where this run keeps replaced covers for undo; removed on exit.
pub fn covers_dir() -> PathBuf {
    let base = dirs::cache_dir().map(|c| c.join(APP)).unwrap_or_else(|| std::env::temp_dir().join(APP));
    base.join(format!("undo-{}", std::process::id()))
}

/// Where video saves keep what is needed after a crash (see `video::recover`).
pub fn journals_dir() -> PathBuf {
    data_dir().join("journals")
}

/// What stays on this computer.
pub fn data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join(APP)
}

/// Where new versions of Tagsmith are loaded to.
pub fn updates_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(APP).join("update")
}
