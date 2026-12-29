//! The open folder: its audio files with their tags, and re-reading only what
//! changed on disk.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use halo_tags::{Field, Tags};

use crate::video::{self, Track};
use crate::{dates, names, storage};

/// The audio files Halo plays, minus `wma` (the tag library can't open it).
pub const EXTENSIONS: [&str; 10] = ["mp3", "flac", "m4a", "m4b", "aac", "ogg", "wav", "opus", "aiff", "aif"];

/// Genres that make a file an audiobook, as in Halo.
const BOOK_GENRES: [&str; 5] = ["audiobook", "audiobooks", "audio book", "spoken word", "spokenword"];

/// Enough to notice that a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    modified: Option<SystemTime>,
    size: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Stamp> {
        storage::meta(path).ok().map(Stamp::from)
    }

    /// Was the file last changed well before now? Tag edits often keep the
    /// size (padding), and two writes within one tick of the file system's
    /// clock (up to 2 s on FAT) have the same time: a file read right after a
    /// change could change again without its stamp showing it.
    fn settled(&self) -> bool {
        let age = self.modified.and_then(|m| SystemTime::now().duration_since(m).ok());
        age.is_some_and(|a| a > Duration::from_secs(3))
    }
}

impl From<storage::Meta> for Stamp {
    fn from(m: storage::Meta) -> Stamp {
        Stamp { modified: m.modified, size: m.len }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub stamp: Stamp,
    /// Whether `stamp` can be trusted to show the next change.
    pub settled: bool,
    pub tags: Tags,
    /// Videos only.
    pub tracks: Vec<Track>,
    /// Why the tags couldn't be read; such a file is listed but not editable.
    pub error: Option<String>,
    /// Whether Repair could help with that.
    pub repairable: bool,
}

impl Entry {
    pub fn load(path: PathBuf) -> Option<Entry> {
        let stamp = Stamp::of(&path)?;
        Some(Entry::read(path, stamp))
    }

    /// `stamp` is from before.
    fn read(path: PathBuf, stamp: Stamp) -> Entry {
        let name = path.to_str().ok_or("The file name isn't valid text.".to_string());
        let read = name.and_then(|p| match video::is_video(&path) {
            true => video::read(&path),
            false => dates::reading(p, halo_tags::read).map(|tags| video::Info { tags, tracks: Vec::new() }),
        });
        let (video::Info { tags, tracks }, error) = match read {
            Ok(i) => (i, None),
            Err(e) => (video::Info::default(), Some(crate::trouble::explain(&path, e))),
        };
        let repairable = error.is_some() && crate::mend::problem(&path).is_some();
        Entry { path, settled: stamp.settled(), stamp, tags, tracks, error, repairable }
    }

    pub fn ext(&self) -> String {
        ext(&self.path)
    }

    pub fn file_name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn size(&self) -> u64 {
        self.stamp.size
    }

    pub fn is_video(&self) -> bool {
        video::is_video(&self.path)
    }

    pub fn is_book(&self) -> bool {
        self.ext() == "m4b"
            || !self.is_video()
                && names::split(&self.tags.genres).iter().any(|g| BOOK_GENRES.contains(&g.to_lowercase().as_str()))
    }

    /// Files with the same key are one album (or book): same album name in the
    /// same folder tree level. A file without an album is on its own.
    pub fn album_key(&self) -> Option<(String, String)> {
        let album = self.tags.album.as_deref().map(str::trim).filter(|a| !a.is_empty())?;
        // Discs often sit in their own folders, so go by album artist when
        // there is one, else by folder.
        let owner = match self.tags.album_artists.is_empty() {
            false => self.tags.album_artists.join(";").to_lowercase(),
            true => self.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        };
        Some((album.to_lowercase(), owner))
    }
}

pub fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// How far a scan or a save has come, for a progress bar.
#[derive(Debug, Default)]
pub struct Progress {
    /// Files found while the folders are still being listed.
    pub found: AtomicUsize,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    /// Within the current file, when it is a large one being copied.
    pub bytes: AtomicU64,
    pub bytes_total: AtomicU64,
}

/// Every audio and video file under `root`, sorted by path. Files in `known` that
/// haven't changed keep their tags without being read again.
pub fn scan(root: &Path, known: &[Entry], progress: &Progress) -> Result<Vec<Entry>, String> {
    let storage = storage::of(root);
    let files = storage.files(root, &progress.found).map_err(|e| format!("Can't open {}: {e}", root.display()))?;
    let known: HashMap<&Path, &Entry> = known.iter().map(|e| (e.path.as_path(), e)).collect();
    let mut kept = Vec::new();
    let mut todo = Vec::new();
    for f in files {
        if !(EXTENSIONS.contains(&ext(&f.path).as_str()) || video::is_video(&f.path)) {
            continue;
        }
        let stamp = f.meta.map(Stamp::from);
        match known.get(f.path.as_path()) {
            Some(e) if e.settled && stamp.or_else(|| Stamp::of(&f.path)) == Some(e.stamp) => kept.push((*e).clone()),
            _ => todo.push((f.path, stamp)),
        }
    }
    progress.total.store(todo.len(), Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);

    let next = AtomicUsize::new(0);
    // Android mostly keeps them waiting for each file.
    let cores = if storage.on_disk() { std::thread::available_parallelism().map_or(4, |n| n.get()).min(8) } else { 8 };
    let threads = cores.min(todo.len());
    let loaded: Vec<Entry> = std::thread::scope(|s| {
        let work = || {
            let mut mine = Vec::new();
            while let Some((p, listed)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                mine.extend(listed.or_else(|| Stamp::of(p)).map(|s| Entry::read(p.clone(), s)));
                progress.done.fetch_add(1, Ordering::Relaxed);
            }
            mine
        };
        let handles: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    kept.extend(loaded);
    kept.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(kept)
}

/// The chosen names per field. A file passes when, for every field here, it
/// has at least one of the chosen names ("" = the field is empty).
pub type Filters = BTreeMap<FieldOrder, BTreeSet<String>>;

/// A field ordered by its place in [`Field::ALL`], to be a map key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldOrder(pub Field);

impl FieldOrder {
    fn at(self) -> usize {
        Field::ALL.iter().position(|f| *f == self.0).unwrap_or(usize::MAX)
    }
}

impl Ord for FieldOrder {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.at().cmp(&other.at())
    }
}

impl PartialOrd for FieldOrder {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Does `e` pass `filters`, not looking at `except`?
pub fn passes(e: &Entry, filters: &Filters, except: Option<Field>) -> bool {
    filters.iter().filter(|(f, names)| Some(f.0) != except && !names.is_empty()).all(|(f, chosen)| {
        let have = names::of(&e.tags, f.0);
        match have.is_empty() {
            true => chosen.contains(""),
            false => have.iter().any(|n| chosen.contains(n)),
        }
    })
}

/// Does `e` contain every word of `query` (lower case) in its file name or main
/// fields?
pub fn matches(e: &Entry, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let mut hay = e.file_name();
    for f in [
        Field::Title,
        Field::Artists,
        Field::Album,
        Field::AlbumArtists,
        Field::Composers,
        Field::Genres,
        Field::Year,
        Field::Narrator,
        Field::Series,
        Field::Conductor,
    ] {
        hay.push('\n');
        hay.push_str(&names::to_text(&e.tags.get(f)));
    }
    let hay = hay.to_lowercase();
    query.split_whitespace().all(|w| hay.contains(w))
}

/// The names in `field` over `entries`, with how many files have each, A→Z;
/// "" (first) counts the files where it is empty.
pub fn facet<'a>(entries: impl Iterator<Item = &'a Entry>, field: Field) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for e in entries {
        let mut have = names::of(&e.tags, field);
        if have.is_empty() {
            have.push(String::new());
        }
        for n in have {
            *counts.entry(n).or_default() += 1;
        }
    }
    let mut out: Vec<_> = counts.into_iter().collect();
    out.sort_by_cached_key(|(n, _)| (!n.is_empty(), n.to_lowercase(), n.clone()));
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn entry(path: &str, tags: Tags) -> Entry {
        Entry { path: path.into(), stamp: Stamp { modified: None, size: 0 }, settled: true, tags, tracks: vec![], error: None, repairable: false }
    }

    fn song(path: &str, composer: &str, genre: &str) -> Entry {
        let list = |s: &str| if s.is_empty() { vec![] } else { vec![s.to_string()] };
        entry(path, Tags { composers: list(composer), genres: list(genre), ..Default::default() })
    }

    #[test]
    fn filters_combine_across_fields() {
        let all = [song("a.mp3", "Deva, Raja", "Film"), song("b.mp3", "Raja", "Folk"), song("c.mp3", "", "Film")];
        let mut f = Filters::new();
        f.insert(FieldOrder(Field::Composers), BTreeSet::from(["Raja".into(), "".into()]));
        assert_eq!(all.iter().filter(|e| passes(e, &f, None)).count(), 3);
        f.insert(FieldOrder(Field::Genres), BTreeSet::from(["Film".into()]));
        let left: Vec<_> = all.iter().filter(|e| passes(e, &f, None)).map(|e| e.file_name()).collect();
        assert_eq!(left, ["a.mp3", "c.mp3"]);
        assert_eq!(all.iter().filter(|e| passes(e, &f, Some(Field::Genres))).count(), 3);
        assert_eq!(facet(all.iter(), Field::Composers), [("".into(), 1), ("Deva".into(), 1), ("Raja".into(), 2)]);
    }

    #[test]
    fn books_and_search() {
        assert!(song("x.mp3", "", "Audiobook").is_book());
        assert!(song("x.M4B", "", "").is_book());
        assert!(!song("x.mp3", "", "Film").is_book());
        assert!(!song("x.mkv", "", "Audiobook").is_book());
        assert!(matches(&song("Kadhal Rojave.mp3", "A.R. Rahman", ""), "rahman roja"));
        assert!(!matches(&song("a.mp3", "A.R. Rahman", ""), "rahman deva"));
    }

    #[test]
    fn albums_group_across_disc_folders_only_with_an_album_artist() {
        let t = |aa: &[&str]| Tags {
            album: Some("Hits".into()),
            album_artists: aa.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        assert_eq!(entry("/m/1/a.mp3", t(&["X"])).album_key(), entry("/m/2/b.mp3", t(&["X"])).album_key());
        assert_ne!(entry("/m/1/a.mp3", t(&[])).album_key(), entry("/m/2/b.mp3", t(&[])).album_key());
        assert_eq!(entry("/m/a.mp3", Tags::default()).album_key(), None);
    }
}
