//! Which fields each mode shows, and the values shared by the selected files.

use std::fmt;

use tagsmith_core::folder::Entry;
use tagsmith_core::{names, Field};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Music,
    Books,
}

impl Mode {
    pub fn label(self, f: Field) -> &'static str {
        match (self, f) {
            (Mode::Books, Field::Album) => "Book title",
            (Mode::Books, Field::Artists) => "Author",
            (Mode::Books, Field::Title) => "Chapter title",
            (Mode::Books, Field::Track) => "Chapter #",
            (Mode::Books, Field::TrackTotal) => "Chapter total",
            _ => f.label(),
        }
    }

    /// The fields always in the form.
    pub fn main(self) -> &'static [Field] {
        use Field::*;
        match self {
            Mode::Music => {
                &[Title, Artists, Album, AlbumArtists, Composers, Genres, Year, Track, TrackTotal, Disc, DiscTotal, Comment]
            }
            Mode::Books => {
                &[Album, Artists, Narrator, Series, SeriesPart, Genres, Year, Publisher, Title, Track, TrackTotal, Description]
            }
        }
    }

    /// The fields behind "More fields".
    pub fn more(self) -> impl Iterator<Item = Field> {
        Field::ALL.into_iter().filter(move |f| !self.main().contains(f))
    }

    pub fn columns(self) -> &'static [(Field, u16)] {
        use Field::*;
        match self {
            Mode::Music => &[(Track, 1), (Title, 6), (Artists, 5), (Album, 5), (Composers, 4), (Genres, 3), (Year, 2)],
            Mode::Books => &[(Track, 1), (Title, 5), (Album, 5), (Artists, 4), (Narrator, 4), (Series, 4), (Year, 2)],
        }
    }

    /// Every field, the most useful first.
    pub fn filters(self) -> Vec<FieldChoice> {
        use Field::*;
        let first: &[Field] = match self {
            Mode::Music => &[Composers, Artists, AlbumArtists, Album, Genres, Year],
            Mode::Books => &[Album, Artists, Narrator, Series, Genres, Year],
        };
        let rest = Field::ALL.into_iter().filter(|f| !first.contains(f));
        first.iter().copied().chain(rest).map(|field| FieldChoice { field, mode: self }).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldChoice {
    pub field: Field,
    pub mode: Mode,
}

impl fmt::Display for FieldChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.mode.label(self.field))
    }
}

/// A field's value over the selected files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shared {
    Same(String),
    Mixed,
}

pub fn shared<'a>(mut files: impl Iterator<Item = &'a Entry>, field: Field) -> Shared {
    let Some(first) = files.next().map(|e| e.tags.get(field)) else {
        return Shared::Same(String::new());
    };
    match files.all(|e| e.tags.get(field) == first) {
        true => Shared::Same(names::to_text(&first)),
        false => Shared::Mixed,
    }
}
