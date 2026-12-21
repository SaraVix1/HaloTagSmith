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
}

impl Why {
    pub fn label(self) -> &'static str {
        match self {
            Why::Odd => "odd characters",
            Why::Spelling => "spelling",
            Why::Album => "not as in the rest of the album",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub field: Field,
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
                None => out.push(Suggestion { field: f, from, to, why, files: vec![e.path.clone()] }),
            }
        }
    }
    out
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
    t = without_sites(&t);
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches(|c: char| c == ' ' || "-_~|;,:".contains(c));
    // Nothing but such: then it's meant.
    (!t.is_empty() && t != s).then(|| t.to_string())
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
            "Dr.Dre", "A_B C", "...", "---", "ශ්‍රී", "Song (feat. X) [Live]", "St.Vincent", "x.in"] {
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
    fn known_mistakes_are_suggested_everywhere() {
        let mut known = Known::default();
        known.pick("Ilayaraja", "Ilaiyaraaja");
        let all = [song("1.mp3", "", "Deva, Ilayaraja"), song("2.mp3", "", "Deva, Ilayaraja"), song("3.mp3", "", "Deva")];
        let s = find(Mode::Music, all.iter(), all.iter(), &known);
        assert_eq!((s.len(), s[0].to.as_str(), s[0].why, s[0].files.len()), (1, "Deva, Ilaiyaraaja", Why::Spelling, 2));
    }
}
