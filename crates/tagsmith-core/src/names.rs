//! Names inside tag values: splitting "A, B" into names, renaming one name
//! without touching its neighbours, and finding other spellings of a name.

use std::collections::BTreeSet;

use halo_tags::{Field, Kind, Tags, Value};

/// What separates names inside one value by default. Halo's default
/// (`scan.delimiters`), so both apps see the same artists, composers and genres.
pub const DELIMITERS: [char; 5] = [',', ';', '|', ':', '&'];

/// How names are separated in values, and joined when saving: the user's
/// choice in Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Style {
    split_at: Vec<char>,
    /// Words and signs of several characters that separate names too, in lower
    /// case.
    words: Vec<Vec<char>>,
    joiner: String,
}

impl Default for Style {
    fn default() -> Style {
        Style { split_at: DELIMITERS.to_vec(), words: Vec::new(), joiner: SEPARATOR.to_string() }
    }
}

impl Style {
    /// `split_at`'s characters split names (";" always does: it is how the
    /// form shows them); `joiner` goes between them, ";" when it is blank.
    pub fn new(split_at: &str, joiner: &str) -> Style {
        Style::with_words(split_at, &[], joiner)
    }

    /// `words` ("and", "feat.") split names as well, and so does the joiner:
    /// names that were saved with it are told apart again.
    pub fn with_words(split_at: &str, words: &[String], joiner: &str) -> Style {
        let mut chars: Vec<char> = split_at.chars().filter(|c| !c.is_whitespace()).collect();
        if !chars.contains(&';') {
            chars.push(';');
        }
        chars.dedup();
        let joiner = if joiner.trim().is_empty() { SEPARATOR.to_string() } else { joiner.to_string() };
        let mut all: Vec<Vec<char>> = words.iter().map(|w| lower(w.trim())).filter(|w| !w.is_empty()).collect();
        if !joiner.contains(|c| chars.contains(&c)) {
            // (With its spaces: " / " leaves "AC/DC" whole.)
            all.push(lower(&joiner));
        }
        // The longest first: "feat." before "feat".
        all.sort_by_key(|w| std::cmp::Reverse(w.len()));
        all.dedup();
        Style { split_at: chars, words: all, joiner }
    }

    /// Where the first separator in `text` is. A word is one only between
    /// spaces and after a name: not in "Anderson" or "And Also the Trees".
    pub fn next(&self, text: &str) -> Option<(usize, usize)> {
        if self.words.is_empty() {
            return text.char_indices().find(|(_, c)| self.split_at.contains(c)).map(|(i, c)| (i, i + c.len_utf8()));
        }
        let mut before: Option<char> = None;
        let mut named = false;
        for (i, c) in text.char_indices() {
            if named {
                if let Some(len) = self.words.iter().find_map(|w| word_at(&text[i..], w, before)) {
                    return Some((i, i + len));
                }
            }
            if self.split_at.contains(&c) {
                return Some((i, i + c.len_utf8()));
            }
            named |= !c.is_whitespace();
            before = Some(c);
        }
        None
    }

    /// What stands between the separators.
    pub fn parts<'a>(&'a self, text: &'a str) -> impl Iterator<Item = &'a str> {
        let mut rest = Some(text);
        std::iter::from_fn(move || {
            let t = rest?;
            match self.next(t) {
                Some((from, to)) => {
                    rest = Some(&t[to..]);
                    Some(&t[..from])
                }
                None => rest.take(),
            }
        })
    }

    pub fn names(&self, values: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for name in values.iter().flat_map(|v| self.parts(v)).map(str::trim) {
            if !name.is_empty() && !out.iter().any(|n| n == name) {
                out.push(name.to_string());
            }
        }
        out
    }

    pub fn tidy(&self, items: &[String]) -> Vec<String> {
        let names = self.names(items);
        if names.is_empty() { Vec::new() } else { vec![names.join(&self.joiner)] }
    }
}

fn lower(s: &str) -> Vec<char> {
    s.chars().map(|c| c.to_ascii_lowercase()).collect()
}

/// The length of the separator `w` if `text` starts with it; `before` is the
/// character before that.
fn word_at(text: &str, w: &[char], before: Option<char>) -> Option<usize> {
    let mut rest = text.chars();
    if !w.iter().all(|c| rest.next().is_some_and(|t| t.to_ascii_lowercase() == *c)) {
        return None;
    }
    let len = text.len() - rest.as_str().len();
    let letter = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let starts = !letter(w.first()) || before.is_some_and(char::is_whitespace);
    let ends = !letter(w.last()) || rest.next().is_some_and(char::is_whitespace);
    (starts && ends).then_some(len)
}

static STYLE: std::sync::RwLock<Option<Style>> = std::sync::RwLock::new(None);

/// Use `s` from now on, in every part of Tagsmith.
pub fn set_style(s: Style) {
    *STYLE.write().unwrap_or_else(|e| e.into_inner()) = Some(s);
}

/// The style in use.
pub fn style() -> Style {
    STYLE.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// Where the first separator in `text` is, as the style in use says.
fn next(text: &str) -> Option<(usize, usize)> {
    match &*STYLE.read().unwrap_or_else(|e| e.into_inner()) {
        Some(s) => s.next(text),
        None => Style::default().next(text),
    }
}

/// `text` up to the end of its last separator, and the rest.
pub fn last_part(text: &str) -> (&str, &str) {
    let mut at = 0;
    while let Some((_, to)) = next(&text[at..]) {
        at += to;
    }
    text.split_at(at)
}

/// The names in `values`, in order, without repeats.
pub fn split(values: &[String]) -> Vec<String> {
    match &*STYLE.read().unwrap_or_else(|e| e.into_inner()) {
        Some(s) => s.names(values),
        None => Style::default().names(values),
    }
}

/// What a file can be filtered by in `field`: each name of a list field, else
/// the whole value. Empty = the field isn't filled in.
pub fn of(tags: &Tags, field: Field) -> Vec<String> {
    match tags.get(field) {
        Value::List(l) => split(&l),
        Value::Text(t) => t.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).into_iter().collect(),
        Value::Number(n) => n.map(|n| n.to_string()).into_iter().collect(),
        Value::Pictures(_) => Vec::new(),
    }
}

/// `tags`' value of `field` with every name in `from` replaced by `to`; `None`
/// if it holds none of them (or `to` doesn't fit the field). The other names
/// and the separators around them stay as they are.
pub fn rename(tags: &Tags, field: Field, from: &BTreeSet<String>, to: &str) -> Option<Value> {
    let to = to.trim();
    if to.is_empty() {
        return None;
    }
    let new = match tags.get(field) {
        Value::List(items) => {
            let mut seen = false;
            let items = items.iter().filter_map(|i| rename_item(i, from, to, &mut seen)).collect();
            Value::List(items)
        }
        Value::Text(Some(t)) if from.contains(t.trim()) => Value::Text(Some(to.to_string())),
        Value::Number(Some(n)) if from.contains(&n.to_string()) => Value::Number(Some(to.parse().ok()?)),
        _ => return None,
    };
    (new != tags.get(field)).then_some(new)
}

/// One list item with its names replaced. `seen` is whether `to` was already
/// used in this file, so merging "Raja" and "Ilaiyaraaja" leaves one name.
fn rename_item(item: &str, from: &BTreeSet<String>, to: &str, seen: &mut bool) -> Option<String> {
    let mut out = String::new();
    let mut rest = item;
    let mut sep = String::new();
    let mut kept = 0;
    loop {
        let end = next(rest);
        let part = &rest[..end.map_or(rest.len(), |(from, _)| from)];
        let name = part.trim();
        let hit = from.contains(name) || name == to;
        if !(hit && *seen) {
            if kept > 0 {
                out.push_str(&sep);
            }
            match hit {
                true => {
                    *seen = true;
                    // Keep the spacing around the name.
                    let lead = &part[..part.len() - part.trim_start().len()];
                    let trail = &part[part.trim_end().len()..];
                    out.push_str(lead);
                    out.push_str(to);
                    out.push_str(trail);
                }
                false => out.push_str(part),
            }
            kept += 1;
        }
        let Some((from, to)) = end else { break };
        sep = rest[from..to].to_string();
        rest = &rest[to..];
    }
    let out = out.trim().to_string();
    (!out.is_empty()).then_some(out)
}

/// A name without case, accents, dots and spaces: "A. R. Rahman" = "AR Rahman".
pub fn key(name: &str) -> String {
    const FOLD: [(&str, char); 7] = [
        ("àáâãäåāăą", 'a'),
        ("çćč", 'c'),
        ("èéêëēėęě", 'e'),
        ("ìíîïīį", 'i'),
        ("ñńň", 'n'),
        ("òóôõöøō", 'o'),
        ("ùúûüūů", 'u'),
    ];
    name.chars()
        .flat_map(char::to_lowercase)
        .map(|c| FOLD.iter().find(|(set, _)| set.contains(c)).map_or(c, |(_, to)| *to))
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Are these two spellings of one name? Same [`key`], or the same words in
/// another order ("Rahman, A.R."), or a letter or two apart in a long name.
/// Only a suggestion: the user sees the names before anything changes.
pub fn alike(a: &str, b: &str) -> bool {
    let (ka, kb) = (key(a), key(b));
    if ka.is_empty() || kb.is_empty() {
        return false;
    }
    if ka == kb || words(a) == words(b) {
        return true;
    }
    // "Vol 1" and "Vol 2", or "1998" and "1999", are different things.
    let digits = |s: &str| s.chars().filter(|c| c.is_numeric()).collect::<String>();
    if digits(&ka) != digits(&kb) {
        return false;
    }
    let (ca, cb): (Vec<char>, Vec<char>) = (ka.chars().collect(), kb.chars().collect());
    let allowed = match ca.len().min(cb.len()) {
        0..=5 => 0,
        6..=9 => 1,
        _ => 2,
    };
    ca.len().abs_diff(cb.len()) <= allowed && distance(&ca, &cb) <= allowed
}

fn words(s: &str) -> Vec<String> {
    let mut w: Vec<String> = s.split(|c: char| !c.is_alphanumeric()).map(key).filter(|w| !w.is_empty()).collect();
    w.sort();
    w
}

/// Levenshtein distance.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// How names are written by default: one value, ";" between names, the
/// separator most players (Android ones too) split on.
pub const SEPARATOR: &str = ";";

/// `items` as they are saved: every name in one value, joined as the style
/// in use says.
pub fn tidy(items: &[String]) -> Vec<String> {
    style().tidy(items)
}

/// The text shown for a value in a form: names joined as the style in use says.
pub fn to_text(v: &Value) -> String {
    match v {
        Value::Text(t) => t.clone().unwrap_or_default(),
        Value::Number(n) => n.map(|n| n.to_string()).unwrap_or_default(),
        Value::List(l) => split(l).join(&style().joiner),
        Value::Pictures(_) => String::new(),
    }
}

/// The value typed into a form (empty clears the field). Names may be
/// separated by any of `DELIMITERS`; they are saved with ";".
pub fn from_text(field: Field, s: &str) -> Result<Value, String> {
    let s = s.trim();
    Ok(match field.kind() {
        Kind::Text => Value::Text((!s.is_empty()).then(|| s.to_string())),
        Kind::List => {
            Value::List(tidy(&[s.to_string()]))
        }
        Kind::Number if s.is_empty() => Value::Number(None),
        Kind::Number => {
            Value::Number(Some(s.parse().map_err(|_| format!("{} must be a whole number", field.label()))?))
        }
    })
}

/// `text` with the title `old` in it replaced by `new`: "Don - Tamil" → "Don 2 -
/// Tamil". `None` when it isn't there as whole words, or `new` already is.
pub fn retitle(text: &str, old: &str, new: &str) -> Option<String> {
    let (old, new) = (old.trim(), new.trim());
    if old.is_empty() || new.is_empty() || old == new || find_words(text, new).is_some() && new.len() > old.len() {
        return None;
    }
    let (from, to) = find_words(text, old)?;
    // "I" or "96" can mean anything in "96 kHz": only as the leading title.
    if old.chars().count() < 3 || old.chars().all(|c| c.is_ascii_digit()) {
        let rest = text[to..].trim_start();
        if from != 0 || !(rest.is_empty() || rest.starts_with(['-', '–', '—', ':', '|', '(', '[', '.', '_'])) {
            return None;
        }
    }
    Some(format!("{}{new}{}", &text[..from], &text[to..]))
}

/// Whether `what` is in `text` as whole words, in capitals or not.
pub fn has_words(text: &str, what: &str) -> bool {
    find_words(text, what).is_some()
}

/// Where `what` stands in `text` as whole words, in capitals or not.
fn find_words(text: &str, what: &str) -> Option<(usize, usize)> {
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    text.char_indices().map(|(i, _)| i).find_map(|i| {
        let mut rest = text[i..].chars();
        let hit = what.chars().all(|w| rest.next().is_some_and(|c| same(c, w)));
        let to = text.len() - rest.as_str().len();
        (hit && !word(text[..i].chars().next_back()) && !word(rest.next())).then_some((i, to))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composers(items: &[&str]) -> Tags {
        Tags { composers: items.iter().map(|s| s.to_string()).collect(), ..Default::default() }
    }

    fn renamed(items: &[&str], from: &[&str], to: &str) -> Option<Vec<String>> {
        let from = from.iter().map(|s| s.to_string()).collect();
        rename(&composers(items), Field::Composers, &from, to).map(|v| match v {
            Value::List(l) => l,
            _ => panic!(),
        })
    }

    #[test]
    fn titles_inside_other_names() {
        let r = |t, o, n| retitle(t, o, n);
        assert_eq!(r("don - Tamil 5.1", "Don", "Don 2").as_deref(), Some("Don 2 - Tamil 5.1"));
        assert_eq!(r("Tamil (Old Name)", "Old Name", "நாயகன்").as_deref(), Some("Tamil (நாயகன்)"));
        assert_eq!(r("நாயகன் - Forced", "நாயகன்", "Nayakan").as_deref(), Some("Nayakan - Forced"));
        assert_eq!(r("London - Tamil", "Don", "X"), None, "part of a word");
        assert_eq!(r("Don 2 - Tamil", "Don", "Don 2"), None, "there already");
        assert_eq!(r("Tamil", "Don", "X"), None);
        assert_eq!(r("Don - Tamil", "Don", ""), None);
        assert_eq!(r("AAC 96 kHz", "96", "X"), None);
        assert_eq!(r("96 kHz", "96", "X"), None);
        assert_eq!(r("96 - Tamil", "96", "Ninety Six").as_deref(), Some("Ninety Six - Tamil"));
    }

    #[test]
    fn splits_like_halo() {
        assert_eq!(split(&["A, B & C".into(), "B".into(), " ; ".into()]), ["A", "B", "C"]);
    }

    #[test]
    fn rename_leaves_the_neighbours_alone() {
        assert_eq!(renamed(&["Deva, Raja & Vidyasagar"], &["Raja"], "Ilaiyaraaja").unwrap(), ["Deva, Ilaiyaraaja & Vidyasagar"]);
        assert_eq!(renamed(&["Deva", "Raja"], &["Raja"], "Ilaiyaraaja").unwrap(), ["Deva", "Ilaiyaraaja"]);
        assert_eq!(renamed(&["Rajan"], &["Raja"], "Ilaiyaraaja"), None);
        assert_eq!(renamed(&["Raja"], &["Raja"], " "), None);
    }

    #[test]
    fn merging_spellings_leaves_one() {
        assert_eq!(renamed(&["Raja, Deva; Ilayaraja"], &["Raja", "Ilayaraja"], "Ilaiyaraaja").unwrap(), ["Ilaiyaraaja, Deva"]);
        assert_eq!(renamed(&["Raja", "Ilaiyaraaja"], &["Raja"], "Ilaiyaraaja").unwrap(), ["Ilaiyaraaja"]);
        assert_eq!(renamed(&["Raja, Deva", "Raja"], &["Raja"], "X").unwrap(), ["X, Deva"]);
    }

    #[test]
    fn rename_text_and_number() {
        let t = Tags { album: Some("Roja ".into()), year: Some(1992), ..Default::default() };
        let one = |s: &str| BTreeSet::from([s.to_string()]);
        assert_eq!(rename(&t, Field::Album, &one("Roja"), "Roja (OST)"), Some(Value::Text(Some("Roja (OST)".into()))));
        assert_eq!(rename(&t, Field::Year, &one("1992"), "1993"), Some(Value::Number(Some(1993))));
        assert_eq!(rename(&t, Field::Year, &one("1992"), "soon"), None);
    }

    #[test]
    fn finds_other_spellings() {
        assert!(alike("A. R. Rahman", "AR Rahman"));
        assert!(alike("Rahman A.R.", "A.R. Rahman"));
        assert!(alike("Ilaiyaraaja", "Ilayaraaja"));
        assert!(alike("Beyoncé", "Beyonce"));
        assert!(!alike("Deva", "Devi"));
        assert!(!alike("Greatest Hits Vol 1", "Greatest Hits Vol 2"));
        assert!(!alike("Harris Jayaraj", "Vidyasagar"));
    }

    #[test]
    fn the_style_says_how_names_are_split_and_joined() {
        let s = Style::new(",&", ";");
        assert_eq!(s.tidy(&["Earth | Wind & Fire, Deva; Mano".into()]), vec!["Earth | Wind;Fire;Deva;Mano".to_string()]);
        // Words separate names only as words, and after a name.
        let own = |w: &[&str], j: &str| Style::with_words(";,", &w.iter().map(|w| w.to_string()).collect::<Vec<_>>(), j);
        let s = own(&["and", "feat.", "//"], ";");
        assert_eq!(s.names(&["Raja and Deva AND Mano feat. Janaki".into()]), ["Raja", "Deva", "Mano", "Janaki"]);
        assert_eq!(s.names(&["Anderson, And Also the Trees; Rock-and-Roll//X".into()]), ["Anderson", "And Also the Trees", "Rock-and-Roll", "X"]);
        assert_eq!(s.names(&["Raja and".into()]), ["Raja and"], "still being typed");
        // What is written between names tells them apart, listed or not.
        for (joiner, saved) in [(" and ", "Raja and AC/DC"), (" / ", "Raja / AC/DC")] {
            let s = own(&[], joiner);
            assert_eq!(s.tidy(&["Raja;AC/DC".into()]), [saved]);
            assert_eq!(s.names(&[saved.into()]), ["Raja", "AC/DC"]);
        }
        // Written with "&", the names are still told apart when read again.
        let and = Style::new(&DELIMITERS.iter().collect::<String>(), " & ");
        assert_eq!(and.tidy(&["Raja;Deva, Mano".into()]), ["Raja & Deva & Mano"]);
        assert_eq!(and.names(&["Raja & Deva & Mano".into()]), ["Raja", "Deva", "Mano"]);
        // ";" always splits; a blank joiner is ";".
        assert_eq!(Style::new("", " ").tidy(&["A; B, C".into()]), vec!["A;B, C".to_string()]);
        assert_eq!(Style::new("", " "), Style { split_at: vec![';'], words: vec![], joiner: ";".into() });
        assert_eq!(Style::default().names(&["A | B".into()]), ["A", "B"]);
    }

    #[test]
    fn form_text_round_trips() {
        // Whatever separates the names, they are saved with ";".
        let v = from_text(Field::Artists, "S. Janaki,Ilaiyaraaja | Deva & Mano;").unwrap();
        assert_eq!(v, Value::List(vec!["S. Janaki;Ilaiyaraaja;Deva;Mano".into()]));
        assert_eq!(to_text(&v), "S. Janaki;Ilaiyaraaja;Deva;Mano");
        assert_eq!(from_text(Field::Genres, " ; ").unwrap(), Value::List(vec![]));
        assert_eq!(tidy(&["A".into(), "B, A".into()]), vec!["A;B".to_string()]);
        assert_eq!(to_text(&Value::List(vec!["A".into(), "B,C".into()])), "A;B;C");
        assert_eq!(from_text(Field::Year, " ").unwrap(), Value::Number(None));
        assert!(from_text(Field::Year, "19x").is_err());
    }
}
