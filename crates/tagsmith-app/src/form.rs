//! What only the window needs to know about the fields: the entries
//! of the "Filter by" menu.

use std::fmt;

use tagsmith_core::mode::Mode;
use tagsmith_core::Field;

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
