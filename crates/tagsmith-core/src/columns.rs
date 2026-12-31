//! The columns of the file list where there is room for a table.

use halo_tags::Field;

use crate::folder::Entry;
use crate::mode::Mode;
use crate::names;
use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    FileName,
    Of(Field),
}

/// The columns of the file list, with their relative widths.
pub fn columns(mode: Mode) -> &'static [(Column, f32)] {
    use Column::*;
    use Field::*;
    match mode {
        Mode::Music => {
            &[(Of(Track), 1.2), (Of(Title), 6.0), (Of(Artists), 5.0), (Of(Album), 5.0), (Of(Composers), 4.0), (Of(Genres), 3.0), (Of(Year), 2.0)]
        }
        Mode::Books => {
            &[(Of(Track), 1.2), (Of(Title), 6.0), (Of(Album), 5.0), (Of(Artists), 4.0), (Of(Narrator), 4.0), (Of(Series), 4.0), (Of(Year), 2.0)]
        }
        // Videos go by their file names: the title inside is often another.
        Mode::Video => {
            &[
                (FileName, 9.0),
                (Of(Title), 2.6),
                (Of(Series), 2.4),
                (Of(Disc), 2.4),
                (Of(SeriesPart), 2.6),
                (Of(Year), 1.8),
                (Of(Genres), 2.1),
                (Of(Conductor), 2.3),
            ]
        }
    }
}

impl Column {
    pub fn label(self, mode: Mode) -> &'static str {
        match self {
            Column::FileName => "File name",
            Column::Of(Field::Track) => "#",
            Column::Of(f) => mode.label(f),
        }
    }

    pub fn text(self, e: &Entry) -> String {
        match self {
            Column::FileName => e.file_name(),
            Column::Of(f) => names::to_text(&e.tags.get(f)),
        }
    }
}

/// Relative widths: the user's, else as above.
pub fn widths(settings: &Settings, mode: Mode) -> Vec<f32> {
    let columns = columns(mode);
    let saved = match mode {
        Mode::Music => &settings.music_columns,
        Mode::Books => &settings.book_columns,
        Mode::Video => &settings.video_columns,
    };
    let usable = saved.len() == columns.len() && saved.iter().all(|w| w.is_finite() && *w > 0.0);
    if usable { saved.clone() } else { columns.iter().map(|(_, w)| *w).collect() }
}
