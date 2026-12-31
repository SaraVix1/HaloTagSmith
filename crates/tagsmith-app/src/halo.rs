//! Halo Music Player, the player of the family: find the installed one and
//! open it, or its download page.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::update;

const PAGE: &str = "https://github.com/SaraVix1/HaloMusicPlayer/releases/latest";

#[derive(Debug, Clone)]
pub enum Msg {
    /// Whether it is installed.
    Found(bool),
    Open,
    Opened(Result<bool, String>),
}

/// The installed Halo, if any.
pub fn find() -> Option<PathBuf> {
    let home = dirs::home_dir();
    if cfg!(windows) {
        // The setup .exe installs for the user, the .msi for everyone.
        return ["LOCALAPPDATA", "ProgramFiles", "ProgramW6432"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|d| PathBuf::from(d).join("Halo Music Player").join("halo.exe"))
            .find(|p| p.is_file());
    }
    if cfg!(target_os = "macos") {
        return [Some(PathBuf::from("/Applications")), home.map(|h| h.join("Applications"))]
            .into_iter()
            .flatten()
            .map(|d| d.join("Halo Music Player.app/Contents/MacOS/halo"))
            .find(|p| p.is_file());
    }
    let mut images: Vec<PathBuf> = home.iter().flat_map(|h| [h.join("Applications"), h.join(".local/bin")]).collect();
    // Beside Tagsmith's own AppImage.
    images.extend(update::appimage().and_then(|a| a.parent().map(Path::to_path_buf)));
    // Not all of PATH: other programs are called "halo" too.
    find_in(Path::new("/usr/bin/halo"), &images)
}

/// `installed`, else the newest `halo_*.AppImage` in `images`.
fn find_in(installed: &Path, images: &[PathBuf]) -> Option<PathBuf> {
    if runs(installed) {
        return Some(installed.to_path_buf());
    }
    images
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            // Tagsmith's own are `halo-tagsmith_*`.
            name.starts_with("halo_") && name.ends_with(".appimage") && runs(&e.path())
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// A program the user may run.
fn runs(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    p.is_file()
}

/// Start Halo; one that runs already comes to the front. Not installed: show
/// its download page. Says whether it is installed.
pub fn open() -> Result<bool, String> {
    let Some(program) = find() else { return update::show(PAGE).map(|()| false) };
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = update::clean(&mut c).spawn().map_err(|e| format!("Can't start Halo Music Player: {e}"))?;
    // Nothing waits for it otherwise, and it would stay as a zombie.
    std::thread::spawn(move || child.wait());
    Ok(true)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn finds_a_halo_that_runs() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (installed, images) = (dir.path().join("halo"), [dir.path().join("none"), dir.path().to_path_buf()]);
        let put = |p: &Path, mode| {
            std::fs::write(p, "").unwrap();
            std::fs::set_permissions(p, PermissionsExt::from_mode(mode)).unwrap();
        };
        assert_eq!(find_in(&installed, &images), None);
        put(&dir.path().join("halo-tagsmith_0.1.2_x86_64.AppImage"), 0o755);
        assert_eq!(find_in(&installed, &images), None, "Tagsmith isn't Halo");
        let image = dir.path().join("halo_0.1.9_x86_64.AppImage");
        put(&image, 0o644);
        assert_eq!(find_in(&installed, &images), None, "may not run");
        put(&image, 0o755);
        assert_eq!(find_in(&installed, &images), Some(image));
        put(&installed, 0o755);
        assert_eq!(find_in(&installed, &images), Some(installed.clone()), "the installed one first");
    }
}
