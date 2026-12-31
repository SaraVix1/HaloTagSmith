//! What is remembered between runs. Where that is kept is up to each app.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::mode::Mode;
use crate::online::Language;

const HISTORY: usize = 50;

/// 1: names are joined with ";", no longer "; ".
const VERSION: u32 = 1;

/// Characters of the longest separator.
const LONGEST_SPLIT: usize = 12;

/// The usual separators, and what they are called.
const SPLITS: [(&str, &str); 7] =
    [(";", "Semicolon"), (",", "Comma"), ("|", "Bar"), ("&", "Ampersand"), (":", "Colon"), ("/", "Slash"), ("and", "Word:")];

const JOINERS: [(&str, &str); 6] = [
    (";", "A;B  (semicolon)"),
    ("; ", "A; B  (semicolon and space)"),
    (", ", "A, B  (comma)"),
    (" & ", "A & B  (ampersand)"),
    (" and ", "A and B  (word)"),
    (" / ", "A / B  (slash)"),
];

fn is_usual(text: &str) -> bool {
    SPLITS.iter().any(|(t, _)| t.eq_ignore_ascii_case(text))
}

/// Something that can separate names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    pub text: String,
    pub label: String,
    pub on: bool,
    /// Added by the user.
    pub own: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Which defaults it was written with; 0 = before there was a number.
    #[serde(default)]
    pub version: u32,
    pub light: bool,
    /// Folders opened before, newest first.
    pub music_folders: Vec<PathBuf>,
    pub book_folders: Vec<PathBuf>,
    pub video_folders: Vec<PathBuf>,
    /// Relative column widths of the file list; empty = the defaults.
    pub music_columns: Vec<f32>,
    pub book_columns: Vec<f32>,
    pub video_columns: Vec<f32>,
    /// Save videos in the file itself instead of through a copy.
    pub video_direct: bool,
    /// The user's own key for posters from TMDB.
    pub tmdb_key: String,
    /// An IMDb number that is kept goes into the file name too, for Jellyfin.
    pub imdb_in_name: bool,
    /// Of the covers searched online.
    pub cover_language: Language,
    /// Of the player, 0 to 1; none = full.
    pub volume: Option<f32>,
    /// The characters that separate names inside a value.
    pub split_at: String,
    /// Words, and signs the user added, that separate names too.
    pub split_words: Vec<String>,
    /// What is written between names when saving.
    pub name_separator: String,
    /// A saved file's other name fields are written with `name_separator` too.
    pub tidy_names: bool,
    /// Names known from other files are offered while typing.
    pub name_hints: bool,
    /// Tags that look wrong are pointed out above the form.
    pub show_suggestions: bool,
    /// Files other programs left damaged are mended while saving.
    pub mend: bool,
    /// Look for a newer version of the app at the start.
    pub look_for_updates: bool,
    /// Offer previews too, not only stable versions.
    pub preview_updates: bool,
    /// When there was last nothing newer (seconds since 1970).
    pub last_look: u64,
    /// The tag of the version the user doesn't want to hear of again.
    pub skipped_version: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            version: VERSION,
            light: false,
            music_folders: Vec::new(),
            book_folders: Vec::new(),
            video_folders: Vec::new(),
            music_columns: Vec::new(),
            book_columns: Vec::new(),
            video_columns: Vec::new(),
            video_direct: false,
            tmdb_key: String::new(),
            imdb_in_name: false,
            cover_language: Language::default(),
            volume: None,
            split_at: crate::names::DELIMITERS.iter().collect(),
            split_words: Vec::new(),
            name_separator: crate::names::SEPARATOR.to_string(),
            tidy_names: true,
            name_hints: true,
            show_suggestions: true,
            mend: true,
            look_for_updates: true,
            preview_updates: false,
            last_look: 0,
            skipped_version: String::new(),
        }
    }
}

impl Settings {
    /// From the text of a settings file; what it lacks gets its default.
    pub fn parse(text: &str) -> Settings {
        let mut s: Settings = serde_json::from_str(text).unwrap_or_default();
        // It was the default then, saved like a choice.
        if s.version < 1 && s.name_separator == "; " {
            s.name_separator = crate::names::SEPARATOR.to_string();
        }
        s.version = VERSION;
        s
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Every option as it first was; the folders opened, column widths and
    /// TMDB key stay.
    pub fn reset(&mut self) {
        let keep = std::mem::take(self);
        *self = Settings {
            music_folders: keep.music_folders,
            book_folders: keep.book_folders,
            video_folders: keep.video_folders,
            music_columns: keep.music_columns,
            book_columns: keep.book_columns,
            video_columns: keep.video_columns,
            tmdb_key: keep.tmdb_key,
            ..Settings::default()
        };
    }

    /// How names are split and joined, as these settings say.
    pub fn style(&self) -> crate::names::Style {
        crate::names::Style::with_words(&self.split_at, &self.split_words, &self.name_separator)
    }

    /// What can separate names: the usual ones, then the user's own.
    pub fn splits(&self) -> Vec<Split> {
        let on = |t: &str| match t.chars().next() {
            Some(c) if t.chars().count() == 1 => c == ';' || self.split_at.contains(c),
            _ => self.has_word(t),
        };
        let usual = SPLITS.iter().map(|(t, label)| Split { text: t.to_string(), label: label.to_string(), on: on(t), own: false });
        let own = self.split_words.iter().filter(|w| !is_usual(w)).map(|w| Split { text: w.clone(), label: w.clone(), on: true, own: true });
        usual.chain(own).collect()
    }

    /// Let `text` separate names, or no longer. One of the user's own is gone
    /// when it is switched off.
    pub fn set_split(&mut self, text: &str, on: bool) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Type a sign or a word first.".into());
        }
        if text.chars().count() > LONGEST_SPLIT {
            return Err(format!("A separator can have up to {LONGEST_SPLIT} characters."));
        }
        let usual = is_usual(text);
        match text.chars().next().filter(|_| usual && text.chars().count() == 1) {
            Some(c) => {
                self.split_at.retain(|x| x != c);
                if on {
                    self.split_at.push(c);
                }
            }
            None => {
                let known = self.has_word(text);
                if !on {
                    self.split_words.retain(|w| !w.eq_ignore_ascii_case(text));
                } else if !known {
                    self.split_words.push(if usual { text.to_lowercase() } else { text.to_string() });
                }
            }
        }
        // It is no longer in the list of what can be written.
        if !on && !self.joiners().iter().any(|(j, _)| *j == self.name_separator) {
            self.name_separator = crate::names::SEPARATOR.to_string();
        }
        Ok(())
    }

    fn has_word(&self, text: &str) -> bool {
        self.split_words.iter().any(|w| w.eq_ignore_ascii_case(text))
    }

    /// What can be written between names, and how that looks.
    pub fn joiners(&self) -> Vec<(String, String)> {
        let usual = JOINERS.iter().map(|(j, label)| (j.to_string(), label.to_string()));
        let own = self.split_words.iter().filter(|w| !is_usual(w)).map(|w| (format!(" {w} "), format!("A {w} B  (your own)")));
        usual.chain(own).collect()
    }

    pub fn folders(&self, m: Mode) -> &Vec<PathBuf> {
        match m {
            Mode::Music => &self.music_folders,
            Mode::Books => &self.book_folders,
            Mode::Video => &self.video_folders,
        }
    }

    fn folders_mut(&mut self, m: Mode) -> &mut Vec<PathBuf> {
        match m {
            Mode::Music => &mut self.music_folders,
            Mode::Books => &mut self.book_folders,
            Mode::Video => &mut self.video_folders,
        }
    }

    pub fn opened(&mut self, m: Mode, folder: &Path) {
        self.forget(m, folder);
        let list = self.folders_mut(m);
        list.insert(0, folder.to_path_buf());
        list.truncate(HISTORY);
    }

    pub fn forget(&mut self, m: Mode, folder: &Path) {
        self.folders_mut(m).retain(|r| r != folder);
    }

    pub fn columns(&mut self, m: Mode) -> &mut Vec<f32> {
        match m {
            Mode::Music => &mut self.music_columns,
            Mode::Books => &mut self.book_columns,
            Mode::Video => &mut self.video_columns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separators_of_ones_own() {
        let mut s = Settings::default();
        let on = |s: &Settings| s.splits().into_iter().filter(|x| x.on).map(|x| x.text).collect::<Vec<_>>();
        assert_eq!(on(&s), [";", ",", "|", "&", ":"], "not the word at first");
        for text in ["AND", " feat. ", "+", "feat.", "/"] {
            s.set_split(text, true).unwrap();
        }
        s.set_split(",", false).unwrap();
        assert_eq!(on(&s), [";", "|", "&", ":", "/", "and", "feat.", "+"]);
        assert!(s.set_split("  ", true).is_err() && s.set_split("much too long for one", true).is_err());
        assert_eq!(s.style().names(&["Raja + Deva and Mano feat. Janaki".into()]), ["Raja", "Deva", "Mano", "Janaki"]);
        // Written with it, until it is taken away.
        s.name_separator = s.joiners().pop().unwrap().0;
        assert_eq!(s.style().tidy(&["Raja;Deva".into()]), ["Raja + Deva"]);
        assert_eq!(on(&Settings::parse(&s.to_text())), on(&s));
        s.set_split("+", false).unwrap();
        assert_eq!(s.name_separator, ";");
        s.reset();
        assert_eq!(on(&s), [";", ",", "|", "&", ":"]);
    }

    #[test]
    fn the_old_separator_gives_way_once() {
        assert_eq!(Settings::parse(r#"{"name_separator": "; ", "light": true}"#).name_separator, ";");
        assert_eq!(Settings::parse(r#"{"name_separator": " / "}"#).name_separator, " / ");
        // Chosen since: it stays.
        let chosen = Settings { name_separator: "; ".into(), ..Settings::default() };
        assert_eq!(Settings::parse(&chosen.to_text()).name_separator, "; ");
    }
}
