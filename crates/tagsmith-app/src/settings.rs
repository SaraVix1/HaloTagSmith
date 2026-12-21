//! Where the desktop app's files live.

use std::path::PathBuf;

use tagsmith_core::settings::Settings;

const APP: &str = "com.saravix.halotagsmith";

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join(APP).join("settings.json"))
}

pub fn load() -> Settings {
    let text = file().and_then(|f| std::fs::read_to_string(f).ok());
    text.map(|t| Settings::parse(&t)).unwrap_or_default()
}

/// Best effort: the app works the same without it.
pub fn save(settings: &Settings) {
    // Tests must not touch the user's settings.
    if cfg!(test) {
        return;
    }
    let Some(f) = file() else { return };
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&f, settings.to_text()) {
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
    let base = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
    base.join(APP).join("journals")
}
