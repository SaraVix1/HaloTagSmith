//! What only the window needs to know about the fields: list columns and the
//! entries of the "Filter by" menu.

use std::fmt;

use tagsmith_core::mode::Mode;
use tagsmith_core::Field;

/// The columns of the file list, with their relative widths.
pub fn columns(mode: Mode) -> &'static [(Field, f32)] {
    use Field::*;
    match mode {
        Mode::Music => {
            &[(Track, 1.2), (Title, 6.0), (Artists, 5.0), (Album, 5.0), (Composers, 4.0), (Genres, 3.0), (Year, 2.0)]
        }
        Mode::Books => {
            &[(Track, 1.2), (Title, 6.0), (Album, 5.0), (Artists, 4.0), (Narrator, 4.0), (Series, 4.0), (Year, 2.0)]
        }
        Mode::Video => &[(Title, 5.4), (Series, 3.5), (Disc, 2.1), (SeriesPart, 2.2), (Year, 1.7), (Genres, 2.6), (Conductor, 2.6)],
    }
}

pub fn filters(mode: Mode) -> Vec<FieldChoice> {
    mode.filters().into_iter().map(|field| FieldChoice { field, mode }).collect()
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
