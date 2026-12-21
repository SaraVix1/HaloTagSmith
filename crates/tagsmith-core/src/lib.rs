//! Halo Tagsmith without the window: load one folder, group and filter its
//! files by any field, change many files at once, undo, and watch the folder.
//!
//! The files are the only store: every change is written into their tags and
//! read back from them.

mod dates;
pub mod edit;
pub mod folder;
pub mod names;
pub mod rename;
pub mod video;
pub mod watch;

pub use halo_tags::{Field, Kind, Tags, Value};
