//! Tags that look wrong, and what they may have to be. Only suggestions: the
//! user takes each or says it is right.

use std::collections::HashMap;
use std::path::PathBuf;

use halo_tags::{Field, Kind, Value};

use crate::folder::Entry;
use crate::known::{Known, PEOPLE};
use crate::mode::Mode;
use crate::names;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Characters or web addresses that don't belong there.
    Odd,
    /// The user picked another spelling before.
    Spelling,
    /// The rest of the album has another one.
    Album,
    /// A track's name without the video's title.
    Track,
}

impl Why {
    pub fn label(self) -> &'static str {
        match self {
            Why::Odd => "odd characters",
            Why::Spelling => "spelling",
            Why::Album => "not as in the rest of the album",
            Why::Track => "not the video's title",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub field: Field,
    /// For the name of a track: which, and what it is called in the
    /// form ("Audio 1"). `field` is then the title.
    pub track: Option<(u64, String)>,
    pub from: String,
    pub to: String,
    pub why: Why,
    pub files: Vec<PathBuf>,
}

/// The field with whom an album is by.
fn owner(m: Mode) -> Option<Field> {
    match m {
        Mode::Music => Some(Field::AlbumArtists),
        Mode::Books => Some(Field::Artists),
        Mode::Video => None,
    }
}

fn album(e: &Entry) -> Option<(PathBuf, String)> {
    let name = e.tags.album.as_deref().map(names::key).filter(|a| !a.is_empty())?;
    Some((e.path.parent()?.to_path_buf(), name))
}

/// Suggestions for `files`; `all` are the files of the same type in the folder.
pub fn find<'a>(m: Mode, files: impl Iterator<Item = &'a Entry>, all: impl Iterator<Item = &'a Entry>, known: &Known) -> Vec<Suggestion> {
    let files: Vec<&Entry> = files.filter(|e| e.error.is_none()).collect();
    // Whom the albums of these files are by, for most of their files.
    let mut albums: HashMap<(PathBuf, String), Vec<(String, usize)>> = files.iter().filter_map(|e| album(e)).map(|a| (a, Vec::new())).collect();
    if let Some(f) = owner(m) {
        for e in all.filter(|e| e.error.is_none()) {
            let Some(by) = album(e).and_then(|a| albums.get_mut(&a)) else { continue };
            let name = names::to_text(&mend(f, &e.tags.get(f), known).0);
            match by.iter_mut().find(|(n, _)| *n == name) {
                Some((_, n)) => *n += 1,
                None if name.is_empty() => {}
                None => by.push((name, 1)),
            }
        }
    }
    let skip = [Field::Comment, Field::Description, Field::OriginalDate, Field::Copyright, Field::Isrc, Field::Language];
    let mut out: Vec<Suggestion> = Vec::new();
    for f in m.main().iter().copied().chain(m.more()).filter(|f| f.kind() != Kind::Number && !skip.contains(f)) {
        for e in &files {
            let old = e.tags.get(f);
            let from = names::to_text(&old);
            let (new, mut why) = mend(f, &old, known);
            let mut to = names::to_text(&new);
            if owner(m) == Some(f) {
                // (The first of equals, so that both files aren't told to
                // become the other.)
                let by = album(e).and_then(|a| albums.get(&a)).and_then(|l| l.iter().rev().max_by_key(|(_, n)| *n));
                if let Some((by, _)) = by.filter(|(by, _)| *by != to) {
                    (to, why) = (by.clone(), Why::Album);
                }
            }
            if to == from || to.is_empty() || known.is_kept(m, f, &from, &to) {
                continue;
            }
            match out.iter_mut().find(|s| s.field == f && s.from == from && s.to == to) {
                Some(s) => s.files.push(e.path.clone()),
                None => out.push(Suggestion { field: f, track: None, from, to, why, files: vec![e.path.clone()] }),
            }
        }
    }
    out
}

/// Languages as names, by their two- and three-letter codes (both of those
/// there are for some).
const LANGUAGES: [(&str, &[&str]); 40] = [
    ("Tamil", &["ta", "tam"]), ("Telugu", &["te", "tel"]), ("Hindi", &["hi", "hin"]), ("Malayalam", &["ml", "mal"]),
    ("Kannada", &["kn", "kan"]), ("Bengali", &["bn", "ben"]), ("Marathi", &["mr", "mar"]), ("Gujarati", &["gu", "guj"]),
    ("Punjabi", &["pa", "pan"]), ("Urdu", &["ur", "urd"]), ("Odia", &["or", "ori", "ory"]), ("Sinhala", &["si", "sin"]),
    ("Sanskrit", &["sa", "san"]), ("Assamese", &["as", "asm"]), ("Nepali", &["ne", "nep"]), ("English", &["en", "eng"]),
    ("French", &["fr", "fre", "fra"]), ("German", &["de", "ger", "deu"]), ("Spanish", &["es", "spa"]), ("Italian", &["it", "ita"]),
    ("Portuguese", &["pt", "por"]), ("Russian", &["ru", "rus"]), ("Japanese", &["ja", "jpn"]), ("Korean", &["ko", "kor"]),
    ("Chinese", &["zh", "chi", "zho"]), ("Arabic", &["ar", "ara"]), ("Thai", &["th", "tha"]), ("Indonesian", &["id", "ind"]),
    ("Malay", &["ms", "may", "msa"]), ("Vietnamese", &["vi", "vie"]), ("Turkish", &["tr", "tur"]), ("Dutch", &["nl", "dut", "nld"]),
    ("Swedish", &["sv", "swe"]), ("Norwegian", &["no", "nor", "nob"]), ("Danish", &["da", "dan"]), ("Finnish", &["fi", "fin"]),
    ("Polish", &["pl", "pol"]), ("Hebrew", &["he", "heb"]), ("Greek", &["el", "gre", "ell"]), ("Persian", &["fa", "per", "fas"]),
];

/// What tells one track from another, as it is written.
const DETAILS: [&str; 11] = ["Original", "Dubbed", "Commentary", "Forced", "SDH", "CC", "Signs", "Songs", "Stereo", "Mono", "Atmos"];

/// "Tamil" for "tam", "ta" or "ta-IN"; empty for none or one not known.
pub fn language(code: &str) -> &'static str {
    let code = code.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
    LANGUAGES.iter().find(|(_, codes)| codes.contains(&code.as_str())).map_or("", |(name, _)| name)
}

/// What the picture's track called `name` may be called in a video titled
/// `title`: the title instead of a site's name. Players show it (Jellyfin in
/// its Video line). Other names stay, "Director's cut" say.
pub fn video_name(title: &str, name: &str) -> Option<(String, Why)> {
    let (title, name) = (title.trim(), name.trim());
    let clean = cleaned(name).filter(|c| c != name);
    if without_sites(name) == name || clean.as_ref().is_some_and(|c| names::has_words(c, title)) {
        return clean.map(|c| (c, Why::Odd));
    }
    // (A title that is a site's name itself is no better.)
    (!title.is_empty() && without_sites(title) == title).then(|| (title.to_string(), Why::Track))
}

/// What an audio or subtitle track called `name` may be called in a video
/// titled `title`: "Don - Tamil 5.1", from its language and what it said of
/// itself. `None` when the title is in it already and nothing odd is.
pub fn track_name(title: &str, code: &str, name: &str) -> Option<(String, Why)> {
    let (title, name) = (title.trim(), name.trim());
    if title.is_empty() || name.is_empty() {
        return None;
    }
    if names::has_words(name, title) {
        return cleaned(name).filter(|c| !c.is_empty() && c != name).map(|c| (c, Why::Odd));
    }
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let same = |w: &&str, a: &str| w.eq_ignore_ascii_case(a);
    let mut parts: Vec<String> = Vec::new();
    let lang = match language(code) {
        "" => LANGUAGES.iter().map(|(n, _)| *n).find(|n| words.iter().any(|w| same(w, n))).unwrap_or(""),
        l => l,
    };
    if !lang.is_empty() {
        parts.push(lang.to_string());
    }
    // "DDP5.1", "AAC 2.0", "(7.1)".
    let tokens = name.split(|c: char| !(c.is_alphanumeric() || c == '.'));
    let channels = tokens.filter_map(|t| ["7.1", "5.1", "2.1", "2.0"].into_iter().find(|c| t.ends_with(c)));
    for part in channels.chain(DETAILS.into_iter().filter(|d| words.iter().any(|w| same(w, d)))) {
        if !parts.iter().any(|p| p == part) {
            parts.push(part.to_string());
        }
    }
    let new = match parts.is_empty() {
        true => title.to_string(),
        false => format!("{title} - {}", parts.join(" ")),
    };
    (new != name).then_some((new, Why::Track))
}

/// A value with odd characters cleaned and known mistakes in names corrected.
fn mend(f: Field, v: &Value, known: &Known) -> (Value, Why) {
    let clean = |s: &str| cleaned(s).unwrap_or_else(|| s.to_string());
    let new = match v {
        Value::Text(Some(t)) => Value::Text(Some(clean(t))),
        Value::List(l) => Value::List(l.iter().map(|i| clean(i)).collect()),
        other => other.clone(),
    };
    match PEOPLE.contains(&f).then(|| spelled(f, &new, known)).flatten() {
        Some(v) => (v, Why::Spelling),
        None => (new, Why::Odd),
    }
}

/// `v` with the names in it as the user has picked them before; `None` when all
/// are so.
pub fn spelled(f: Field, v: &Value, known: &Known) -> Option<Value> {
    let mut tags = halo_tags::Tags::default();
    set(&mut tags, f, v)?;
    let mut new = None;
    for name in names::of(&tags, f) {
        let Some(right) = known.fix(&name) else { continue };
        if let Some(v) = names::rename(&tags, f, &std::collections::BTreeSet::from([name]), right) {
            set(&mut tags, f, &v)?;
            new = Some(v);
        }
    }
    new
}

fn set(t: &mut halo_tags::Tags, f: Field, v: &Value) -> Option<()> {
    match (f, v) {
        (Field::Artists, Value::List(l)) => t.artists = l.clone(),
        (Field::AlbumArtists, Value::List(l)) => t.album_artists = l.clone(),
        (Field::Composers, Value::List(l)) => t.composers = l.clone(),
        (Field::Narrator, Value::List(l)) => t.narrator = l.clone(),
        (Field::Lyricist, Value::List(l)) => t.lyricist = l.clone(),
        (Field::Conductor, Value::Text(s)) => t.conductor = s.clone(),
        _ => return None,
    }
    Some(())
}

/// `s` without what doesn't belong into a tag; `None` when nothing does.
pub fn cleaned(s: &str) -> Option<String> {
    let mut t = decoded(s).unwrap_or_else(|| s.to_string());
    for (code, c) in [("&amp;", "&"), ("&quot;", "\""), ("&#39;", "'"), ("&#039;", "'"), ("&apos;", "'")] {
        t = t.replace(code, c);
    }
    // (Joiners stay: Indian scripts need them.)
    let odd = |c: char| c.is_control() || matches!(c, '\u{200b}' | '\u{feff}' | '\u{fffd}' | '\u{2190}'..='\u{2bff}' | '\u{fe0f}' | '\u{1f000}'..);
    t = t.chars().map(|c| if c == '\u{a0}' || c.is_control() { ' ' } else { c }).filter(|c| !odd(*c)).collect();
    if t.contains('_') && !t.contains(' ') {
        t = t.replace('_', " ");
    }
    t = without_loose_dashes(&without_sites(&t));
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches(|c: char| c == ' ' || "-_~|;,:".contains(c));
    // Nothing but such: then it's meant.
    (!t.is_empty() && t != s).then(|| t.to_string())
}

/// "[DD+5.1 - ]" → "[DD+5.1]": what stood behind the dash is gone.
fn without_loose_dashes(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if ")]}".contains(c) {
            let t = out.trim_end();
            if let Some(before) = t.strip_suffix(['-', '–', '|']).filter(|b| b.ends_with(' ') && !b.trim_end().ends_with(['(', '[', '{'])) {
                out.truncate(before.trim_end().len());
            }
        }
        out.push(c);
    }
    out
}

/// Without "www.site.com", "[320kbps]" and the brackets left empty by that.
fn without_sites(s: &str) -> String {
    const ENDS: [&str; 16] =
        ["com", "net", "org", "in", "info", "co", "io", "me", "la", "cc", "biz", "fm", "ws", "live", "mobi", "xyz"];
    let edge = |c: char| c.is_whitespace() || "()[]{}<>|~,;".contains(c);
    let site = |w: &str| {
        let w = w.trim_start_matches("https://").trim_start_matches("http://").trim_matches(|c| c == '-' || c == '/' || c == ':');
        let w = w.split('/').next().unwrap_or(w).to_lowercase();
        let Some((name, end)) = w.rsplit_once('.') else { return false };
        // Any country's, when it says so itself.
        if name.starts_with("www.") && name.len() > 5 && (2..=6).contains(&end.len()) && end.bytes().all(|b| b.is_ascii_alphabetic()) {
            return true;
        }
        ENDS.contains(&end) && name.chars().count() > 2 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
            && name.split('.').any(|p| p.len() > 2)
    };
    let digits = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    let rate = |w: &str| w.to_lowercase().strip_suffix("kbps").is_some_and(digits);
    // Words and what stands between them, in turn.
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let first = rest.chars().next().is_some_and(edge);
        let end = rest.find(|c| edge(c) != first).unwrap_or(rest.len());
        parts.push(&rest[..end]);
        rest = &rest[end..];
    }
    let mut out = String::new();
    let mut any = false;
    for (i, p) in parts.iter().enumerate() {
        let two = p.eq_ignore_ascii_case("kbps") && i > 1 && digits(parts[i - 2]);
        let next = digits(p) && parts.get(i + 2).is_some_and(|n| n.eq_ignore_ascii_case("kbps"));
        // "Song-Site.com": what stands before the last dash stays.
        match p.rsplit_once('-').filter(|(a, b)| !a.is_empty() && !a.contains('.') && site(b)) {
            Some((before, _)) => out.push_str(before),
            None if site(p) || rate(p) || two || next => {}
            None => {
                out.push_str(p);
                continue;
            }
        }
        any = true;
    }
    if !any {
        return s.to_string();
    }
    for _ in 0..3 {
        for (a, b) in [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')] {
            for gap in ["", " ", "  "] {
                out = out.replace(&format!("{a}{gap}{b}"), " ");
            }
        }
    }
    // "Don - www.site.com - Tamil": one dash is enough.
    let mut out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    while out.contains(" - - ") {
        out = out.replace(" - - ", " - ");
    }
    out
}

/// "BeyoncÃ©" → "Beyoncé": UTF-8 that was once read as Windows-1252.
fn decoded(s: &str) -> Option<String> {
    const HIGH: [u32; 32] = [
        0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d, 0x8f,
        0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178,
    ];
    if s.is_ascii() {
        return None;
    }
    let bytes: Option<Vec<u8>> = s
        .chars()
        .map(|c| match c as u32 {
            n if n < 0x80 || (0x80..0x100).contains(&n) => Some(n as u8),
            n => HIGH.iter().position(|h| *h == n).map(|i| 0x80 + i as u8),
        })
        .collect();
    String::from_utf8(bytes?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use halo_tags::Tags;

    #[test]
    fn cleans_only_what_is_odd() {
        let c = |s: &str| cleaned(s);
        for (from, to) in [
            ("Kannana_Kanne", "Kannana Kanne"),
            ("Vaseegara - MassTamilan.com", "Vaseegara"),
            ("Roja [www.StarMusiQ.com]", "Roja"),
            ("Roja - www.1TamilMV.de", "Roja"),
            ("Roja - www.1TamilMV.de - Tamil", "Roja - Tamil"),
            ("Ramayana - [DD+5.1 - ] - Tamil", "Ramayana - [DD+5.1] - Tamil"),
            ("Ramayana - [DD+5.1 - 192Kbps] - Tamil", "Ramayana - [DD+5.1] - Tamil"),
            ("Rowdy Baby-Masstamilan.io", "Rowdy Baby"),
            ("Munbe Vaa (320 Kbps)", "Munbe Vaa"),
            ("Munbe Vaa [128kbps] - Tamil", "Munbe Vaa - Tamil"),
            ("BeyoncÃ©", "Beyoncé"),
            ("It’s Me", "It’s Me"),
            ("Itâ€™s Me", "It’s Me"),
            ("à®°à¯‹à®œà®¾", "ரோஜா"),
            ("★ Roja ★", "Roja"),
            ("Simon &amp; Garfunkel", "Simon & Garfunkel"),
            ("  Two   spaces ", "Two spaces"),
            ("- Roja -", "Roja"),
        ] {
            assert_eq!(c(from).unwrap_or(from.into()), to, "{from}");
        }
        for right in ["ரோஜா", "Beyoncé", "AC/DC", "#1 Crush", "N*E*R*D", "will.i.am", "S. P. B.", "What?!", "Mr. in", "Vol. 1 (Live)",
            "Dr.Dre", "A_B C", "...", "---", "ශ්‍රී", "Song (feat. X) [Live]", "St.Vincent", "x.in", "Live (-)", "[ - ]", "A - - B", "www.", "Take (2 -3)"] {
            assert_eq!(c(right), None, "{right}");
        }
    }

    fn song(name: &str, by: &str, composer: &str) -> Entry {
        let list = |s: &str| if s.is_empty() { vec![] } else { vec![s.to_string()] };
        let tags = Tags { album: Some("Roja".into()), album_artists: list(by), composers: list(composer), ..Default::default() };
        crate::folder::tests::entry(name, tags)
    }

    #[test]
    fn one_album_has_one_album_artist() {
        let all = [song("m/1.mp3", "A. R. Rahman", ""), song("m/2.mp3", "A. R. Rahman", ""), song("m/3.mp3", "AR Rehman", ""),
            song("m/4.mp3", "", ""), song("other/1.mp3", "Someone", "")];
        let mut known = Known::default();
        let find = |known: &Known| find(Mode::Music, all.iter(), all.iter(), known);
        let s = find(&known);
        assert_eq!(s.iter().map(|s| (s.from.as_str(), s.to.as_str(), s.why)).collect::<Vec<_>>(),
            [("AR Rehman", "A. R. Rahman", Why::Album), ("", "A. R. Rahman", Why::Album)]);
        known.keep(Mode::Music, Field::AlbumArtists, "", "A. R. Rahman");
        assert_eq!(find(&known).len(), 1, "it was said to be right");
        // Two against two: one of them, for both.
        let even = [song("1.mp3", "X", ""), song("2.mp3", "Y", "")];
        assert_eq!(super::find(Mode::Music, even.iter(), even.iter(), &known).len(), 1);
    }

    #[test]
    fn tracks_are_named_after_the_title() {
        let t = |code, name| track_name("Don", code, name).map(|(n, w)| (n, w == Why::Track));
        let new = |n: &str| Some((n.to_string(), true));
        assert_eq!(t("tam", "Old.Movie.2019.1080p - YTS"), new("Don - Tamil"));
        assert_eq!(t("", "Tamil DDP5.1 [TamilMV]"), new("Don - Tamil 5.1"));
        assert_eq!(t("en-US", "Some Film (SDH)"), new("Don - English SDH"));
        assert_eq!(t("eng", "Forced"), new("Don - English Forced"));
        assert_eq!(t("und", "Track 2"), new("Don"));
        assert_eq!(t("mal", "Commentary 2.0 - stereo"), new("Don - Malayalam 2.0 Commentary Stereo"));
        // Right as it is, or nothing to go by.
        for (code, name) in [("tam", "Don - Tamil"), ("eng", "DON (English)"), ("tam", "")] {
            assert_eq!(t(code, name), None, "{name}");
        }
        assert_eq!(track_name("", "tam", "Anything"), None);
        assert_eq!(track_name("Don", "tam", "Don - Tamil - www.TamilMV.xyz").map(|s| s.0).as_deref(), Some("Don - Tamil"));
        assert_eq!((language("ta-IN"), language("FRE"), language("xx")), ("Tamil", "French", ""));
    }

    #[test]
    fn the_picture_is_not_named_after_a_site() {
        let v = |name| video_name("Ramayana", name).map(|(n, _)| n);
        for name in ["www.1TamilMV.de", "[www.TamilMV.xyz]", "Some.Film.2019 - www.site.com"] {
            assert_eq!(v(name).as_deref(), Some("Ramayana"), "{name}");
        }
        assert_eq!(v("Ramayana - www.1TamilMV.de").as_deref(), Some("Ramayana"));
        for right in ["", "Ramayana", "Director's cut", "HEVC 10bit"] {
            assert_eq!(v(right), None, "{right}");
        }
        assert_eq!(video_name("", "www.site.com"), None);
        assert_eq!(video_name("www.site.com", "www.site.com"), None);
    }

    #[test]
    fn known_mistakes_are_suggested_everywhere() {
        let mut known = Known::default();
        known.pick("Ilayaraja", "Ilaiyaraaja");
        let all = [song("1.mp3", "", "Deva, Ilayaraja"), song("2.mp3", "", "Deva, Ilayaraja"), song("3.mp3", "", "Deva")];
        let s = find(Mode::Music, all.iter(), all.iter(), &known);
        assert_eq!((s.len(), s[0].to.as_str(), s[0].why, s[0].files.len()), (1, "Deva;Ilaiyaraaja", Why::Spelling, 2));
    }
}
