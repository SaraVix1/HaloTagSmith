//! Halo Tagsmith without the window: load one folder, group and filter its
//! files by any field, change many files at once, undo, and watch the folder.
//!
//! An app on top of this only draws, passes on what the user does, runs the
//! slow calls (scan, apply, search, cover) in the background, plays sound and
//! says where its files may live. Nothing here may depend on a UI library.
//!
//! - [`editor`]: the open folder on screen: filters, selection, typed edits,
//!   what Save writes, undo. Start here.
//! - [`folder`], [`edit`], [`rename`], `watch`: the user's files.
//! - [`storage`]: how those are reached, where a path isn't enough (Android).
//! - [`video`]: tags of video files.
//! - [`online`]: covers and posters; [`crop`]: the part of one to keep.
//! - [`known`]: the names seen so far, for typing; [`suggest`]: tags that look
//!   wrong.
//! - [`update`]: newer versions of the app itself.
//! - [`mode`], [`names`], [`settings`]: shared pieces.
//!
//! The files are the only store: every change is written into their tags and
//! read back from them. (Only the names memory is kept apart, by the app.)

mod aac;
pub mod columns;
pub mod crop;
mod dates;
pub mod edit;
pub mod editor;
pub mod episode;
pub mod folder;
mod glance;
pub mod known;
pub mod mode;
pub mod mend;
pub mod names;
pub mod online;
pub mod rename;
pub mod settings;
pub mod storage;
pub mod suggest;
mod trouble;
pub mod update;
pub mod video;
#[cfg(feature = "desktop")]
pub mod watch;

pub use halo_tags::{Field, Kind, Tags, Value};
