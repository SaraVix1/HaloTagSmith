//! Show, season and episode as the files of a series have them in their names:
//! "Some.Show.S01E02.1080p.mkv", "Some Show 1x02", "Season 1/Episode 2".

use std::path::{Path, PathBuf};

use crate::names;
use crate::online::{clean_name, without_imdb};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    pub show: Option<String>,
    pub season: Option<u32>,
    pub episode: u32,
    /// "Pilot", when the name has it.
    pub name: Option<String>,
}

/// The titles to give episodes: those in downloaded files are often wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Titles {
    /// "Some Show S01E02"
    #[default]
    Show,
    /// "Pilot"; as `Show` where the file's name has none.
    Name,
    Keep,
}

/// What to fill in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fill {
    pub titles: Titles,
    /// The new title in the names of audio and subtitles as well.
    pub tracks: bool,
}

impl Default for Fill {
    fn default() -> Fill {
        Fill { titles: Titles::default(), tracks: true }
    }
}

/// What the form will say of one file, for the user to confirm.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Planned {
    pub path: PathBuf,
    /// No episode: only the title and year count.
    pub film: bool,
    pub year: String,
    pub old_year: String,
    /// The new names of audio and subtitles.
    pub tracks: Vec<String>,
    /// Nothing would change.
    pub same: bool,
    /// Empty when it isn't known, as is the season.
    pub show: String,
    pub season: String,
    pub episode: String,
    pub old_title: String,
    pub title: String,
}

/// "Some Show S01E02"
pub fn title(show: &str, season: &str, episode: u32) -> String {
    let season = season.trim().parse::<u32>().map(|s| format!("S{s:02}")).unwrap_or_default();
    format!("{} {season}E{episode:02}", show.trim()).trim().to_string()
}

/// The name of the episode, from what follows its number.
fn name_in(rest: &str) -> Option<String> {
    const NOT_NAMES: [&str; 26] = [
        "tamil", "telugu", "hindi", "malayalam", "kannada", "english", "dual", "multi", "web", "webdl", "hdtv", "uhd", "hdr", "sdr", "nf",
        "amzn", "dsnp", "hmax", "zee5", "proper", "repack", "aac", "ddp5", "dd5", "esub", "esubs",
    ];
    // More episodes in the same file: "E03", "-E03".
    let mut rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
    while let Some(r) = rest.strip_prefix(['E', 'e']) {
        let after = r.trim_start_matches(|c: char| c.is_ascii_digit());
        if after.len() == r.len() || after.starts_with(char::is_alphanumeric) {
            break;
        }
        rest = after.trim_start_matches(|c: char| !c.is_alphanumeric());
    }
    // (The first word always counts as a name's; this one is taken off again.)
    let clean = clean_name(&format!("x {rest}")).0;
    let words = clean.split_whitespace().skip(1).take_while(|w| !NOT_NAMES.contains(&w.to_lowercase().as_str()));
    let name = words.collect::<Vec<_>>().join(" ");
    Some(name.trim_matches(['-', ' ']).to_string()).filter(|n| n.chars().any(char::is_alphabetic))
}

/// Reads on from a place in a name; the name in lower case.
#[derive(Clone, Copy)]
struct At<'a>(&'a [char]);

impl<'a> At<'a> {
    fn word(self, w: &str) -> Option<At<'a>> {
        let n = w.chars().count();
        (self.0.len() >= n && w.chars().eq(self.0[..n].iter().copied())).then(|| At(&self.0[n..]))
    }

    /// A number of at most `most` digits, with no digit after it.
    fn number(self, most: usize) -> Option<(u32, At<'a>)> {
        let n = self.0.iter().take_while(|c| c.is_ascii_digit()).count();
        let text: String = self.0[..n].iter().collect();
        (1..=most).contains(&n).then_some(())?;
        Some((text.parse().ok()?, At(&self.0[n..])))
    }

    fn gap(self) -> At<'a> {
        let n = self.0.iter().take_while(|c| " ._-,".contains(**c)).count();
        At(&self.0[n..])
    }

    /// The end of the name, or of a word in it.
    fn ends(self) -> bool {
        self.0.first().is_none_or(|c| !c.is_alphanumeric())
    }
}

/// Season, episode, and what follows them.
fn both(at: At) -> Option<(u32, u32, At)> {
    if let Some((s, on)) = at.word("season").and_then(|a| a.gap().number(2)) {
        let on = on.gap();
        let on = on.word("episode").or_else(|| on.word("ep")).or_else(|| on.word("e"))?;
        let (e, on) = on.gap().number(3)?;
        return Some((s, e, on));
    }
    if let Some((s, on)) = at.word("s").and_then(|a| a.number(2)) {
        let on = on.gap();
        let (e, on) = on.word("ep").or_else(|| on.word("e"))?.number(3)?;
        return Some((s, e, on));
    }
    // "1x02", not "1280x720" or "2x4".
    let (s, on) = at.number(2)?;
    let on = on.word("x").filter(|a| a.0.get(1).is_some_and(char::is_ascii_digit))?;
    let (e, on) = on.number(3)?;
    on.ends().then_some((s, e, on))
}

fn alone(at: At) -> Option<(u32, At)> {
    let long = at.word("episode").or_else(|| at.word("ep")).map(At::gap);
    let (e, on) = long.or_else(|| at.word("e"))?.number(3)?;
    on.ends().then_some((e, on))
}

fn starts(lower: &[char]) -> impl Iterator<Item = usize> + '_ {
    (0..lower.len()).filter(|i| *i == 0 || !lower[i - 1].is_alphanumeric())
}

/// (Not `to_lowercase` of it all: some letters become two.)
fn letters(s: &str) -> (Vec<char>, Vec<char>) {
    let chars: Vec<char> = s.chars().collect();
    let lower = chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    (chars, lower)
}

/// The season a folder is for, and what stands before it: "Season 1", "S01",
/// "Some.Show.S01.1080p", "Specials".
fn season(folder: &str) -> Option<(u32, String)> {
    let (chars, l) = letters(folder);
    if folder.trim().eq_ignore_ascii_case("specials") {
        return Some((0, String::new()));
    }
    let found = starts(&l).find_map(|i| {
        let on = At(&l[i..]).word("season").map(At::gap).or_else(|| At(&l[i..]).word("s"))?;
        let (n, _) = on.number(2).filter(|(_, on)| on.ends())?;
        Some((n, chars[..i].iter().collect()))
    });
    found
}

/// What the folders of a file say.
#[derive(Default)]
struct Place {
    show: Option<String>,
    /// It is a season's folder.
    season: Option<u32>,
}

/// "Some Show/Season 1/…", "Some.Show.S01.1080p/…" or "Some Show/…"
fn place(file: &Path) -> Place {
    // Folders for all kinds of things aren't shows.
    const NOT_SHOWS: [&str; 22] = [
        "download", "downloads", "video", "videos", "movie", "movies", "film", "films", "tv", "tv shows", "tv series", "shows", "series",
        "web series", "webseries", "media", "new folder", "dcim", "camera", "desktop", "documents", "home",
    ];
    let show = |name: &str| Some(clean_name(name).0).filter(|s| s.chars().any(char::is_alphanumeric) && !NOT_SHOWS.contains(&s.to_lowercase().as_str()));
    let name = |p: Option<&Path>| p.and_then(Path::file_name).and_then(|n| n.to_str()).map(String::from);
    let parent = file.parent();
    let Some(folder) = name(parent) else { return Place::default() };
    match season(&folder) {
        Some((n, before)) => Place { show: show(&before).or_else(|| show(&name(parent?.parent())?)), season: Some(n) },
        None => Place { show: show(&folder), season: None },
    }
}

/// In a season's folder a number alone is the episode's: "01 - Pilot",
/// "Some Show 05", and "105" in the first season.
fn numbered(lower: &[char], chars: &[char], place: &Place) -> Option<(usize, u32, usize)> {
    let season = place.season?;
    let found = |i: usize| At(&lower[i..]).number(3).filter(|(_, on)| on.ends()).map(|(n, on)| (i, n, on.0.len()));
    let show = place.show.as_deref().map(names::key).unwrap_or_default();
    let after_show = || starts(lower).filter(|i| *i > 0).find(|i| !show.is_empty() && names::key(&chars[..*i].iter().collect::<String>()) == show);
    let (i, n, left) = after_show().and_then(found).or_else(|| found(0))?;
    let n = if season > 0 && n > 100 && n / 100 == season { n % 100 } else { n };
    Some((i, n, left))
}

/// What the name of `file` and its folders say; `None` when it isn't an
/// episode's.
pub fn read(file: &Path) -> Option<Episode> {
    let stem = file.file_stem()?.to_str()?;
    let (chars, lower) = letters(stem);
    let place = place(file);
    let found = starts(&lower).find_map(|i| both(At(&lower[i..])).map(|(s, e, on)| (i, Some(s), e, on.0.len())));
    let found = found.or_else(|| starts(&lower).find_map(|i| alone(At(&lower[i..])).map(|(e, on)| (i, place.season, e, on.0.len()))));
    let (i, season, episode, left) = found.or_else(|| numbered(&lower, &chars, &place).map(|(i, e, left)| (i, place.season, e, left)))?;
    let named = Some(clean_name(&chars[..i].iter().collect::<String>()).0).filter(|s| !s.is_empty());
    let show = match (named, place.show) {
        // The folder of a series is written with more care.
        (Some(n), Some(f)) if place.season.is_some() && names::key(&n) == names::key(&f) => Some(f),
        (n, f) => n.or(f),
    };
    let name = name_in(&chars[chars.len() - left..].iter().collect::<String>());
    Some(Episode { show, season, episode, name })
}

/// The title and year of a film, from its file's name: "Nayakan", 1987. `None`
/// for names that cameras and phones give.
pub fn film(file: &Path) -> Option<(String, Option<String>)> {
    const CAMERAS: [&str; 7] = ["vid", "img", "mov", "pxl", "dsc", "mvi", "whatsapp video"];
    let (title, year) = clean_name(&without_imdb(file.file_stem()?.to_str()?));
    let l = title.to_lowercase();
    let camera = CAMERAS.iter().filter_map(|c| l.strip_prefix(c)).any(|r| r.trim_start_matches([' ', '-']).starts_with(|c: char| c.is_ascii_digit()));
    (title.chars().any(char::is_alphanumeric) && !camera).then_some((title, year))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodes_in_file_names() {
        let is = |name: &str, show: &str, season: u32, episode: u32| {
            let some = |s: &str| Some(s.to_string()).filter(|s| !s.is_empty());
            let e = read(Path::new(name)).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((e.show, e.season, e.episode), (some(show), Some(season).filter(|s| *s > 0), episode), "{name}");
        };
        is("Some.Show.S01E02.1080p.WEB-DL.x264.mkv", "Some Show", 1, 2);
        is("Some Show - s1e12 - Pilot.mp4", "Some Show", 1, 12);
        is("Some_Show_(2019)_S02.EP03.mkv", "Some Show", 2, 3);
        is("Some Show 1x02.mkv", "Some Show", 1, 2);
        is("Some Show Season 2 Episode 4 720p.mkv", "Some Show", 2, 4);
        is("S01E02E03.mkv", "", 1, 2);
        is("இரவு S01 E05.mkv", "இரவு", 1, 5);
        is("Some Show/Season 3/Episode 7 - Home.mkv", "Some Show", 3, 7);
        // The folders say the rest.
        is("TV/Some Show/Season 1/01 - Pilot.mkv", "Some Show", 1, 1);
        is("Some Show/Season 1/105.mkv", "Some Show", 1, 5);
        is("24/Season 1/24 05.mkv", "24", 1, 5);
        is("Some.Show.S02.1080p.WEB-DL/03.mkv", "Some Show", 2, 3);
        is("Some Show/S01E02.mkv", "Some Show", 1, 2);
        is("Downloads/S01E02.mkv", "", 1, 2);
        is("The Office/Season 1/the.office.S01E02.mkv", "The Office", 1, 2);
        is("Mine/Season 1/Other.Show.S01E02.mkv", "Other Show", 1, 2);
        is("www.site.com - Some.Show.S01E02.mkv", "Some Show", 1, 2);
        is("Some Show/S03/Some Show E07.mkv", "Some Show", 3, 7);
        is("Some Show EP 104.mkv", "Some Show", 0, 104);
        for film in ["The.Movie.2014.1080p.x264.mkv", "WALL-E.2008.mkv", "Film 1280x720.mkv", "Se7en.mkv", "Ep 2008.mkv", "Apollo 13.mkv", "4x4.mkv", "Films/12.mkv"] {
            assert_eq!(read(Path::new(film)), None, "{film}");
        }
    }

    #[test]
    fn films() {
        let is = |f: &str| film(Path::new(f)).map(|(t, y)| (t, y.unwrap_or_default()));
        let some = |t: &str, y: &str| Some((t.to_string(), y.to_string()));
        assert_eq!(is("Nayakan.1987.1080p.BluRay.mkv"), some("Nayakan", "1987"));
        assert_eq!(is("Nayakan (1987) [imdbid-tt0093603].mkv"), some("Nayakan", "1987"));
        assert_eq!(is("www.site.com - Roja (1992) Tamil 720p.mkv"), some("Roja", "1992"));
        assert_eq!(is("Roja.1080p.mkv"), some("Roja", ""));
        assert_eq!(is("2012.2009.mkv"), some("2012", "2009"));
        for none in ["VID_20240101_120000.mp4", "PXL_20240101.mp4", "WhatsApp Video 2024-01-01.mp4"] {
            assert_eq!(is(none), None, "{none}");
        }
    }

    #[test]
    fn titles_of_episodes() {
        let name = |f: &str| read(Path::new(f)).unwrap().name.unwrap_or_default();
        assert_eq!(name("Some.Show.S01E02.The.Long.Road.1080p.WEB-DL.mkv"), "The Long Road");
        assert_eq!(name("Some Show - S01E02 - Pilot.mkv"), "Pilot");
        assert_eq!(name("Some Show 1x02 (Home).mkv"), "Home");
        assert_eq!(name("Some.Show.S01E02E03.Echo.720p.mkv"), "Echo");
        for none in ["Some.Show.S01E02.1080p.mkv", "Some.Show.S01E02.Tamil.WEB-DL.mkv", "Some.Show.S01E02.mkv", "Some.Show.S01E02-E03.mkv"] {
            assert_eq!(name(none), "", "{none}");
        }
        assert_eq!(title("Some Show", "1", 2), "Some Show S01E02");
        assert_eq!(title("Some Show", "", 104), "Some Show E104");
        assert_eq!(title("", "2", 3), "S02E03");
    }
}
