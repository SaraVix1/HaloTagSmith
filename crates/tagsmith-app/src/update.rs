//! Newer versions of Tagsmith: how this one was installed, and putting the
//! new one in its place. Finding and downloading is `tagsmith_core::update`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tagsmith_core::folder::Progress;
use tagsmith_core::update::{Package, Update};

#[derive(Debug, Clone)]
pub enum Msg {
    /// Look for a newer version; `true` = the user asked.
    Look(bool),
    Found(bool, Result<Option<Update>, String>),
    WhatsNew,
    /// Not this version.
    Later,
    Get,
    Stop,
    Got(Result<PathBuf, String>),
    /// Put the downloaded one in place.
    Install(PathBuf),
    Restart,
}

/// How far it is.
#[derive(Debug, Clone, Default)]
pub enum Step {
    #[default]
    Offered,
    Loading(Arc<Progress>, Arc<AtomicBool>),
    /// Loaded, but the user went on editing instead of installing.
    Loaded(PathBuf),
    /// In place: it is used from the next start.
    Restart,
}

/// Belongs to the run, not to the open folder.
#[derive(Debug, Clone, Default)]
pub struct Updates {
    pub new: Option<Update>,
    pub step: Step,
    pub looking: bool,
    /// What came of a look the user asked for.
    pub said: Option<String>,
}

/// What this program was installed with. Slow: asks the system's packages.
pub fn package() -> Package {
    if !cfg!(target_arch = "x86_64") {
        return Package::Page;
    }
    let Ok(exe) = std::env::current_exe() else { return Package::Page };
    if cfg!(windows) {
        // Only the setup leaves its uninstaller there.
        let own = exe.parent().is_some_and(|d| d.join("uninstall.exe").exists());
        let programs = std::env::var_os("ProgramFiles").is_some_and(|p| exe.starts_with(p));
        return if own { Package::Setup } else if programs { Package::Msi } else { Package::Page };
    }
    if cfg!(target_os = "linux") {
        if appimage().is_some() {
            return Package::AppImage;
        }
        let owned = |by: &str, how: &str| Command::new(by).arg(how).arg(&exe).output().is_ok_and(|o| o.status.success());
        if owned("dpkg", "-S") {
            return Package::Deb;
        }
        if owned("rpm", "-qf") {
            return Package::Rpm;
        }
    }
    Package::Page
}

/// The AppImage this program runs from.
pub fn appimage() -> Option<PathBuf> {
    let (file, dir) = (std::env::var_os("APPIMAGE")?, std::env::var_os("APPDIR")?);
    // They are passed on to programs started from another AppImage.
    std::env::current_exe().ok()?.starts_with(dir).then(|| file.into())
}

/// Where the new version is loaded to: an AppImage beside the old one, so
/// that it only has to be renamed.
pub fn folder(package: Package) -> PathBuf {
    let beside = (package == Package::AppImage).then(appimage).flatten();
    match beside.as_deref().and_then(Path::parent) {
        Some(d) => d.to_path_buf(),
        None => crate::settings::updates_dir(),
    }
}

/// Take away what was loaded for an earlier update.
pub fn tidy() {
    if !cfg!(test) {
        let _ = std::fs::remove_dir_all(crate::settings::updates_dir());
    }
}

/// Whether the new version can be put where the old one is.
pub fn can_replace(package: Package) -> bool {
    package != Package::AppImage || tempfile::tempfile_in(folder(package)).is_ok()
}

/// What follows an install.
#[derive(Debug, PartialEq, Eq)]
pub enum After {
    /// The installer replaces this program: make room.
    Quit,
    Restart,
    /// The system's installer is open.
    Say(&'static str),
}

pub fn install(package: Package, file: &Path) -> Result<After, String> {
    let start = |c: &mut Command| c.spawn().map(|_| ()).map_err(|e| format!("Can't start the installer: {e}"));
    match package {
        // Shows how far it is, asks nothing, and starts the new version.
        Package::Setup => start(Command::new(file).args(["/P", "/R"])).map(|()| After::Quit),
        Package::Msi => start(Command::new("msiexec").arg("/i").arg(file)).map(|()| After::Quit),
        Package::AppImage => {
            let old = appimage().ok_or("Can't find the AppImage this runs from.")?;
            swap(file, &old).map(|()| After::Restart)
        }
        Package::Deb | Package::Rpm => {
            show(file.as_os_str())?;
            Ok(After::Say("Install it in the window that opens, then start Tagsmith again."))
        }
        Package::Apk | Package::Page => Err("Download the new version from its page.".into()),
    }
}

/// `new` takes the place, the name and the permissions of `old`. (The running
/// program keeps the old one until it ends.)
fn swap(new: &Path, old: &Path) -> Result<(), String> {
    let done = std::fs::metadata(old).and_then(|m| std::fs::set_permissions(new, m.permissions())).and_then(|()| std::fs::rename(new, old));
    done.map_err(|e| {
        let _ = std::fs::remove_file(new);
        format!("Can't replace {}: {e}", old.display())
    })
}

/// Start the AppImage again, for when this one has ended.
pub fn restart() -> Result<(), String> {
    let file = appimage().ok_or("Can't find the AppImage this runs from.")?;
    crate::once::let_go();
    clean(&mut Command::new(file)).spawn().map(|_| ()).map_err(|e| format!("Can't start Tagsmith again: {e}"))
}

/// Open a web page or a file with the program the system has for it.
pub fn show(what: impl Into<OsString>) -> Result<(), String> {
    let mut c = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" })
    };
    let mut child = clean(c.arg(what.into())).spawn().map_err(|e| format!("Can't open it: {e}"))?;
    // Nothing waits for it otherwise, and it would stay as a zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Without what an AppImage puts in for itself: its libraries would break
/// other programs.
pub fn clean(c: &mut Command) -> &mut Command {
    let Some(dir) = std::env::var("APPDIR").ok().filter(|_| appimage().is_some()) else { return c };
    for (k, v) in std::env::vars() {
        if let Some(rest) = without(&v, &dir) {
            if rest.is_empty() {
                c.env_remove(k);
            } else {
                c.env(k, rest);
            }
        }
    }
    c.env_remove("APPIMAGE").env_remove("ARGV0").env_remove("OWD")
}

/// A list of paths without those in `dir`; none when it has none of them.
fn without(paths: &str, dir: &str) -> Option<String> {
    let inside = |p: &&str| Path::new(p).starts_with(dir);
    let all: Vec<&str> = paths.split(':').collect();
    all.iter().any(inside).then(|| all.into_iter().filter(|p| !p.is_empty() && !inside(p)).collect::<Vec<_>>().join(":"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appimage_leaves_nothing_of_itself() {
        assert_eq!(without("/tmp/.mount_a/usr/lib:/opt/lib:", "/tmp/.mount_a").as_deref(), Some("/opt/lib"));
        assert_eq!(without("/tmp/.mount_a/usr/lib", "/tmp/.mount_a").as_deref(), Some(""));
        assert_eq!(without("/usr/bin:/bin", "/tmp/.mount_a"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_new_one_takes_the_old_ones_place() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("Tagsmith.AppImage"), dir.path().join("halo-tagsmith_0.1.2.AppImage"));
        std::fs::write(&old, "old").unwrap();
        std::fs::set_permissions(&old, PermissionsExt::from_mode(0o750)).unwrap();
        std::fs::write(&new, "new").unwrap();
        swap(&new, &old).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "new");
        assert_eq!(old.metadata().unwrap().permissions().mode() & 0o777, 0o750);
        assert!(!new.exists() && swap(&new, &old).is_err() && old.exists());
    }
}
