//! Which fields each mode shows, and the values shared by the selected files.

use std::fmt;

use tagsmith_core::folder::Entry;
use tagsmith_core::{names, video, Field};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Music,
    Books,
    Video,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Music, Mode::Books, Mode::Video];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Music => "Music",
            Mode::Books => "Audiobooks",
            Mode::Video => "Video",
        }
    }

    /// Is this file shown in this mode? Each file is in exactly one.
    pub fn has(self, e: &Entry) -> bool {
        self == match (e.is_video(), e.is_book()) {
            (true, _) => Mode::Video,
            (_, true) => Mode::Books,
            _ => Mode::Music,
        }
    }

    /// The field that orders the files of an album, book or season.
    pub fn number(self) -> Field {
        if self == Mode::Video { Field::SeriesPart } else { Field::Track }
    }

    fn fields(self) -> &'static [Field] {
        if self == Mode::Video { &video::FIELDS } else { &Field::ALL }
    }

    pub fn label(self, f: Field) -> &'static str {
        match (self, f) {
            (Mode::Books, Field::Album) => "Book title",
            (Mode::Books, Field::Artists) => "Author",
            (Mode::Books, Field::Title) => "Chapter title",
            (Mode::Books, Field::Track) => "Chapter #",
            (Mode::Books, Field::TrackTotal) => "Chapter total",
            (Mode::Video, Field::Series) => "Show",
            (Mode::Video, Field::Disc) => "Season",
            (Mode::Video, Field::SeriesPart) => "Episode",
            (Mode::Video, Field::OriginalDate) => "Date",
            (Mode::Video, Field::Conductor) => "Director",
            (Mode::Video, Field::Narrator) => "Cast",
            (Mode::Video, Field::Publisher) => "Studio",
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
            Mode::Video => {
                &[Title, Series, Disc, SeriesPart, Year, OriginalDate, Genres, Conductor, Narrator, Description]
            }
        }
    }

    /// The fields behind "More fields".
    pub fn more(self) -> impl Iterator<Item = Field> {
        self.fields().iter().copied().filter(move |f| !self.main().contains(f))
    }

    pub fn columns(self) -> &'static [(Field, f32)] {
        use Field::*;
        match self {
            Mode::Music => {
                &[(Track, 1.2), (Title, 6.0), (Artists, 5.0), (Album, 5.0), (Composers, 4.0), (Genres, 3.0), (Year, 2.0)]
            }
            Mode::Books => {
                &[(Track, 1.2), (Title, 6.0), (Album, 5.0), (Artists, 4.0), (Narrator, 4.0), (Series, 4.0), (Year, 2.0)]
            }
            Mode::Video => &[(Title, 5.4), (Series, 3.5), (Disc, 2.1), (SeriesPart, 2.2), (Year, 1.7), (Genres, 2.6), (Conductor, 2.6)],
        }
    }

    /// Every field, the most useful first.
    pub fn filters(self) -> Vec<FieldChoice> {
        use Field::*;
        let first: &[Field] = match self {
            Mode::Music => &[Composers, Artists, AlbumArtists, Album, Genres, Year],
            Mode::Books => &[Album, Artists, Narrator, Series, Genres, Year],
            Mode::Video => &[Series, Genres, Year, Conductor, Narrator, Artists],
        };
        let rest = self.fields().iter().copied().filter(|f| !first.contains(f));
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
