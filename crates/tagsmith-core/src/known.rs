//! The names seen so far, each field's apart: every opened folder adds its own.
//! They are suggested while typing, and can be checked online when the user asks
//! for that. The spelling the user picks is the one kept.

use std::collections::{BTreeMap, BTreeSet};

use halo_tags::{Field, Kind};
use serde::{Deserialize, Serialize};

use crate::folder::Entry;
use crate::mode::Mode;
use crate::names;

/// Names kept per field.
const MOST: usize = 5000;
/// "It's right as it is" answers kept.
const MOST_KEPT: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// Not checked online yet.
    New,
    /// Found online, or picked by the user.
    Right,
    /// Checked, but not known there.
    Unknown,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    lists: BTreeMap<String, BTreeMap<String, State>>,
    /// Wrong spellings, and the right one the user picked.
    fixes: BTreeMap<String, String>,
    /// Suggestions the user turned down.
    kept: BTreeSet<String>,
}

/// Fields that hold people (or bands), whose spelling can be checked online.
pub const PEOPLE: [Field; 6] =
    [Field::Artists, Field::AlbumArtists, Field::Composers, Field::Lyricist, Field::Conductor, Field::Narrator];

/// The fields whose names are remembered.
pub fn fields(m: Mode) -> impl Iterator<Item = Field> {
    let named = |f: &Field| PEOPLE.contains(f) || [Field::Album, Field::Genres, Field::Series, Field::Publisher].contains(f);
    m.filters().into_iter().filter(named)
}

/// A director isn't a conductor and a cast isn't a narrator, though both share
/// a tag: each type of files has its own lists.
fn key(m: Mode, f: Field) -> String {
    format!("{}/{f:?}", m.name())
}

impl Known {
    pub fn parse(text: &str) -> Known {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Remember the names in these files; were there new ones?
    pub fn learn<'a>(&mut self, m: Mode, files: impl Iterator<Item = &'a Entry> + Clone) -> bool {
        let mut any = false;
        for f in fields(m) {
            let list = self.lists.entry(key(m, f)).or_default();
            for name in files.clone().flat_map(|e| names::of(&e.tags, f)) {
                if list.len() < MOST && !list.contains_key(&name) && !self.fixes.contains_key(&name) {
                    list.insert(name, State::New);
                    any = true;
                }
            }
        }
        self.lists.retain(|_, l| !l.is_empty());
        any
    }

    pub fn list(&self, m: Mode, f: Field) -> impl Iterator<Item = (&str, State)> {
        self.lists.get(&key(m, f)).into_iter().flatten().map(|(n, s)| (n.as_str(), *s))
    }

    /// Names of this field that go with what is typed, the likeliest first.
    pub fn matches(&self, m: Mode, f: Field, typed: &str) -> Vec<String> {
        const SHOWN: usize = 6;
        let (before, typed) = last_name(f, typed);
        // Not one typed already.
        let earlier: Vec<String> = names::split(&[before.to_string()]).iter().map(|n| names::key(n)).collect();
        let want = names::key(typed);
        if want.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(u8, bool, &str)> = Vec::new();
        for (name, state) in self.list(m, f).filter(|(n, _)| !earlier.contains(&names::key(n))) {
            let word = || name.split(|c: char| !c.is_alphanumeric()).any(|w| names::key(w).starts_with(&want));
            let whole = names::key(name);
            let how = match () {
                _ if whole.starts_with(&want) => 0,
                _ if word() => 1,
                _ if want.chars().count() > 2 && whole.contains(&want) => 2,
                _ => continue,
            };
            found.push((how, state != State::Right, name));
        }
        // It is there already.
        if found.iter().any(|(.., n)| *n == typed) && found.len() == 1 {
            return Vec::new();
        }
        found.sort();
        found.into_iter().map(|(.., n)| n.to_string()).filter(|n| n != typed).take(SHOWN).collect()
    }

    /// The names of people not checked yet, each once.
    pub fn unchecked(&self) -> Vec<(Mode, String)> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for m in Mode::ALL {
            for f in fields(m).filter(|f| PEOPLE.contains(f)) {
                for (n, s) in self.list(m, f) {
                    if s == State::New && seen.insert(n) {
                        out.push((m, n.to_string()));
                    }
                }
            }
        }
        out
    }

    fn people(&mut self) -> impl Iterator<Item = &mut BTreeMap<String, State>> {
        let keys: Vec<String> = Mode::ALL.into_iter().flat_map(|m| PEOPLE.map(|f| key(m, f))).collect();
        self.lists.iter_mut().filter(move |(k, _)| keys.contains(k)).map(|(_, l)| l)
    }

    /// Note what a check found, wherever this name is.
    pub fn set(&mut self, name: &str, state: State) {
        self.people().filter_map(|l| l.get_mut(name)).for_each(|s| *s = state);
    }

    /// The user picked `right` for `wrong`: only that one stays in the lists,
    /// and `wrong` is known as a mistake from now on.
    pub fn pick(&mut self, wrong: &str, right: &str) {
        if wrong == right {
            return self.set(wrong, State::Right);
        }
        for l in self.people() {
            if l.remove(wrong).is_some() {
                l.insert(right.to_string(), State::Right);
            }
        }
        self.fixes.remove(right);
        self.fixes.values_mut().filter(|v| *v == wrong).for_each(|v| *v = right.to_string());
        self.fixes.insert(wrong.to_string(), right.to_string());
    }

    pub fn fix(&self, name: &str) -> Option<&str> {
        self.fixes.get(name).map(String::as_str)
    }

    pub fn forget(&mut self, m: Mode, f: Field, name: &str) {
        if let Some(l) = self.lists.get_mut(&key(m, f)) {
            l.remove(name);
        }
    }

    fn kept_key(m: Mode, f: Field, from: &str, to: &str) -> String {
        format!("{}|{from}|{to}", key(m, f))
    }

    /// Don't suggest this again.
    pub fn keep(&mut self, m: Mode, f: Field, from: &str, to: &str) {
        if self.kept.len() < MOST_KEPT {
            self.kept.insert(Known::kept_key(m, f, from, to));
        }
    }

    pub fn is_kept(&self, m: Mode, f: Field, from: &str, to: &str) -> bool {
        self.kept.contains(&Known::kept_key(m, f, from, to))
    }
}

/// What comes before the name being typed, and that name: after the last
/// ",", ";", "&" or other separator, in fields of several names.
fn last_name(f: Field, text: &str) -> (&str, &str) {
    let several = f.kind() == Kind::List || PEOPLE.contains(&f);
    let (before, name) = if several { names::last_part(text) } else { ("", text) };
    (before, name.trim())
}

/// What is typed with its last name completed to `name`.
pub fn complete(f: Field, text: &str, name: &str) -> String {
    match last_name(f, text).0 {
        "" => name.to_string(),
        // A space after the separator only where one was typed.
        before => {
            let gap = if text[before.len()..].starts_with(char::is_whitespace) { " " } else { "" };
            format!("{before}{gap}{name}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use halo_tags::Tags;

    fn song(artist: &str, composer: &str) -> Entry {
        let tags = Tags { artists: vec![artist.into()], composers: vec![composer.into()], ..Default::default() };
        crate::folder::tests::entry("a.mp3", tags)
    }

    #[test]
    fn each_field_suggests_its_own_names() {
        let mut k = Known::default();
        assert!(k.learn(Mode::Music, [song("S. Janaki", "Ilayaraja, A. R. Rahman"), song("Rajesh", "Raj")].iter()));
        assert!(!k.learn(Mode::Music, [song("Rajesh", "Raj")].iter()), "nothing new");
        assert!(k.learn(Mode::Music, [song("Rajesh", "Harris Jayaraj")].iter()), "a second folder adds its own");
        let m = |k: &Known, f, t: &str| k.matches(Mode::Music, f, t);
        assert_eq!(m(&k, Field::Composers, "ra"), ["Raj", "A. R. Rahman"]);
        assert_eq!(m(&k, Field::Composers, "raj"), ["Raj", "Harris Jayaraj", "Ilayaraja"]);
        assert_eq!(m(&k, Field::Artists, "raj"), ["Rajesh"]);
        assert_eq!(m(&k, Field::Composers, "Raj; AR"), ["A. R. Rahman"]);
        assert_eq!(complete(Field::Composers, "Raj; AR", "A. R. Rahman"), "Raj; A. R. Rahman");
        assert_eq!(complete(Field::Composers, "Raj;AR", "A. R. Rahman"), "Raj;A. R. Rahman");
        assert_eq!(complete(Field::Album, "Ro; j", "Roja"), "Roja");
        // After any separator, for the second, third… name.
        assert_eq!(m(&k, Field::Composers, "Harris Jayaraj, ar"), ["A. R. Rahman"]);
        assert_eq!(m(&k, Field::Composers, "Deva & Raj, Harris Jayaraj | ilay"), ["Ilayaraja"]);
        assert_eq!(m(&k, Field::Composers, "Raj, ra"), ["A. R. Rahman"], "Raj is there already");
        assert_eq!(complete(Field::Composers, "Harris Jayaraj, ar", "A. R. Rahman"), "Harris Jayaraj, A. R. Rahman");
        assert_eq!(complete(Field::Composers, "Deva & ilay", "Ilayaraja"), "Deva & Ilayaraja");
        assert_eq!(m(&k, Field::Album, "Hits, r"), Vec::<String>::new(), "an album is one name");
        assert!(m(&k, Field::Composers, "Harris Jayaraj").is_empty() && m(&k, Field::Composers, " ").is_empty());
        assert!(k.matches(Mode::Books, Field::Composers, "raj").is_empty());
    }

    #[test]
    fn the_picked_spelling_is_kept() {
        let mut k = Known::default();
        let files = [song("Ilayaraja", "Ilayaraja"), song("X", "Illayaraja")];
        k.learn(Mode::Music, files.iter());
        assert_eq!(k.unchecked().len(), 3);
        k.pick("Illayaraja", "Ilayaraja");
        k.pick("Ilayaraja", "Ilaiyaraaja");
        assert_eq!((k.fix("Illayaraja"), k.fix("Ilayaraja")), (Some("Ilaiyaraaja"), Some("Ilaiyaraaja")));
        assert_eq!(k.list(Mode::Music, Field::Composers).collect::<Vec<_>>(), [("Ilaiyaraaja", State::Right)]);
        assert!(!k.learn(Mode::Music, files.iter()), "mistakes don't come back");
        k.set("X", State::Unknown);
        assert!(k.unchecked().is_empty());
        // Changed their mind.
        k.pick("Ilaiyaraaja", "Ilayaraja");
        assert_eq!((k.fix("Ilayaraja"), k.fix("Illayaraja")), (None, Some("Ilayaraja")));
        let again = Known::parse(&k.to_text());
        assert_eq!((again.fixes, again.lists), (k.fixes, k.lists));
        assert!(Known::parse("{").lists.is_empty());
    }
}
