//! Finding covers and posters online. Only what is typed in the dialog is
//! sent, and only when the user searches.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::edit::NewCover;
use crate::folder::Entry;
use crate::mode::Mode;
use crate::names;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub title: String,
    /// Artist, author, or what kind of film it is.
    pub by: String,
    /// Year and the like.
    pub info: String,
    /// "Tamil"; empty when the source doesn't say.
    pub language: String,
    pub source: &'static str,
    pub thumb: String,
    pub full: String,
    /// Horizontal, like a scene; posters are vertical.
    pub wide: bool,
    /// Where [`more_pictures`] finds others of the same.
    pub more: String,
    /// "tt0093603"; films and series only, and not from every source.
    pub imdb: String,
    /// Where [`imdb_of`] finds that when it isn't known yet.
    pub imdb_at: String,
}

/// One film, album or book, to be confirmed by the user before any of its
/// pictures is loaded: names are often used more than once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub title: String,
    pub by: String,
    pub info: String,
    pub source: &'static str,
    pub imdb: String,
    pub imdb_at: String,
    /// Editions of the same can have different covers.
    pub pictures: Vec<Found>,
}

pub fn choices(found: Vec<Found>) -> Vec<Choice> {
    let mut out: Vec<Choice> = Vec::new();
    for f in found {
        let info = [f.language.as_str(), f.info.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let same = |c: &&mut Choice| {
            let eq = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
            c.source == f.source && eq(&c.title, &f.title) && eq(&c.by, &f.by) && c.info == info && c.imdb == f.imdb && c.imdb_at == f.imdb_at
        };
        match out.iter_mut().find(same) {
            Some(c) => c.pictures.push(f),
            None => out.push(Choice { title: f.title.clone(), by: f.by.clone(), info, source: f.source, imdb: f.imdb.clone(), imdb_at: f.imdb_at.clone(), pictures: vec![f] }),
        }
    }
    out
}

/// Which sources are asked, and for what: fewer requests, better matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    Any,
    Tamil,
    Telugu,
    Hindi,
    Malayalam,
    Kannada,
    English,
}

impl Language {
    pub const ALL: [Language; 7] = [
        Language::Any,
        Language::Tamil,
        Language::Telugu,
        Language::Hindi,
        Language::Malayalam,
        Language::Kannada,
        Language::English,
    ];

    /// Its name (empty for any) and its two- and three-letter codes.
    fn codes(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Language::Any => ("", "", ""),
            Language::Tamil => ("Tamil", "ta", "tam"),
            Language::Telugu => ("Telugu", "te", "tel"),
            Language::Hindi => ("Hindi", "hi", "hin"),
            Language::Malayalam => ("Malayalam", "ml", "mal"),
            Language::Kannada => ("Kannada", "kn", "kan"),
            Language::English => ("English", "en", "eng"),
        }
    }

    /// The name for a source's own word, code or name; empty when it is none of
    /// these.
    fn name(word: &str) -> String {
        let known = Language::ALL.into_iter().map(Language::codes).find(|(n, two, three)| !n.is_empty() && [*n, *two, *three].contains(&word));
        known.map(|(n, ..)| n.to_string()).unwrap_or_default()
    }

    /// The one a title names: "Roja (Malayalam) [Soundtrack]".
    fn named_in(title: &str) -> Option<String> {
        let mut words = title.split(|c: char| !c.is_alphanumeric());
        words.find_map(|w| Language::ALL.iter().map(|l| l.codes().0).find(|n| !n.is_empty() && *n == w)).map(String::from)
    }

    fn indian(self) -> bool {
        !matches!(self, Language::Any | Language::English)
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if *self == Language::Any { "Any language" } else { self.codes().0 })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ask {
    pub mode: Mode,
    pub title: String,
    pub by: String,
    /// Music and books: the year in the tags, to put that release first.
    /// (A video's year is `by`.)
    pub year: String,
    pub language: Language,
    /// The user's own key for TMDB; empty without one.
    pub key: String,
    /// Every source, not only until one has a good answer.
    pub all: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub found: Vec<Found>,
    /// What went wrong, though other sources may have answered.
    pub problem: Option<String>,
    /// Sources that weren't asked.
    pub more: bool,
}

type Source = (&'static str, fn(&Ask) -> Result<Vec<Found>, String>);

/// The sources for this search, the best first.
fn sources(a: &Ask) -> Vec<Source> {
    match a.mode {
        Mode::Music => vec![("Apple", apple_albums), ("MusicBrainz", musicbrainz)],
        // Apple has no audiobooks in Indian languages.
        Mode::Books if a.language.indian() => vec![("Open Library", open_library)],
        Mode::Books => vec![("Apple", apple_books), ("Open Library", open_library)],
        Mode::Video => {
            let mut l: Vec<Source> = Vec::new();
            if !a.key.is_empty() {
                l.push(("TMDB", tmdb));
            }
            l.extend([("Wikipedia", wikipedia as fn(&Ask) -> _), ("TVmaze", tvmaze)]);
            if !a.language.indian() {
                l.push(("Apple", apple_seasons));
            }
            l
        }
    }
}

/// What the second search field is.
pub fn by_label(m: Mode) -> &'static str {
    match m {
        Mode::Music => "Artist",
        Mode::Books => "Author",
        Mode::Video => "Year",
    }
}

/// What to search for, from a file's tags (or its name).
pub fn suggest(m: Mode, e: &Entry) -> (String, String) {
    let first = |l: &[String]| -> String {
        let s = l.first().map(String::as_str).unwrap_or("");
        s.split([',', ';', '&', '|']).next().unwrap_or("").trim().to_string()
    };
    let t = &e.tags;
    let text = |o: &Option<String>| o.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let name = || {
        let stem = e.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if m == Mode::Video { clean_name(&without_imdb(&stem)) } else { (stem, None) }
    };
    match m {
        Mode::Music => {
            let by = if t.album_artists.is_empty() { first(&t.artists) } else { first(&t.album_artists) };
            (text(&t.album).or_else(|| text(&t.title)).unwrap_or_else(|| name().0), by)
        }
        Mode::Books => (text(&t.album).unwrap_or_else(|| name().0), first(&t.artists)),
        Mode::Video => {
            // Its name or comments say which film it is.
            let id = e.path.file_stem().and_then(|s| imdb_in(&s.to_string_lossy()));
            // (In an episode's comments it is that of the series.)
            let noted = || t.comment.as_deref().and_then(imdb_in_comment);
            if let Some(id) = id.filter(|_| crate::episode::read(&e.path).is_none()).or_else(noted) {
                return (id, String::new());
            }
            let year = t.year.map(|y| y.to_string());
            // An episode's year isn't when its series started.
            match text(&t.series) {
                Some(show) => (show, String::new()),
                None => {
                    let (n, y) = name();
                    // An episode's own title finds nothing; its show does.
                    let episode = e.path.file_stem().is_some_and(|s| s.to_string_lossy().split(|c: char| !c.is_alphanumeric()).any(is_episode));
                    match text(&t.title) {
                        _ if episode && !n.is_empty() => (n, String::new()),
                        title => (title.unwrap_or(n), year.or(y).unwrap_or_default()),
                    }
                }
            }
        }
    }
}

/// The year to search with, from a file's tags: music and books only (a
/// video's year is in `suggest`'s second field).
pub fn year_of(m: Mode, e: &Entry) -> String {
    match (m, e.tags.year) {
        (Mode::Video, _) | (_, None) => String::new(),
        (_, Some(y)) => y.to_string(),
    }
}

/// "S01E02".
fn is_episode(word: &str) -> bool {
    let l = word.to_lowercase();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    l.strip_prefix('s').and_then(|r| r.split_once('e')).is_some_and(|(a, b)| digits(a) && digits(b))
}

/// "www.site.com - Some Film" → "Some Film", as downloads are often called.
fn without_www(stem: &str) -> &str {
    let mut left = stem.trim_start();
    while left.trim_start_matches(['[', '(']).get(..4).is_some_and(|s| s.eq_ignore_ascii_case("www.")) {
        let Some((_, rest)) = left.split_once(char::is_whitespace) else { return stem };
        left = rest.trim_start_matches(|c: char| c.is_whitespace() || "-_|".contains(c));
    }
    if left.is_empty() { stem } else { left }
}

/// "The.Movie.2014.1080p.x264" → "The Movie", 2014.
pub(crate) fn clean_name(stem: &str) -> (String, Option<String>) {
    let mut words = Vec::new();
    let mut year = None;
    for w in without_www(stem).split(|c: char| c.is_whitespace() || "._[](){}".contains(c)).filter(|w| !w.is_empty()) {
        let l = w.to_lowercase();
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let quality = l.strip_suffix('p').is_some_and(|n| digits(n) && n.len() >= 3);
        if !words.is_empty() {
            if l.len() == 4 && digits(&l) && (l.starts_with("19") || l.starts_with("20")) {
                year = Some(l);
                break;
            }
            if is_episode(w) || quality || ["4k", "bluray", "brrip", "webrip", "web-dl", "webdl", "hdtv", "bdrip", "uhd", "hdrip", "dvdrip", "x264", "x265", "hevc"].contains(&l.as_str()) {
                break;
            }
        }
        words.push(w);
    }
    (words.join(" ").trim_matches(['-', ' ']).to_string(), year)
}

/// Is this a web address?
pub fn is_address(s: &str) -> bool {
    let s = s.trim();
    (s.starts_with("https://") || s.starts_with("http://")) && !s.contains(char::is_whitespace)
}

/// The IMDb number of a film or series: typed alone, or in a link to its page.
pub fn imdb(s: &str) -> Option<String> {
    let s = s.trim();
    let word = match is_address(s) {
        true if s.contains("imdb.com/") => s.split(['/', '?', '#']).find(|p| p.starts_with("tt"))?,
        true => return None,
        false => s,
    };
    let digits = word.strip_prefix("tt").or_else(|| word.strip_prefix("TT"))?;
    ((7..=10).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())).then(|| format!("tt{digits}"))
}

/// The place of "[imdbid-tt0093603]" in a file's name, and the number.
fn imdb_mark(name: &str) -> Option<(std::ops::Range<usize>, String)> {
    // (Only ASCII letters change, so places stay the same.)
    let from = name.to_ascii_lowercase().find("[imdbid")?;
    let to = from + name[from..].find(']')?;
    let id = imdb(name[from + "[imdbid".len()..to].trim_start_matches(['-', '=', ' ']))?;
    Some((from..to + 1, id))
}

/// The IMDb number in a file's name.
pub fn imdb_in(name: &str) -> Option<String> {
    imdb_mark(name).map(|(_, id)| id)
}

/// A file's name without the number.
pub fn without_imdb(name: &str) -> String {
    match imdb_mark(name) {
        Some((r, _)) => format!("{} {}", name[..r.start].trim_end(), name[r.end..].trim_start()).trim().to_string(),
        None => name.to_string(),
    }
}

/// With this one, as Jellyfin reads it.
pub fn with_imdb(name: &str, id: &str) -> String {
    format!("{} [imdbid-{id}]", without_imdb(name)).trim().to_string()
}

/// The place of the number in a comment like "IMDb: tt0093603".
fn imdb_noted(comment: &str) -> Option<std::ops::Range<usize>> {
    let low = comment.to_ascii_lowercase();
    low.match_indices("imdb").find_map(|(at, _)| {
        let after = low[at + 4..].trim_start_matches("id");
        let word = after.trim_start_matches([':', '=', '-', ' ', '#']);
        let from = low.len() - word.len();
        let len = word.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(word.len());
        imdb(&word[..len]).map(|_| from..from + len)
    })
}

/// The IMDb number in a file's comments.
pub fn imdb_in_comment(comment: &str) -> Option<String> {
    imdb_noted(comment).and_then(|r| imdb(&comment[r]))
}

/// The comments with this number; whatever else they say stays.
pub fn comment_with_imdb(comment: &str, id: &str) -> String {
    match (imdb_noted(comment), comment.trim()) {
        (Some(r), _) => format!("{}{id}{}", &comment[..r.start], &comment[r.end..]),
        (None, "") => format!("IMDb: {id}"),
        (None, c) => format!("{c} | IMDb: {id}"),
    }
}

/// The sources that know the IMDb number asked for.
fn imdb_sources(a: &Ask) -> Vec<Source> {
    let mut l: Vec<Source> = Vec::new();
    if !a.key.is_empty() {
        l.push(("TMDB", tmdb));
    }
    l.extend([("TVmaze", tvmaze_imdb as fn(&Ask) -> _), ("Wikipedia", wikipedia_imdb)]);
    l
}

/// Ask one source after the other until one has a good answer. One that fails
/// doesn't stop the search. Answers are remembered while the app runs.
pub fn search(a: &Ask) -> Answer {
    static KNOWN: Mutex<Option<HashMap<Ask, Answer>>> = Mutex::new(None);
    let a = Ask { title: a.title.trim().into(), by: a.by.trim().into(), year: a.year.trim().into(), ..a.clone() };
    if a.title.is_empty() {
        return Answer::default();
    }
    // The number says which one it is, so nothing else counts.
    let (a, by_number) = match imdb(&a.title).filter(|_| a.mode == Mode::Video) {
        Some(id) => (Ask { title: id, by: String::new(), year: String::new(), language: Language::Any, ..a }, true),
        None => (a, false),
    };
    let lock = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = lock().get_or_insert_default().get(&a) {
        return known.clone();
    }
    let mut answer = search_in(&if by_number { imdb_sources(&a) } else { sources(&a) }, &a);
    if by_number {
        answer.found.iter_mut().for_each(|f| f.imdb = a.title.clone());
    }
    if answer.problem.is_none() {
        lock().get_or_insert_default().insert(a, answer.clone());
    }
    answer
}

fn search_in(sources: &[Source], a: &Ask) -> Answer {
    let number = a.mode == Mode::Video && imdb(&a.title).is_some();
    let (mut found, mut failed, mut asked) = (Vec::new(), Vec::new(), 0);
    for (name, source) in sources {
        asked += 1;
        let r = source(a).and_then(|r| match r.is_empty() && !a.by.is_empty() {
            // The artist in the tags is often another one than in the
            // catalogue (a film's actors, say).
            true => source(&Ask { by: String::new(), ..a.clone() }),
            false => Ok(r),
        });
        match r {
            // Another language is another film or album of the same name.
            Ok(r) => found.extend(r.into_iter().filter(|f| {
                a.language == Language::Any || f.language.is_empty() || f.language == a.language.codes().0
            })),
            Err(e) => failed.push(format!("{name}: {e}")),
        }
        if number && !found.is_empty() || !a.all && enough(&found, &a.title) {
            break;
        }
    }
    // Once the name itself is there, others only confuse ("Look in more
    // places" shows them).
    let before = found.len();
    if !number && !a.all && enough(&found, &a.title) {
        let want = plain(&a.title.to_lowercase());
        found.retain(|f| plain(&f.title.to_lowercase()).contains(&want));
    }
    Answer {
        more: !number && (asked < sources.len() || found.len() < before),
        found: ranked(found, &a.title, &a.year),
        problem: (!failed.is_empty()).then(|| failed.join("; ")),
    }
}

/// Without what is added in brackets: "Don (1978 film)" → "don".
fn bare(title: &str) -> String {
    plain(title.split(['(', '[']).next().unwrap_or(title)).to_lowercase()
}

/// Is what was searched for there?
fn enough(found: &[Found], title: &str) -> bool {
    let want = plain(&title.to_lowercase());
    found.iter().any(|f| bare(&f.title) == want)
}

/// Whether `f` says it is from `year` (in its details or its "by").
fn from_year(f: &Found, year: &str) -> bool {
    let words = format!("{} {}", f.info, f.by);
    words.split(|c: char| !c.is_ascii_digit()).any(|w| w == year)
}

/// The titles closest to the search first, of those the ones from `year`
/// first; the same picture once.
fn ranked(mut found: Vec<Found>, title: &str, year: &str) -> Vec<Found> {
    let mut seen = HashSet::new();
    found.retain(|f| seen.insert(f.full.clone()));
    let words = |s: &str| -> HashSet<String> {
        plain(&s.to_lowercase()).split_whitespace().map(String::from).collect()
    };
    let want = words(title);
    found.sort_by_cached_key(|f| {
        let have = words(&f.title);
        let hits = want.intersection(&have).count();
        let other_year = !year.is_empty() && !from_year(f, year);
        (bare(&f.title) != plain(&title.to_lowercase()), other_year, std::cmp::Reverse(hits), have.len() - hits)
    });
    found.truncate(40);
    found
}

// ── Requests ──────────────────────────────────────────────────────────────────

/// MusicBrainz and Wikipedia ask apps to say who they are.
pub(crate) const AGENT: &str = if cfg!(test) {
    "cover-search/0.1"
} else {
    concat!("HaloTagsmith/", env!("CARGO_PKG_VERSION"), " ( https://github.com/SaraVix1/HaloTagSmith )")
};

fn request(url: &str) -> ureq::Request {
    ureq::get(url).set("User-Agent", AGENT).timeout(Duration::from_secs(12))
}

fn call(r: ureq::Request) -> Result<ureq::Response, String> {
    call_waiting(r, 5)
}

/// `most`: seconds to wait when asked to.
fn call_waiting(r: ureq::Request, most: u64) -> Result<ureq::Response, String> {
    let mut result = r.clone().call();
    for _ in 0..2 {
        // Too fast for them: they say how long to wait, mostly a second.
        let Err(ureq::Error::Status(429 | 503, answer)) = &result else { break };
        let wait = answer.header("Retry-After").map_or(Some(1), |s| s.trim().parse().ok());
        let Some(wait) = wait.filter(|s| *s <= most) else { break };
        std::thread::sleep(Duration::from_secs(wait.max(1)));
        result = r.clone().call();
    }
    result.map_err(|e| match e {
        ureq::Error::Status(429 | 503, _) => "busy, try again in a moment".to_string(),
        ureq::Error::Status(code, _) => format!("error {code}"),
        ureq::Error::Transport(_) => "no connection".to_string(),
    })
}

pub(crate) fn json(url: &str, query: &[(&str, &str)]) -> Result<Json, String> {
    let r = query.iter().fold(request(url), |r, (k, v)| r.query(k, v));
    call(r)?.into_json().map_err(|_| "an answer that makes no sense".into())
}

/// A picture for the list.
pub fn thumbnail(url: &str) -> Option<Vec<u8>> {
    picture(url).ok().filter(|b| image::guess_format(b).is_ok())
}

/// The picture at an address the user gave, or the one the page there shows
/// when it is shared (its `og:image`).
pub fn linked(url: &str) -> Result<Vec<u8>, String> {
    let url = url.trim();
    let data = picture(url)?;
    if image::guess_format(&data).is_ok() {
        return Ok(data);
    }
    let page = String::from_utf8_lossy(&data);
    let found = page_picture(&page, url).ok_or("There is no picture at this address. Copy the address of the picture itself.")?;
    picture(&found)
}

/// A downloaded picture made ready to be a file's cover, stored in `covers`.
pub fn cover(picture: Result<Vec<u8>, String>, covers: &Path) -> Result<NewCover, String> {
    crate::edit::stage_data(picture?, covers)
}

/// What a page names as its picture.
fn page_picture(page: &str, url: &str) -> Option<String> {
    let value = |tag: &str, name: &str| -> Option<String> {
        // (ASCII lowercase keeps the positions.)
        let at = tag.to_ascii_lowercase().find(&format!(" {name}="))? + name.len() + 2;
        let rest = &tag[at..];
        let quote = rest.chars().next()?;
        match quote {
            '"' | '\'' => rest[1..].split(quote).next().map(String::from),
            _ => rest.split(|c: char| c.is_whitespace() || c == '>').next().map(String::from),
        }
    };
    let lower = page.to_ascii_lowercase();
    let tags: Vec<&str> = lower.match_indices("<meta").map(|(i, _)| &page[i..page[i..].find('>').map_or(page.len(), |e| i + e)]).collect();
    let named = |want: &str| {
        let is = |t: &&&str| ["property", "name"].iter().any(|a| value(t, a).is_some_and(|v| v.eq_ignore_ascii_case(want)));
        tags.iter().filter(is).find_map(|t| value(t, "content")).filter(|v| !v.trim().is_empty())
    };
    let found = ["og:image", "og:image:url", "twitter:image"].into_iter().find_map(named)?.trim().replace("&amp;", "&");
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let full = match found.as_str() {
        f if f.starts_with("//") => format!("{scheme}:{f}"),
        f if f.starts_with('/') => format!("{scheme}://{host}{f}"),
        _ => found,
    };
    is_address(&full).then_some(full)
}

/// More pictures of a film or series the user has chosen, from its
/// [`Found::more`]: a few posters and a few horizontal ones.
pub fn more_pictures(of: &Found) -> Vec<Found> {
    const EACH: usize = 4;
    let Ok(j) = json(&of.more, &[]) else { return Vec::new() };
    let list = j.as_array().cloned().unwrap_or_default();
    let of_kind = |kind: &str, wide: bool| {
        let one = |i: &Json| {
            let at = |size: &str| i["resolutions"][size]["url"].as_str().map(String::from);
            let full = at("original")?;
            Some(Found { thumb: at("medium").unwrap_or_else(|| full.clone()), full, wide, more: String::new(), ..of.clone() })
        };
        list.iter().filter(|i| i["type"] == kind).filter_map(one).filter(|f| f.full != of.full).take(EACH).collect::<Vec<_>>()
    };
    [of_kind("poster", false), of_kind("background", true)].concat()
}

/// Download a picture; the last ones are remembered while the app runs.
pub fn picture(url: &str) -> Result<Vec<u8>, String> {
    const MOST: u64 = 20 << 20;
    static KNOWN: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());
    let lock = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, b)) = lock().iter().find(|(u, _)| u == url) {
        return Ok(b.clone());
    }
    let mut b = Vec::new();
    let r = call(request(url)).map_err(|e| format!("Can't load the picture: {e}"))?;
    r.into_reader().take(MOST + 1).read_to_end(&mut b).map_err(|e| format!("Can't load the picture: {e}"))?;
    if b.len() as u64 > MOST {
        return Err("The picture is too large.".into());
    }
    if b.len() < 1 << 20 && image::guess_format(&b).is_ok() {
        let mut known = lock();
        if known.len() >= 60 {
            known.remove(0);
        }
        known.push((url.to_string(), b.clone()));
    }
    Ok(b)
}

// ── Sources ───────────────────────────────────────────────────────────────────

fn text(j: &Json) -> String {
    j.as_str().unwrap_or("").to_string()
}

/// Without the signs that mean something in a search.
fn plain(s: &str) -> String {
    s.replace(|c: char| c.is_ascii_punctuation() && c != '\'', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn apple(country: &str, entity: &str, term: &str) -> Result<Vec<Found>, String> {
    let query = [("country", country), ("entity", entity), ("limit", "10"), ("term", term)];
    let j = json("https://itunes.apple.com/search", &query)?;
    let list = j["results"].as_array().cloned().unwrap_or_default();
    let found = list.iter().filter_map(|r| {
        // Any size can be asked for in the address.
        let art = r["artworkUrl100"].as_str().filter(|a| a.contains("100x100bb"))?;
        let songs = r["trackCount"].as_i64().filter(|_| entity == "album").map(|n| format!("{n} song{}", if n == 1 { "" } else { "s" }));
        let parts = [Some(text(&r["releaseDate"]).chars().take(4).collect::<String>()), songs];
        Some(Found {
            title: text(&r["collectionName"]),
            by: text(&r["artistName"]),
            info: parts.into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · "),
            // "Roja (Malayalam)"; else, for Indian albums, the genre.
            language: Language::named_in(&text(&r["collectionName"]))
                .unwrap_or_else(|| Language::name(r["primaryGenreName"].as_str().unwrap_or(""))),
            source: "Apple",
            thumb: art.replace("100x100bb", "300x300bb"),
            full: art.replace("100x100bb", "750x750bb"),
            ..Default::default()
        })
    });
    Ok(found.collect())
}

fn apple_albums(a: &Ask) -> Result<Vec<Found>, String> {
    let term = format!("{} {}", a.title, a.by);
    // The Indian shop has the Tamil albums; what it lacks, the US one may have.
    match a.language {
        Language::English => apple("US", "album", term.trim()),
        Language::Any => {
            let found = apple("IN", "album", term.trim())?;
            if found.is_empty() { apple("US", "album", term.trim()) } else { Ok(found) }
        }
        _ => apple("IN", "album", term.trim()),
    }
}

fn apple_books(a: &Ask) -> Result<Vec<Found>, String> {
    apple("US", "audiobook", format!("{} {}", a.title, a.by).trim())
}

fn apple_seasons(a: &Ask) -> Result<Vec<Found>, String> {
    apple("US", "tvSeason", &a.title)
}

/// At most one request per second.
fn musicbrainz_turn() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    wait_turn(&LAST);
}

fn wait_turn(last: &Mutex<Option<Instant>>) {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = *last {
        std::thread::sleep(Duration::from_millis(1100).saturating_sub(t.elapsed()));
    }
    *last = Some(Instant::now());
}

fn musicbrainz(a: &Ask) -> Result<Vec<Found>, String> {
    musicbrainz_turn();
    let (title, by) = (plain(&a.title), plain(&a.by));
    let mut q = format!("release:({title})");
    if !by.is_empty() {
        q += &format!(" AND artist:({by})");
    }
    let j = json("https://musicbrainz.org/ws/2/release", &[("query", &q), ("limit", "8"), ("fmt", "json")])?;
    let list = j["releases"].as_array().cloned().unwrap_or_default();
    let found = list.iter().filter_map(|r| {
        let art = format!("https://coverartarchive.org/release/{}/front", r["id"].as_str()?);
        let year: String = text(&r["date"]).chars().take(4).collect();
        Some(Found {
            title: text(&r["title"]),
            by: text(&r["artist-credit"][0]["name"]),
            info: year,
            language: Language::name(r["text-representation"]["language"].as_str().unwrap_or("")),
            source: "MusicBrainz",
            thumb: format!("{art}-250"),
            full: format!("{art}-1200"),
            ..Default::default()
        })
    });
    Ok(found.collect())
}

fn open_library(a: &Ask) -> Result<Vec<Found>, String> {
    let mut q = plain(&format!("{} {}", a.title, a.by));
    if a.language != Language::Any {
        q += &format!(" language:{}", a.language.codes().2);
    }
    let query = [("q", q.as_str()), ("limit", "12"), ("fields", "title,author_name,cover_i,first_publish_year")];
    let j = json("https://openlibrary.org/search.json", &query)?;
    let list = j["docs"].as_array().cloned().unwrap_or_default();
    let found = list.iter().filter_map(|r| {
        let id = r["cover_i"].as_i64().filter(|i| *i > 0)?;
        Some(Found {
            title: text(&r["title"]),
            by: text(&r["author_name"][0]),
            info: r["first_publish_year"].as_i64().map(|y| y.to_string()).unwrap_or_default(),
            language: String::new(),
            source: "Open Library",
            thumb: format!("https://covers.openlibrary.org/b/id/{id}-M.jpg"),
            full: format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"),
            ..Default::default()
        })
    });
    Ok(found.collect())
}

fn wikipedia(a: &Ask) -> Result<Vec<Found>, String> {
    let q = plain(&format!("{} {} {} film", a.title, a.by, a.language.codes().0));
    Ok(wikidata_imdb(wikipedia_found(&wikipedia_pages(&[("generator", "search"), ("gsrlimit", "10"), ("gsrsearch", &q)])?, false)))
}

const WIKIDATA: &str = "https://www.wikidata.org/w/api.php";

/// Wikidata knows the IMDb numbers of what is in Wikipedia. Without an answer
/// the films are there all the same.
fn wikidata_imdb(mut found: Vec<Found>) -> Vec<Found> {
    let items: Vec<String> = found.iter().map(|f| f.imdb.clone()).filter(|i| !i.is_empty()).collect();
    let query = [("action", "wbgetentities"), ("format", "json"), ("props", "claims"), ("ids", &items.join("|"))];
    let j = if items.is_empty() { Json::Null } else { json(WIKIDATA, &query).unwrap_or_default() };
    for f in &mut found {
        f.imdb = imdb_claim(&j["entities"][&f.imdb]);
    }
    found
}

fn imdb_claim(item: &Json) -> String {
    item["claims"]["P345"][0]["mainsnak"]["datavalue"]["value"].as_str().and_then(imdb).unwrap_or_default()
}

/// The IMDb number of a film or series the user has chosen, from its
/// [`Found::imdb_at`]. `key` is theirs for TMDB.
pub fn imdb_of(at: &str, key: &str) -> Option<String> {
    let j = tmdb_get(&format!("{at}/external_ids"), &[], key).ok()?;
    imdb(j["imdb_id"].as_str()?)
}

/// The article Wikidata has for this IMDb number.
fn wikipedia_imdb(a: &Ask) -> Result<Vec<Found>, String> {
    let which = format!("haswbstatement:P345={}", a.title);
    let j = json(WIKIDATA, &[("action", "query"), ("format", "json"), ("list", "search"), ("srlimit", "1"), ("srsearch", &which)])?;
    let Some(id) = j["query"]["search"][0]["title"].as_str() else { return Ok(Vec::new()) };
    let query = [("action", "wbgetentities"), ("format", "json"), ("props", "sitelinks"), ("sitefilter", "enwiki"), ("ids", id)];
    let j = json(WIKIDATA, &query)?;
    let Some(title) = j["entities"][id]["sitelinks"]["enwiki"]["title"].as_str() else { return Ok(Vec::new()) };
    Ok(wikipedia_found(&wikipedia_pages(&[("titles", title)])?, true))
}

fn wikipedia_pages(which: &[(&str, &str)]) -> Result<Json, String> {
    let query = [
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("prop", "pageimages|description|extracts|pageprops"),
        ("ppprop", "wikibase_item"),
        ("piprop", "thumbnail|original"),
        ("pilicense", "any"),
        ("pilimit", "10"),
        ("pithumbsize", "300"),
        // The first sentence names the language: "a 2022 Indian Tamil-language …".
        ("exintro", "1"),
        ("explaintext", "1"),
        ("exchars", "300"),
        ("exlimit", "10"),
    ];
    json("https://en.wikipedia.org/w/api.php", &[which, &query].concat())
}

/// `sure`: these are films or series, not whatever a search found.
fn wikipedia_found(j: &Json, sure: bool) -> Vec<Found> {
    let mut pages = j["query"]["pages"].as_array().cloned().unwrap_or_default();
    pages.sort_by_key(|p| p["index"].as_i64());
    let found = pages.iter().filter_map(|p| {
        // Not the actors, books and soundtracks the search finds as well.
        let about = text(&p["description"]);
        let l = about.to_lowercase();
        let person = ["actor", "actress", "director", "producer", "born", "soundtrack", "album", "score", "episode", "franchise"].iter().any(|w| l.contains(w));
        let film = ["film", "series", "television", "movie", "documentary"].iter().any(|w| l.contains(w));
        // ("2006 film directed by …" names a director too.)
        if !sure && (!film || (person && !l.contains("film directed") && !l.contains("film by"))) {
            return None;
        }
        let full = p["original"]["source"].as_str()?.to_string();
        // Drawings are logos, not posters.
        if full.contains(".svg") {
            return None;
        }
        let intro = text(&p["extract"]);
        let language = intro.split("-language").next().filter(|b| b.len() < intro.len());
        Some(Found {
            title: text(&p["title"]),
            by: about,
            info: String::new(),
            language: language.and_then(|b| b.split_whitespace().next_back()).unwrap_or("").to_string(),
            source: "Wikipedia",
            // Most posters are small anyway: one download instead of two.
            thumb: match p["original"]["width"].as_i64() {
                Some(w) if w <= 500 => full.clone(),
                _ => p["thumbnail"]["source"].as_str()?.to_string(),
            },
            full,
            wide: p["original"]["width"].as_i64() > p["original"]["height"].as_i64(),
            // (The number of its item in Wikidata, until `wikidata_imdb`.)
            imdb: text(&p["pageprops"]["wikibase_item"]),
            ..Default::default()
        })
    });
    found.collect()
}

/// The Movie Database: large posters of nearly every film and series. Also
/// finds an IMDb number (tt0093603).
fn tmdb(a: &Ask) -> Result<Vec<Found>, String> {
    let j = match imdb(&a.title).is_some() {
        true => tmdb_get(&format!("find/{}", a.title), &[("external_source", "imdb_id")], &a.key)?,
        false => tmdb_get("search/multi", &[("query", &a.title)], &a.key)?,
    };
    Ok(tmdb_found(&j, &a.by))
}

fn tmdb_get(what: &str, query: &[(&str, &str)], key: &str) -> Result<Json, String> {
    let r = query.iter().fold(request(&format!("https://api.themoviedb.org/3/{what}")), |r, (k, v)| r.query(k, v));
    // They give out a short key and a long token; either will do.
    let r = if key.len() > 40 { r.set("Authorization", &format!("Bearer {key}")) } else { r.query("api_key", key) };
    match r.call() {
        Ok(r) => r.into_json().map_err(|_| "an answer that makes no sense".into()),
        Err(ureq::Error::Status(401, _)) => Err("the key isn't accepted".into()),
        Err(ureq::Error::Status(429 | 503, _)) => Err("busy, try again in a moment".into()),
        Err(ureq::Error::Status(code, _)) => Err(format!("error {code}")),
        // (Not the error itself: it can hold the address, and so the key.)
        Err(ureq::Error::Transport(_)) => Err("no connection".into()),
    }
}

fn tmdb_found(j: &Json, year: &str) -> Vec<Found> {
    let lists = ["results", "movie_results", "tv_results"].map(|l| j[l].as_array().cloned().unwrap_or_default());
    let mut found: Vec<(bool, Found)> = lists
        .concat()
        .iter()
        .flat_map(|r| {
            let film = r["title"].is_string();
            let date = text(if film { &r["release_date"] } else { &r["first_air_date"] });
            let from: String = date.chars().take(4).collect();
            // (People have neither.)
            let of = |path: &str, wide: bool, small: u32| r[path].as_str().map(|p| (p.to_string(), wide, small));
            let pictures = [of("poster_path", false, 185), of("backdrop_path", true, 300)].into_iter().flatten();
            let found = Found {
                title: text(if film { &r["title"] } else { &r["name"] }),
                by: format!("{from} {}", if film { "film" } else { "series" }).trim().to_string(),
                info: String::new(),
                language: {
                    let code = r["original_language"].as_str().unwrap_or("");
                    // (An unknown code still tells it isn't the wanted one.)
                    Some(Language::name(code)).filter(|n| !n.is_empty()).unwrap_or_else(|| code.to_string())
                },
                source: "TMDB",
                imdb_at: r["id"].as_i64().map(|id| format!("{}/{id}", if film { "movie" } else { "tv" })).unwrap_or_default(),
                ..Default::default()
            };
            // Other years stay, further down.
            let other_year = !year.is_empty() && from != year;
            let one = |(path, wide, small): (String, bool, u32)| {
                let at = |width: u32| format!("https://image.tmdb.org/t/p/w{width}{path}");
                (other_year, Found { thumb: at(small), full: at(780), wide, ..found.clone() })
            };
            pictures.map(one).collect::<Vec<_>>()
        })
        .collect();
    found.sort_by_key(|(other_year, _)| *other_year);
    found.into_iter().map(|(_, f)| f).collect()
}

fn tvmaze(a: &Ask) -> Result<Vec<Found>, String> {
    let j = json("https://api.tvmaze.com/search/shows", &[("q", &a.title)])?;
    let list = j.as_array().cloned().unwrap_or_default();
    Ok(list.iter().filter_map(|r| tvmaze_show(&r["show"])).collect())
}

fn tvmaze_imdb(a: &Ask) -> Result<Vec<Found>, String> {
    match json("https://api.tvmaze.com/lookup/shows", &[("imdb", &a.title)]) {
        Ok(s) => Ok(tvmaze_show(&s).into_iter().collect()),
        // Not a series, or not one it knows.
        Err(e) if e == "error 404" => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn tvmaze_show(s: &Json) -> Option<Found> {
    let year: String = text(&s["premiered"]).chars().take(4).collect();
    Some(Found {
        title: text(&s["name"]),
        by: format!("{year} series").trim().to_string(),
        info: text(&s["network"]["country"]["name"]),
        language: text(&s["language"]),
        source: "TVmaze",
        thumb: s["image"]["medium"].as_str()?.to_string(),
        full: s["image"]["original"].as_str()?.to_string(),
        wide: false,
        more: format!("https://api.tvmaze.com/shows/{}/images", s["id"].as_i64()?),
        imdb: s["externals"]["imdb"].as_str().and_then(imdb).unwrap_or_default(),
        imdb_at: String::new(),
    })
}

// ── Spelling of names ─────────────────────────────────────────────────────────

/// What is known online about how a name is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spelling {
    Right,
    /// Mostly written so.
    Other(String),
    Unknown,
    /// Not everyone who may know it could be asked.
    Later,
}

/// Many names are checked in a row, and Wikipedia allows about ten requests a
/// minute: wait as long as it says. (Nobody waits for this one.)
fn wikipedia_patient(query: &[(&str, &str)]) -> Result<Json, String> {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    wait_turn(&LAST);
    let r = request("https://en.wikipedia.org/w/api.php").query("action", "query").query("format", "json").query("formatversion", "2");
    let r = query.iter().fold(r, |r, (k, v)| r.query(k, v));
    call_waiting(r, 90)?.into_json().map_err(|_| "an answer that makes no sense".into())
}

/// Look up many names at once: those that are the name of an article are right,
/// and other spellings often lead to one. The rest needs [`check_name`].
pub fn check_names(all: &[String]) -> Vec<(String, Spelling)> {
    let fit: Vec<&str> = all.iter().map(String::as_str).filter(|n| n.len() < 200 && !n.contains(['|', '#', '[', ']', '{', '}', '<', '>', '_'])).collect();
    let mut out = Vec::new();
    for some in fit.chunks(50) {
        let Ok(j) = wikipedia_patient(&[("titles", &some.join("|")), ("redirects", "1")]) else { break };
        out.extend(some.iter().filter_map(|n| Some((n.to_string(), looked_up(n, &j)?))));
    }
    out
}

fn looked_up(name: &str, j: &Json) -> Option<Spelling> {
    let list = |what: &str| j["query"][what].as_array().into_iter().flatten();
    let to = list("redirects").find(|r| r["from"] == name).map_or(Some(name), |r| r["to"].as_str())?;
    list("pages").find(|p| p["title"] == to && p["missing"] != true)?;
    let who = to.split(" (").next().unwrap_or(to);
    // Other spellings begin alike; else it leads to another thing or person.
    let first = |s: &str| names::key(s).chars().next();
    (who == name || names::alike(who, name) || first(who) == first(name)).then(|| spelling(name, who))
}

/// Ask how the name of an artist, author, director … is written.
pub fn check_name(m: Mode, name: &str) -> Result<Spelling, String> {
    let ask = |what: &str| {
        let query = [
            ("list", "search"),
            ("srlimit", "5"),
            ("srinfo", "suggestion"),
            ("srprop", "redirecttitle"),
            ("srsearch", what),
        ];
        wikipedia_patient(&query)
    };
    let j = ask(&plain(name))?;
    if let Some(s) = wikipedia_spelling(name, name, &j) {
        return Ok(s);
    }
    // "Did you mean": only when it is about as long and has the same letters.
    if let Some(meant) = j["query"]["searchinfo"]["suggestion"].as_str().filter(|s| names::alike(s, name)) {
        if let Some(s) = wikipedia_spelling(name, meant, &ask(meant)?) {
            return Ok(s);
        }
    }
    if m != Mode::Music {
        return Ok(Spelling::Unknown);
    }
    musicbrainz_turn();
    let query = [("query", plain(name)), ("limit", "5".into()), ("fmt", "json".into())];
    let query: Vec<(&str, &str)> = query.iter().map(|(k, v)| (*k, v.as_str())).collect();
    Ok(match json("https://musicbrainz.org/ws/2/artist", &query) {
        Ok(j) => musicbrainz_spelling(name, &j).unwrap_or(Spelling::Unknown),
        Err(_) => Spelling::Later,
    })
}

fn spelling(name: &str, right: &str) -> Spelling {
    if name == right { Spelling::Right } else { Spelling::Other(right.to_string()) }
}

/// `meant` is what was searched for, maybe not quite `name`.
fn wikipedia_spelling(name: &str, meant: &str, j: &Json) -> Option<Spelling> {
    const PEOPLE: [&str; 14] = ["composer", "music", "singer", "actor", "actress", "director", "writer", "author", "band", "lyricist",
        "poet", "group", "producer", "rapper"];
    let list = j["query"]["search"].as_array()?;
    let pages = || {
        list.iter().filter_map(|p| {
            let title = p["title"].as_str()?;
            // "Mani Ratnam (film)" isn't a person.
            let (who, what) = title.split_once(" (").unwrap_or((title, ""));
            let from = p["redirecttitle"].as_str().unwrap_or("");
            (what.is_empty() || PEOPLE.iter().any(|w| what.contains(w))).then_some((who, from))
        })
    };
    let key = names::key(meant);
    if key.is_empty() {
        return None;
    }
    let same = pages().find(|(who, _)| *who == name);
    let same = same.or_else(|| pages().find(|(who, _)| names::key(who) == key));
    let same = same.or_else(|| pages().find(|(_, from)| names::key(from) == key));
    let same = same.or_else(|| pages().find(|(who, _)| names::alike(who, meant)));
    same.map(|(who, _)| spelling(name, who))
}

fn musicbrainz_spelling(name: &str, j: &Json) -> Option<Spelling> {
    let key = names::key(name);
    let good = j["artists"].as_array()?.iter().filter(|a| a["score"].as_i64() >= Some(80));
    let mut found = good.filter_map(|a| {
        let who = a["name"].as_str()?;
        let alias = || a["aliases"].as_array().into_iter().flatten().any(|x| names::key(x["name"].as_str().unwrap_or("")) == key);
        (names::key(who) == key || alias() || names::alike(who, name)).then(|| spelling(name, who))
    });
    let first = found.next()?;
    // Two with nearly one name: if one is written just so, it is that one.
    Some(if found.any(|s| s == Spelling::Right) { Spelling::Right } else { first })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_searches() {
        let c = |s: &str| clean_name(s);
        assert_eq!(c("The.Movie.2014.1080p.x264"), ("The Movie".into(), Some("2014".into())));
        assert_eq!(c("Some Show - S01E02 - Pilot"), ("Some Show".into(), None));
        assert_eq!(c("2012 (2009)"), ("2012".into(), Some("2009".into())));
        assert_eq!(c("Nayakan [720p]"), ("Nayakan".into(), None));
        assert!(is_address(" https://x.com/a.jpg") && !is_address("Roja") && !is_address("https://a b"));
        assert_eq!(plain("What's Up: (Live) / A+B"), "What's Up Live A B");
    }

    #[test]
    fn best_title_first_and_each_picture_once() {
        let f = |t: &str, u: &str| Found { title: t.into(), by: String::new(), source: "x", full: u.into(), ..Default::default() };
        let r = ranked(vec![f("Roja Remix Hits", "1"), f("Other", "2"), f("Roja", "3"), f("Roja", "3")], "Roja", "");
        assert_eq!(r.iter().map(|f| f.full.as_str()).collect::<Vec<_>>(), ["3", "1", "2"]);
    }

    #[test]
    fn wikipedia_keeps_films_only() {
        let page = |i: i64, t: &str, d: &str| {
            serde_json::json!({"index": i, "title": t, "description": d, "thumbnail": {"source": "t"}, "original": {"source": t},
                "extract": "It is a 1987 Indian Tamil-language film."})
        };
        let j = serde_json::json!({"query": {"pages": [
            page(3, "Actor", "Indian film actor (born 1954)"),
            page(4, "Music", "Tamil-language film soundtrack"),
            page(2, "B", "1986 film directed by Someone"),
            page(1, "A", "1987 Indian film by Mani Ratnam"),
        ]}});
        assert_eq!(wikipedia_found(&j, false).iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!(wikipedia_found(&j, false)[0].language, "Tamil");
    }

    #[test]
    fn tmdb_answers() {
        let j = serde_json::json!({"results": [
            {"media_type": "movie", "title": "Nayakan", "release_date": "2010-02-01", "poster_path": "/b.jpg"},
            {"media_type": "movie", "title": "Nayakan", "release_date": "1987-10-21", "poster_path": "/a.jpg", "backdrop_path": "/wide.jpg"},
            {"media_type": "tv", "name": "Show", "first_air_date": "", "poster_path": "/c.jpg"},
            {"media_type": "movie", "title": "No poster", "poster_path": null},
            {"media_type": "person", "name": "Someone", "profile_path": "/p.jpg"},
        ]});
        let f = tmdb_found(&j, "1987");
        assert_eq!(f.iter().map(|f| f.by.as_str()).collect::<Vec<_>>(), ["1987 film", "1987 film", "2010 film", "series"]);
        assert_eq!((f[1].wide, f[1].full.as_str()), (true, "https://image.tmdb.org/t/p/w780/wide.jpg"));
        assert_eq!(choices(f.clone())[0].pictures.len(), 2, "both shapes of one film");
        assert_eq!(f[0].full, "https://image.tmdb.org/t/p/w780/a.jpg");
        assert_eq!(tmdb_found(&serde_json::json!({"movie_results": j["results"]}), "").len(), 4);
    }

    #[test]
    fn imdb_numbers_in_names() {
        assert_eq!(with_imdb("Nayakan (1987)", "tt0093603"), "Nayakan (1987) [imdbid-tt0093603]");
        assert_eq!(with_imdb("நாயகன் [IMDbID=tt1111111] 1080p", "tt0093603"), "நாயகன் 1080p [imdbid-tt0093603]");
        assert_eq!(imdb_in("Don [imdbid-tt0077451]").as_deref(), Some("tt0077451"));
        assert_eq!((imdb_in("Don [imdbid-x]"), without_imdb("Don [x]")), (None, "Don [x]".to_string()));
        let item = serde_json::json!({"claims": {"P345": [{"mainsnak": {"datavalue": {"value": "tt0093603"}}}]}});
        assert_eq!((imdb_claim(&item), imdb_claim(&Json::Null)), ("tt0093603".to_string(), String::new()));
    }

    #[test]
    fn imdb_numbers_in_comments() {
        assert_eq!(comment_with_imdb("", "tt0093603"), "IMDb: tt0093603");
        assert_eq!(comment_with_imdb("நல்ல படம்", "tt0093603"), "நல்ல படம் | IMDb: tt0093603");
        assert_eq!(comment_with_imdb("My copy | IMDb: tt1111111 (old)", "tt0093603"), "My copy | IMDb: tt0093603 (old)");
        assert_eq!(imdb_in_comment("imdbid=TT0093603").as_deref(), Some("tt0093603"));
        assert_eq!(imdb_in_comment("From https://www.imdb.com/ and IMDb, tt12"), None);
    }

    #[test]
    fn imdb_numbers_decide() {
        assert_eq!(imdb(" tt0093603 ").as_deref(), Some("tt0093603"));
        assert_eq!(imdb("https://m.imdb.com/title/tt0093603/?ref_=x").as_deref(), Some("tt0093603"));
        for no in ["tt12", "Matt0093603", "https://a.example/tt0093603", "https://www.imdb.com/name/nm0000230/", "tt00936o3"] {
            assert_eq!(imdb(no), None, "{no}");
        }
        fn none(_: &Ask) -> Result<Vec<Found>, String> {
            Ok(Vec::new())
        }
        fn film(_: &Ask) -> Result<Vec<Found>, String> {
            Ok(vec![Found { title: "Nayakan".into(), full: "1".into(), ..Default::default() }])
        }
        fn never(_: &Ask) -> Result<Vec<Found>, String> {
            panic!("asked without need")
        }
        let r = search_in(&[("A", none), ("B", film), ("C", never)], &ask(Mode::Video, "tt0093603", "", Language::Any));
        assert_eq!((r.found.len(), r.found[0].title.as_str(), r.more), (1, "Nayakan", false));
    }

    #[test]
    fn spelling_of_names() {
        let page = |t: &str, from: &str| serde_json::json!({"title": t, "redirecttitle": from});
        let j = serde_json::json!({"query": {"search": [page("Mani Rathnam (film)", ""), page("Mani Ratnam", ""), page("A. R. Rahman", ""), page("Ilaiyaraaja", "Ilayaraja")]}});
        let s = |n: &str, meant: &str| wikipedia_spelling(n, meant, &j);
        let other = |s: &str| Some(Spelling::Other(s.into()));
        assert_eq!(s("Mani Rathnam", "Mani Rathnam"), other("Mani Ratnam"));
        assert_eq!(s("A. R. Rahman", "A. R. Rahman"), Some(Spelling::Right));
        assert_eq!(s("A.R Rahman", "A.R Rahman"), other("A. R. Rahman"));
        assert_eq!(s("Illayaraja", "ilayaraja"), other("Ilaiyaraaja"));
        assert_eq!(s("Vidyasagar", "Vidyasagar"), None);
        let j = serde_json::json!({"query": {"redirects": [{"from": "Ilayaraja", "to": "Ilaiyaraaja"}, {"from": "Minmini", "to": "Firefly"}],
            "pages": [{"title": "Ilaiyaraaja"}, {"title": "Firefly"}, {"title": "K. S. Chithra"}, {"title": "Nobody", "missing": true}]}});
        assert_eq!(looked_up("Ilayaraja", &j), other("Ilaiyaraaja"));
        assert_eq!(looked_up("K. S. Chithra", &j), Some(Spelling::Right));
        assert_eq!((looked_up("Minmini", &j), looked_up("Nobody", &j)), (None, None));
        let m = serde_json::json!({"artists": [{"score": 100, "name": "Harris Jayaraj", "aliases": [{"name": "Haris Jeyaraj"}]}, {"score": 40, "name": "Deva"}]});
        assert_eq!(musicbrainz_spelling("haris jeyaraj", &m), other("Harris Jayaraj"));
        assert_eq!(musicbrainz_spelling("Deva", &m), None);
    }

    /// Real requests, see `live`.
    #[test]
    #[ignore]
    fn live_names() {
        let many = ["Ilayaraja", "Yuvan Shankar Raja", "Hariharan", "Haris Jeyaraj", "Qwzx Blorfen"].map(String::from);
        println!("at once: {:?}", check_names(&many));
        for (m, name, right) in [
            (Mode::Music, "Haris Jeyaraj", "Harris Jayaraj"),
            (Mode::Music, "Illayaraja", "Ilaiyaraaja"),
            (Mode::Music, "A.R Rahman", "A. R. Rahman"),
            (Mode::Music, "Yuvan Shankar Raja", "Yuvan Shankar Raja"),
            (Mode::Books, "Kalki Krishnamurty", "Kalki Krishnamurthy"),
            (Mode::Video, "Christoper Nolan", "Christopher Nolan"),
            (Mode::Video, "Mani Rathnam", "Mani Ratnam"),
            (Mode::Video, "Vijay Sethupathy", "Vijay Sethupathi"),
            (Mode::Music, "Qwzx Blorfen", ""),
        ] {
            let s = check_name(m, name);
            println!("{name}: {s:?} (hoped for: {right:?})");
            assert!(s.is_ok());
        }
    }

    fn ask(mode: Mode, title: &str, by: &str, language: Language) -> Ask {
        Ask { mode, title: title.into(), by: by.into(), year: String::new(), language, key: String::new(), all: false }
    }

    #[test]
    fn asks_no_more_than_needed_and_survives_failures() {
        fn down(_: &Ask) -> Result<Vec<Found>, String> {
            Err("busy".into())
        }
        fn roja(a: &Ask) -> Result<Vec<Found>, String> {
            // Knows the album under another artist only.
            let f = Found { title: "Roja (Soundtrack)".into(), by: String::new(), source: "x", full: "1".into(), ..Default::default() };
            Ok(if a.by.is_empty() { vec![f] } else { vec![] })
        }
        fn never(_: &Ask) -> Result<Vec<Found>, String> {
            panic!("asked without need")
        }
        let a = ask(Mode::Music, "Roja", "Actor", Language::Any);
        let r = search_in(&[("A", down), ("B", roja), ("C", never)], &a);
        assert_eq!((r.found.len(), r.problem.as_deref(), r.more), (1, Some("A: busy"), true));
        let r = search_in(&[("A", down), ("B", roja)], &Ask { all: true, ..a.clone() });
        assert_eq!((r.found.len(), r.more), (1, false));
        let r = search_in(&[("A", down)], &a);
        assert!(r.found.is_empty() && r.problem.is_some());
    }

    #[test]
    fn the_year_in_the_tags_comes_first() {
        let f = |title: &str, info: &str, u: &str| Found { title: title.into(), info: info.into(), source: "x", full: u.into(), ..Default::default() };
        let all = || vec![f("Roja", "2004 · 6 songs", "1"), f("Roja", "1992 · 6 songs", "2"), f("Roja Remix", "1992", "3"), f("Roja", "", "4")];
        let order = |year: &str| ranked(all(), "Roja", year).into_iter().map(|f| f.full).collect::<Vec<_>>();
        // The right name first, then the right year; nothing is left out.
        assert_eq!(order("1992"), ["2", "1", "4", "3"]);
        assert_eq!(order(""), ["1", "2", "4", "3"]);
        assert_eq!(order("1999"), ["1", "2", "4", "3"]);
    }

    #[test]
    fn same_names_are_told_apart() {
        let f = |by: &str, language: &str, u: &str| Found {
            title: "Don".into(),
            by: by.into(),
            language: language.into(),
            source: "x",
            full: u.into(),
            ..Default::default()
        };
        let all = || vec![f("2022 film", "Tamil", "1"), f("1978 film", "Hindi", "2"), f("2022 film", "Tamil", "3"), f("1995 film", "", "4")];
        let c = choices(all());
        assert_eq!(c.iter().map(|c| (c.info.as_str(), c.pictures.len())).collect::<Vec<_>>(), [("Tamil", 2), ("Hindi", 1), ("", 1)]);

        let source = |_: &Ask| Ok(vec![
            Found { title: "Don".into(), by: "a".into(), info: String::new(), language: "Hindi".into(), source: "x", thumb: String::new(), full: "1".into(), ..Default::default() },
        ]);
        let r = search_in(&[("A", source)], &ask(Mode::Video, "Don", "", Language::Tamil));
        assert!(r.found.is_empty(), "a film in another language");
        assert_eq!(Language::named_in("Roja (Malayalam) [Soundtrack]").as_deref(), Some("Malayalam"));
        assert_eq!(Language::named_in("Roja (Soundtrack)"), None);
        assert_eq!((Language::name("tam"), Language::name("Tamil"), Language::name("Pop")), ("Tamil".into(), "Tamil".into(), String::new()));
    }

    #[test]
    fn a_shared_page_leads_to_its_picture() {
        let at = |html: &str| page_picture(html, "https://a.example/film/1?x=2");
        assert_eq!(at(r#"<META content='/p.jpg?a=1&amp;b=2' property='og:image'/>"#).as_deref(), Some("https://a.example/p.jpg?a=1&b=2"));
        assert_eq!(at(r#"<meta name="x" content="y"><meta property="og:image" content="//cdn.example/ப.jpg">"#).as_deref(), Some("https://cdn.example/ப.jpg"));
        assert_eq!(at("<meta name=twitter:image content=https://b.example/t.png>").as_deref(), Some("https://b.example/t.png"));
        for none in ["", "<meta", "<p>og:image</p>", r#"<meta property="og:image" content="file:///etc/x">"#, "<meta property=\"og:image\" content="] {
            assert_eq!(at(none), None, "{none}");
        }
    }

    #[test]
    fn language_decides_who_is_asked() {
        let names = |a: &Ask| sources(a).iter().map(|(n, _)| *n).collect::<Vec<_>>();
        assert_eq!(names(&ask(Mode::Video, "x", "", Language::Tamil)), ["Wikipedia", "TVmaze"]);
        let keyed = Ask { key: "k".into(), ..ask(Mode::Video, "x", "", Language::Any) };
        assert_eq!(names(&keyed), ["TMDB", "Wikipedia", "TVmaze", "Apple"]);
        assert!(is_episode("S01E02") && !is_episode("seven") && !is_episode("se"));
        assert_eq!(names(&ask(Mode::Books, "x", "", Language::Tamil)), ["Open Library"]);
    }

    /// Real requests: `cargo test -p halo-tagsmith -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live() {
        let all = [
            ask(Mode::Music, "Roja", "A. R. Rahman", Language::Tamil),
            ask(Mode::Music, "Paasamalar", "Sivaji Ganesan", Language::Tamil),
            ask(Mode::Books, "Ponniyin Selvan", "Kalki", Language::Tamil),
            ask(Mode::Books, "Dune", "Frank Herbert", Language::English),
            ask(Mode::Video, "Nayakan", "1987", Language::Tamil),
            ask(Mode::Video, "Suzhal", "", Language::Tamil),
            ask(Mode::Video, "Don", "", Language::Any),
            ask(Mode::Video, "Don", "", Language::Tamil),
            ask(Mode::Video, "Breaking Bad", "", Language::Any),
            Ask { all: true, ..ask(Mode::Music, "Roja", "A. R. Rahman", Language::Any) },
            Ask { key: "wrong".into(), ..ask(Mode::Video, "Interstellar", "2014", Language::English) },
        ];
        for a in all {
            let r = search(&a);
            println!("== {} ({}): {} more={} problem={:?}", a.title, a.language, r.found.len(), r.more, r.problem);
            choices(r.found.clone()).iter().take(6).for_each(|c| println!("   {} | {} | {} | {} ×{}", c.title, c.by, c.info, c.source, c.pictures.len()));
            assert!(r.found[0].title.to_lowercase().contains(&a.title.to_lowercase()), "{r:?}");
            // (Some MusicBrainz releases have no picture.)
            let ok = r.found.iter().find_map(|f| thumbnail(&f.thumb).and(picture(&f.full).ok()).and_then(|b| crate::edit::fit(b).ok()));
            println!("   picture: {} bytes", ok.expect(&a.title).len());
            let again = Instant::now();
            assert_eq!(search(&a).found.len(), r.found.len());
            assert!(r.problem.is_some() || again.elapsed().as_millis() < 5, "remembered");
        }
        // By IMDb number: a film and a series, and both shapes for the series.
        for (id, name) in [("tt0093603", "Nayakan"), ("https://www.imdb.com/title/tt0903747/", "Breaking Bad")] {
            let r = search(&ask(Mode::Video, id, "1950", Language::Hindi));
            println!("== {id}: {r:?}");
            assert!(r.found.len() == 1 && r.found[0].title.contains(name));
            assert!(thumbnail(&r.found[0].full).is_some());
            if !r.found[0].more.is_empty() {
                let more = more_pictures(&r.found[0]);
                assert!(more.iter().any(|f| f.wide) && more.iter().any(|f| !f.wide), "{more:?}");
                let wide = crate::edit::fit(picture(&more.iter().find(|f| f.wide).unwrap().full).unwrap()).unwrap();
                let p = crate::edit::preview(&wide).unwrap();
                println!("   wide: {:?}, {} bytes", p.size, wide.len());
                assert!(p.size.0 == 750 && p.size.1 < 750);
            }
        }
        // Links: a page, and the picture itself.
        let page = linked("https://www.themoviedb.org/movie/157336").and_then(crate::edit::fit);
        println!("page link: {:?}", page.as_ref().map(Vec::len));
        assert!(linked("https://en.wikipedia.org/wiki/Interstellar_(film)").and_then(crate::edit::fit).is_ok());
        assert!(linked("https://en.wikipedia.org/w/api.php?action=query&format=json").is_err());
    }
}
