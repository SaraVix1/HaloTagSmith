//! Newer versions of the app itself, from its releases on GitHub. Only the
//! list of releases is asked for; nothing about the user is sent. What to do
//! with a downloaded package is up to each app.

use std::cmp::Ordering;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::folder::Progress;
use crate::online;
use crate::settings::Settings;

const PAGE: &str = "https://github.com/SaraVix1/HaloTagSmith/releases";
/// A build for testing can look elsewhere.
const LIST: &str = match option_env!("TAGSMITH_RELEASES") {
    Some(url) => url,
    None => "https://api.github.com/repos/SaraVix1/HaloTagSmith/releases",
};

const A_DAY: u64 = 24 * 60 * 60;
/// No package is anywhere near this large.
const MOST: u64 = 500 * 1024 * 1024;

// ── Versions ──────────────────────────────────────────────────────────────────

/// What a build is. In this order: a preview comes before its stable version.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Build {
    /// Not from the releases.
    #[default]
    Own,
    Preview(u32),
    Stable,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub number: (u32, u32, u32),
    pub build: Build,
}

impl Version {
    /// From a release's tag: `v0.1.2` or `v0.1.2-preview.7`. Others, such as
    /// those of test builds, are none.
    pub fn of_tag(tag: &str) -> Option<Version> {
        let (number, rest) = match tag.strip_prefix('v')?.split_once('-') {
            Some((n, rest)) => (n, Some(rest)),
            None => (tag.strip_prefix('v')?, None),
        };
        let build = match rest {
            None => Build::Stable,
            Some(r) => Build::Preview(r.strip_prefix("preview.")?.parse().ok()?),
        };
        Some(Version { number: number_of(number)?, build })
    }

    /// Of this program: the release's tag is put in when it is built for one.
    pub fn this() -> Version {
        let own = || Version { number: number_of(env!("CARGO_PKG_VERSION")).unwrap_or_default(), build: Build::Own };
        option_env!("TAGSMITH_TAG").and_then(Version::of_tag).unwrap_or_else(own)
    }

    /// "0.1.2 (Stable)"
    pub fn label(&self) -> String {
        let (a, b, c) = self.number;
        match self.build {
            Build::Own => format!("{a}.{b}.{c} (own build)"),
            Build::Preview(n) => format!("{a}.{b}.{c} (Preview {n})"),
            Build::Stable => format!("{a}.{b}.{c} (Stable)"),
        }
    }
}

fn number_of(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.split('.').map(|p| p.parse().ok());
    let number = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(number)
}

// ── Looking ───────────────────────────────────────────────────────────────────

/// The package this program was installed with, and is updated with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Package {
    Apk,
    Setup,
    Msi,
    AppImage,
    Deb,
    Rpm,
    /// Only the release's page can be shown.
    #[default]
    Page,
}

impl Package {
    /// How the names of these files end.
    fn ending(self) -> &'static str {
        match self {
            // One for each kind of processor: that of this program.
            Package::Apk if cfg!(target_arch = "aarch64") => "_android-arm64-v8a.apk",
            Package::Apk if cfg!(target_arch = "arm") => "_android-armeabi-v7a.apk",
            Package::Apk => "_android-x86_64.apk",
            Package::Setup => "-setup.exe",
            Package::Msi => ".msi",
            Package::AppImage => ".AppImage",
            Package::Deb => ".deb",
            Package::Rpm => ".rpm",
            Package::Page if cfg!(target_os = "macos") => ".dmg",
            Package::Page => "",
        }
    }
}

/// A newer version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    pub tag: String,
    pub version: Version,
    pub package: Package,
    pub size: u64,
    file: String,
    url: String,
    sum: String,
}

impl Update {
    /// Where one can read what is new, and download it by hand.
    pub fn page(&self) -> String {
        format!("{PAGE}/tag/{}", self.tag)
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether to look by itself now: at most once a day while nothing is new,
/// and never in a build of one's own.
pub fn due(settings: &Settings) -> bool {
    // (A clock set back must not stop it for long.)
    let waited = now().abs_diff(settings.last_look) >= A_DAY;
    settings.look_for_updates && waited && Version::this().build != Build::Own
}

/// The newest version there is, if it is newer than this one. Slow.
pub fn look(package: Package, previews: bool) -> Result<Option<Update>, String> {
    look_at(LIST, Version::this(), package, previews)
}

fn look_at(list: &str, this: Version, package: Package, previews: bool) -> Result<Option<Update>, String> {
    let j = online::json(list, &[("per_page", "50")])?;
    let all = j.as_array().ok_or("an answer that makes no sense")?;
    Ok(all.iter().filter_map(|r| update(r, package)).filter(|u| u.version > this && (previews || u.version.build == Build::Stable)).max_by(newer))
}

fn newer(a: &Update, b: &Update) -> Ordering {
    a.version.cmp(&b.version)
}

/// What is said of a look the user asked for, or none when it is to be kept
/// quiet. Remembers when nothing was new.
pub fn found(settings: &mut Settings, asked: bool, result: Result<Option<Update>, String>) -> Result<Option<Update>, String> {
    let found = result?.filter(|u| asked || u.tag != settings.skipped_version);
    if found.is_none() {
        settings.last_look = now();
    }
    Ok(found)
}

/// None when the release isn't for everyone, or lacks the package (they come
/// one by one).
fn update(r: &serde_json::Value, package: Package) -> Option<Update> {
    let tag = r["tag_name"].as_str()?;
    let version = Version::of_tag(tag)?;
    let preview = r["prerelease"].as_bool()?;
    if r["draft"].as_bool()? || preview != matches!(version.build, Build::Preview(_)) {
        return None;
    }
    let file = r["assets"].as_array()?.iter().find(|a| {
        a["state"].as_str() == Some("uploaded") && a["name"].as_str().is_some_and(|n| n.ends_with(package.ending()))
    })?;
    Some(Update {
        tag: tag.into(),
        version,
        package,
        size: file["size"].as_u64()?,
        file: file["name"].as_str()?.into(),
        url: file["browser_download_url"].as_str()?.into(),
        sum: file["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or_default().to_lowercase(),
    })
}

// ── Downloading ───────────────────────────────────────────────────────────────

/// Said when the user stopped it.
pub const STOPPED: &str = "Stopped.";

/// Get the package into `folder`, under its own name, and check that it is
/// whole. Slow; `stop` ends it.
pub fn download(update: &Update, folder: &Path, progress: &Progress, stop: &AtomicBool) -> Result<PathBuf, String> {
    // A name, not a path.
    let name = Path::new(&update.file).file_name().filter(|n| *n == update.file.as_str()).ok_or("The new version has an odd file name.")?;
    if update.sum.len() != 64 || update.size > MOST {
        return Err("The new version can't be checked, so it isn't used.".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("Can't write to {}: {e}", folder.display()))?;
    // Gone by itself unless it is whole.
    let mut part = tempfile::Builder::new()
        .prefix(".tagsmith-update")
        .tempfile_in(folder)
        .map_err(|e| format!("Can't write to {}: {e}", folder.display()))?;
    fetch(update, part.as_file_mut(), progress, stop)?;
    let to = folder.join(name);
    part.persist(&to).map_err(|e| format!("Can't write {}: {}", to.display(), e.error))?;
    Ok(to)
}

fn fetch(update: &Update, to: &mut File, progress: &Progress, stop: &AtomicBool) -> Result<(), String> {
    const CUT: &str = "The download was cut off. Try again.";
    progress.bytes_total.store(update.size, Relaxed);
    // No limit on all of it: a slow connection may take long.
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(12)).timeout_read(Duration::from_secs(30)).build();
    let answer = agent.get(&update.url).set("User-Agent", online::AGENT).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("The download failed: error {code}."),
        ureq::Error::Transport(_) => "The download failed: no connection.".to_string(),
    })?;
    // One byte more would show that it is another file.
    let mut from = answer.into_reader().take(update.size + 1);
    let (mut sum, mut done, mut some) = (Sha256::new(), 0, vec![0; 64 * 1024]);
    loop {
        if stop.load(Relaxed) {
            return Err(STOPPED.into());
        }
        let n = match from.read(&mut some) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(CUT.into()),
        };
        sum.update(&some[..n]);
        to.write_all(&some[..n]).map_err(|e| format!("Can't store the new version: {e}"))?;
        done += n as u64;
        progress.bytes.store(done, Relaxed);
    }
    if done < update.size {
        return Err(CUT.into());
    }
    let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if sum != update.sum {
        return Err("The downloaded file isn't the one that was released, so it isn't used. Try again later.".into());
    }
    to.sync_all().map_err(|e| format!("Can't store the new version: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// Path, what is sent, how much is announced.
    type Pages = Arc<Mutex<Vec<(String, Vec<u8>, usize)>>>;

    /// Answers each request with what `pages` has for its path; what is sent
    /// can be less than what is announced.
    struct Server {
        at: String,
        pages: Pages,
    }

    impl Server {
        fn new() -> Server {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", l.local_addr().unwrap());
            let pages: Pages = Arc::default();
            let own = pages.clone();
            std::thread::spawn(move || {
                for s in l.incoming() {
                    let mut s = s.unwrap();
                    let mut asked = Vec::new();
                    let mut b = [0; 1024];
                    while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                        match s.read(&mut b) {
                            Ok(n) if n > 0 => asked.extend(&b[..n]),
                            _ => break,
                        }
                    }
                    let asked = String::from_utf8_lossy(&asked).into_owned();
                    let path = asked.split([' ', '?']).nth(1).unwrap_or("").to_string();
                    let all = own.lock().unwrap();
                    let _ = match all.iter().find(|(p, ..)| *p == path) {
                        Some((_, data, announced)) => {
                            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {announced}\r\nConnection: close\r\n\r\n");
                            s.write_all(head.as_bytes()).and_then(|()| s.write_all(data))
                        }
                        None => s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                    };
                }
            });
            Server { at, pages }
        }

        fn serve(&self, path: &str, data: &[u8], announced: usize) {
            let mut all = self.pages.lock().unwrap();
            all.retain(|(p, ..)| p != path);
            all.push((path.into(), data.into(), announced));
        }

        fn list(&self, releases: &[serde_json::Value]) {
            let text = serde_json::to_vec(releases).unwrap();
            self.serve("/list", &text, text.len());
        }

        fn release(&self, tag: &str, files: &[&str]) -> serde_json::Value {
            let asset = |n: &&str| {
                serde_json::json!({"name": n, "state": "uploaded", "size": NEW.len(), "digest": format!("sha256:{}", sum(NEW)),
                    "browser_download_url": format!("{}/file", self.at)})
            };
            serde_json::json!({"tag_name": tag, "draft": false, "prerelease": tag.contains('-'),
                "assets": files.iter().map(asset).collect::<Vec<_>>()})
        }

        fn look(&self, this: &str, previews: bool) -> Option<String> {
            let this = Version::of_tag(this).unwrap();
            look_at(&format!("{}/list", self.at), this, Package::Deb, previews).unwrap().map(|u| u.tag)
        }
    }

    const NEW: &[u8] = b"a new version";

    fn sum(data: &[u8]) -> String {
        Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn versions_in_their_order() {
        let v = |t: &str| Version::of_tag(t).unwrap();
        let own = Version { build: Build::Own, ..v("v0.1.2") };
        let order = [v("v0.1.1"), own, v("v0.1.2-preview.7"), v("v0.1.2-preview.10"), v("v0.1.2"), v("v0.1.10-preview.1"), v("v0.2.0")];
        assert!(order.windows(2).all(|w| w[0] < w[1]));
        for odd in ["0.1.2", "v0.1", "v0.1.2.3", "v0.1.2-iced-port.12", "v0.1.2-preview.x", "vnext", ""] {
            assert_eq!(Version::of_tag(odd), None, "{odd}");
        }
        assert_eq!([v("v0.1.2"), v("v0.1.2-preview.7"), own].map(|v| v.label()), ["0.1.2 (Stable)", "0.1.2 (Preview 7)", "0.1.2 (own build)"]);
    }

    #[test]
    fn only_what_is_wanted_and_there() {
        let s = Server::new();
        let mut draft = s.release("v0.3.0", &["a.deb"]);
        draft["draft"] = true.into();
        s.list(&[
            draft,
            s.release("v0.2.0-some-branch.3", &["a.deb"]),
            s.release("v0.1.3-preview.10", &["a.rpm"]),
            s.release("v0.1.3-preview.9", &["a.deb"]),
            s.release("v0.1.2", &["a.rpm", "a.deb"]),
            s.release("v0.1.1", &["a.deb"]),
        ]);
        assert_eq!(s.look("v0.1.1", false).as_deref(), Some("v0.1.2"));
        // 10 has no .deb yet.
        assert_eq!(s.look("v0.1.1", true).as_deref(), Some("v0.1.3-preview.9"));
        assert_eq!(s.look("v0.1.2", false), None);
        assert_eq!(s.look("v0.1.3-preview.9", false), None, "never an older one");
        assert_eq!(s.look("v0.1.2-preview.4", false).as_deref(), Some("v0.1.2"));
        assert!(look_at("http://127.0.0.1:1/list", Version::this(), Package::Deb, true).is_err());
    }

    #[test]
    fn skipped_until_asked() {
        let s = Server::new();
        s.list(&[s.release("v0.1.2", &["a.deb"])]);
        let get = || look_at(&format!("{}/list", s.at), Version::of_tag("v0.1.1").unwrap(), Package::Deb, false);
        let mut set = Settings::default();
        assert!(found(&mut set, false, get()).unwrap().is_some());
        assert_eq!(set.last_look, 0, "not chosen yet: told again at the next start");
        set.skipped_version = "v0.1.2".into();
        assert!(found(&mut set, false, get()).unwrap().is_none());
        assert!(set.last_look > 0);
        assert!(found(&mut set, true, get()).unwrap().is_some());
        let before = set.last_look;
        set.last_look = 5;
        assert!(found(&mut set, false, Err("no connection".into())).is_err() && set.last_look == 5 && before > 5);
        // A build of one's own never looks by itself.
        assert_eq!(due(&Settings::default()), Version::this().build != Build::Own);
    }

    #[test]
    fn a_download_is_whole_or_gone() {
        let s = Server::new();
        let dir = tempfile::tempdir().unwrap();
        let files = || std::fs::read_dir(dir.path()).unwrap().count();
        let mut u = Update {
            tag: "v0.1.2".into(),
            version: Version::of_tag("v0.1.2").unwrap(),
            package: Package::Deb,
            size: NEW.len() as u64,
            file: "new.deb".into(),
            url: format!("{}/file", s.at),
            sum: sum(NEW),
        };
        let p = Progress::default();
        let go = AtomicBool::new(false);
        assert!(download(&u, dir.path(), &p, &go).unwrap_err().contains("404"));
        s.serve("/file", &NEW[..5], NEW.len());
        assert!(download(&u, dir.path(), &p, &go).unwrap_err().contains("cut off"));
        s.serve("/file", b"a bad version", NEW.len());
        assert!(download(&u, dir.path(), &p, &go).unwrap_err().contains("isn't the one"));
        s.serve("/file", NEW, NEW.len());
        assert_eq!(download(&u, dir.path(), &p, &AtomicBool::new(true)).unwrap_err(), STOPPED);
        assert_eq!(files(), 0, "nothing is left of those");

        let at = download(&u, dir.path(), &p, &go).unwrap();
        assert_eq!((std::fs::read(&at).unwrap(), at.file_name().unwrap().to_str()), (NEW.to_vec(), Some("new.deb")));
        assert_eq!((p.bytes.load(Relaxed), p.bytes_total.load(Relaxed)), (13, 13));
        for (file, sum) in [("../new.deb", sum(NEW)), ("new.deb", String::new())] {
            (u.file, u.sum) = (file.into(), sum);
            assert!(download(&u, dir.path(), &p, &go).is_err());
        }
        assert_eq!(files(), 1);
    }
}
