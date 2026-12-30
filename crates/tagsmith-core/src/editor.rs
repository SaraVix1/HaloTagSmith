//! One open folder as the user works on it, for any kind of screen: which
//! files are shown and selected, what is typed for them, what Save writes, and
//! undo. It never touches a file itself: [`Editor::changes`] goes to
//! [`edit::apply`], and its outcome to [`Editor::saved`].

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use halo_tags::{Field, Value};

use crate::edit::{Change, Outcome, FRONT_COVER};
use crate::episode::{self, Fill, Planned, Titles};
use crate::folder::{self, Entry, FieldOrder, Filters};
use crate::mode::{shared, Mode, Shared};
use crate::known::{Known, PEOPLE};
use crate::online;
use crate::rename::{self, Renaming};
use crate::suggest::{self, Suggestion};
use crate::video::{Numbers, Track, TrackKind};
use crate::names;

/// Undo steps kept.
const UNDO: usize = 30;
/// Titles and numbers can be edited per file for up to this many files.
pub const MAX_ROWS: usize = 200;
/// Files looked at for suggestions.
const MOST_SUGGESTED: usize = 500;

/// What a finished write was.
#[derive(Debug, Clone)]
pub enum Written {
    Edit(String),
    /// With what it was to restore, to keep the files that failed.
    Undo(String, Vec<Change>),
}

/// What to tell after a write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub note: String,
    /// Something failed: the edits are still there to try again.
    pub again: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverEdit {
    /// A picture stored by [`crate::edit::stage_cover`].
    Set(PathBuf),
    Remove,
}

/// "1 file", "2 files"
pub fn count(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

#[derive(Debug, Clone)]
pub struct Editor {
    pub entries: Vec<Entry>,
    pub mode: Mode,
    /// The folder and its real path, where files are reached under a made-up
    /// one: folders have names of shows.
    pub called: Option<(PathBuf, PathBuf)>,
    /// Opened as audiobooks, but no file is marked as one: all audio is.
    all_books: bool,

    // Names of one field.
    pub filter_field: Field,
    pub filters: Filters,
    pub name_search: String,
    /// All names of `filter_field`, with counts; `names_shown` = those matching
    /// the search.
    names: Vec<(String, usize)>,
    pub names_shown: Vec<(String, usize)>,
    name_anchor: Option<String>,
    pub rename_to: String,
    rename_typed: bool,
    /// Files a rename would change.
    pub rename_count: usize,

    // Files (indices into `entries`).
    pub query: String,
    pub sort: Option<(Field, bool)>,
    pub shown: Vec<usize>,
    pub selected: BTreeSet<PathBuf>,
    anchor: Option<PathBuf>,

    // The form for the selected files.
    pub form: Vec<(Field, Shared)>,
    pub edits: BTreeMap<FieldOrder, String>,
    pub row_edits: BTreeMap<(PathBuf, FieldOrder), String>,
    pub cover_edit: Option<CoverEdit>,
    pub whole_album: bool,
    /// New names of video tracks, by track number.
    pub track_edits: BTreeMap<u64, String>,
    /// New name of the one selected file, without extension.
    pub file_edit: Option<String>,
    /// The old title in the other track names changes with the title.
    pub tracks_follow: bool,
    /// The title goes into track names without it too.
    tracks_titled: bool,
    /// A saved file's other name fields are written in the names style too.
    pub tidy_names: bool,

    pub undo: Vec<(String, Vec<Change>)>,
}

impl Default for Editor {
    fn default() -> Editor {
        Editor {
            entries: Vec::new(),
            mode: Mode::Music,
            called: None,
            all_books: false,
            filter_field: Mode::Music.filters()[0],
            filters: Filters::new(),
            name_search: String::new(),
            names: Vec::new(),
            names_shown: Vec::new(),
            name_anchor: None,
            rename_to: String::new(),
            rename_typed: false,
            rename_count: 0,
            query: String::new(),
            sort: None,
            shown: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            form: Vec::new(),
            edits: BTreeMap::new(),
            row_edits: BTreeMap::new(),
            cover_edit: None,
            whole_album: false,
            track_edits: BTreeMap::new(),
            file_edit: None,
            tracks_follow: true,
            tracks_titled: false,
            tidy_names: true,
            undo: Vec::new(),
        }
    }
}

/// What `t`, called `name`, may be called in a video titled `title`.
fn track_name(t: &Track, title: &str, name: &str) -> Option<(String, suggest::Why)> {
    match t.kind {
        TrackKind::Video => suggest::video_name(title, name),
        _ => suggest::track_name(title, &t.language, name),
    }
}

impl Editor {
    pub fn dirty(&self) -> bool {
        !self.edits.is_empty() || !self.row_edits.is_empty() || self.cover_edit.is_some() || !self.track_edits.is_empty() || self.file_edit.is_some()
            || self.tracks_titled && self.tracks_follow && self.following() > 0
    }

    pub fn chosen(&self) -> Option<&BTreeSet<String>> {
        self.filters.get(&FieldOrder(self.filter_field)).filter(|c| !c.is_empty())
    }

    /// The selected files, in table order.
    pub fn targets(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().map(|i| &self.entries[*i]).filter(|e| self.selected.contains(&e.path))
    }

    /// The folder's files of this type.
    pub fn of_type(&self, m: Mode) -> impl Iterator<Item = &Entry> + Clone {
        self.entries.iter().filter(move |e| self.is_in(m, e))
    }

    pub fn count_of(&self, m: Mode) -> usize {
        self.entries.iter().filter(|e| self.is_in(m, e)).count()
    }

    pub fn set_mode(&mut self, m: Mode) {
        self.mode = m;
        self.filter_field = m.filters()[0];
        self.filters.clear();
        self.name_search.clear();
        self.name_anchor = None;
        self.rename_typed = false;
        self.sort = None;
        self.selected.clear();
    }

    /// What a scan found. `opened`: the first of this folder, with the type
    /// chosen for it; `Some(None)` = the one most of the files are. Says
    /// something the user should know.
    pub fn load(&mut self, entries: Vec<Entry>, opened: Option<Option<Mode>>) -> Option<&'static str> {
        self.entries = entries;
        match opened? {
            None => {
                // (The last of equals wins: Music.)
                let most = Mode::ALL.into_iter().rev().max_by_key(|m| self.count_of(*m));
                self.set_mode(most.unwrap_or(Mode::Music));
            }
            Some(Mode::Books) if self.count_of(Mode::Books) == 0 && self.count_of(Mode::Music) > 0 => {
                self.all_books = true;
                return Some("No file here is marked as an audiobook, so all are shown as one. Give them the genre Audiobook for Halo to know too.");
            }
            Some(_) => {}
        }
        None
    }

    // ── Names ─────────────────────────────────────────────────────────────────

    pub fn filter_by(&mut self, f: Field) {
        self.filter_field = f;
        self.name_search.clear();
        self.name_anchor = None;
        self.rename_typed = false;
        self.refresh_names();
    }

    pub fn find_name(&mut self, s: String) {
        self.name_search = s;
        self.search_names();
    }

    /// Tick or untick a name; `range` = all from the last one to it.
    /// (Followed by `refresh`, like all that change the filters.)
    pub fn tick(&mut self, name: String, range: bool) {
        let range = range.then(|| self.name_range(&name)).flatten();
        let chosen = self.filters.entry(FieldOrder(self.filter_field)).or_default();
        match range {
            Some(r) => chosen.extend(r),
            None => {
                if !chosen.remove(&name) {
                    chosen.insert(name.clone());
                }
            }
        }
        self.name_anchor = Some(name);
        self.rename_typed = false;
    }

    /// Tick other spellings of the ticked names too; were there any?
    pub fn tick_similar(&mut self) -> bool {
        let Some(chosen) = self.chosen().cloned() else { return false };
        let names = self.names.iter().map(|(n, _)| n);
        let more: Vec<String> =
            names.filter(|n| !chosen.contains(*n) && chosen.iter().any(|c| names::alike(c, n))).cloned().collect();
        let any = !more.is_empty();
        self.filters.entry(FieldOrder(self.filter_field)).or_default().extend(more);
        self.rename_typed = false;
        any
    }

    pub fn drop_filter(&mut self, f: Field) {
        self.filters.remove(&FieldOrder(f));
        self.rename_typed = false;
    }

    pub fn type_rename(&mut self, to: String) {
        self.rename_to = to;
        self.rename_typed = true;
        self.rename_count = self.rename_changes().len();
    }

    // ── Files ─────────────────────────────────────────────────────────────────

    /// Up, down, then not sorted.
    pub fn sort_by(&mut self, f: Field) {
        self.sort = match self.sort {
            Some((s, false)) if s == f => Some((f, true)),
            Some((s, true)) if s == f => None,
            _ => Some((f, false)),
        };
        self.refresh_files();
    }

    /// By folder and file name, as the files were found.
    pub fn sort_by_name(&mut self) {
        self.sort = None;
        self.refresh_files();
    }

    /// Select the file in this row; `add` to the others, or the `range` from
    /// the last one.
    pub fn select(&mut self, row: usize, add: bool, range: bool) {
        let Some(path) = self.shown.get(row).map(|e| self.entries[*e].path.clone()) else { return };
        let at = |p: &PathBuf| self.shown.iter().position(|e| self.entries[*e].path == *p);
        let from = self.anchor.as_ref().filter(|_| range).and_then(at);
        if let Some(from) = from {
            let range = &self.shown[from.min(row)..=from.max(row)];
            let range: Vec<PathBuf> = range.iter().map(|e| self.entries[*e].path.clone()).collect();
            if !add {
                self.selected.clear();
            }
            self.selected.extend(range);
        } else {
            if add {
                if !self.selected.remove(&path) {
                    self.selected.insert(path.clone());
                }
            } else {
                self.selected = BTreeSet::from([path.clone()]);
            }
            self.anchor = Some(path);
        }
        self.refresh_form();
    }

    /// What `path` has that other files may share: each name of a list on its
    /// own, the most useful fields first.
    pub fn values_of(&self, path: &std::path::Path) -> Vec<(Field, String)> {
        let Some(e) = self.entries.iter().find(|e| e.path == path) else { return Vec::new() };
        let skip = [Field::Cover, Field::Description];
        let mut out = Vec::new();
        // Album, artist, album artist, composer, then the rest.
        let first = [Field::Album, Field::Artists, Field::AlbumArtists, Field::Composers];
        let all = self.mode.filters();
        let rest = all.iter().copied().filter(|f| !first.contains(f));
        for f in first.into_iter().filter(|f| all.contains(f)).chain(rest).filter(|f| !skip.contains(f)) {
            out.extend(names::of(&e.tags, f).into_iter().filter(|n| !n.trim().is_empty()).map(|n| (f, n)));
        }
        out
    }

    /// Show the files with `value` in `f`, as if ticked in the filter list:
    /// filter by `f`, with `value` ticked. `add` keeps what is ticked there
    /// already; else the other filters and the search go. (Followed by
    /// `refresh` and `select_all`.)
    pub fn show_same(&mut self, f: Field, value: &str, add: bool) {
        match add {
            true => self.filters.retain(|of, _| of.0 == f),
            false => {
                self.filters.clear();
                self.query.clear();
            }
        }
        self.filter_by(f);
        self.filters.entry(FieldOrder(f)).or_default().insert(value.to_string());
        self.name_anchor = Some(value.to_string());
    }

    /// Only `path`.
    pub fn select_path(&mut self, path: PathBuf) {
        self.selected = BTreeSet::from([path.clone()]);
        self.anchor = Some(path);
        self.refresh_form();
    }

    pub fn select_all(&mut self) {
        self.selected = self.shown.iter().map(|i| self.entries[*i].path.clone()).collect();
        self.refresh_form();
    }

    // ── Typing ────────────────────────────────────────────────────────────────

    pub fn edit(&mut self, f: Field, text: String) {
        self.drop_rows(f);
        let unchanged = match self.shared(f) {
            Shared::Same(s) => s == text,
            // Emptied again after typing: leave the files' own values.
            // Clearing them all is its own button.
            Shared::Mixed => text.is_empty(),
        };
        match unchanged {
            true => self.edits.remove(&FieldOrder(f)),
            false => self.edits.insert(FieldOrder(f), text),
        };
    }

    /// What suggestions put into single files gives way to what is typed for
    /// all of them.
    fn drop_rows(&mut self, f: Field) {
        if !self.per_file(f) {
            self.row_edits.retain(|(_, of), _| of.0 != f);
        }
    }

    /// With several files, title and number are set for each.
    fn per_file(&self, f: Field) -> bool {
        self.selected.len() > 1 && (f == Field::Title || f == self.mode.number())
    }

    /// Is this field edited, in all the files or some?
    pub fn is_edited(&self, f: Field) -> bool {
        self.edits.contains_key(&FieldOrder(f)) || self.row_edits.keys().any(|(_, of)| of.0 == f)
    }

    // ── Suggestions ───────────────────────────────────────────────────────────

    /// Tags of the selected files that look wrong.
    pub fn suggestions(&self, known: &Known) -> Vec<Suggestion> {
        suggest::find(self.mode, self.targets().take(MOST_SUGGESTED), self.entries.iter().filter(|e| self.in_mode(e)), known)
    }

    /// Track names of the selected videos without their title in them (the
    /// picture's: with a site in it), as they stand in the form, so a new title counts. Only when the
    /// name would be the same in all of them, as a track has one box.
    pub fn track_suggestions(&self, known: &Known) -> Vec<Suggestion> {
        let Some(list) = self.tracks().filter(|_| self.mode == Mode::Video) else { return Vec::new() };
        let files: Vec<&Entry> = self.targets().take(MOST_SUGGESTED).collect();
        let (mut numbers, mut out) = (Numbers::default(), Vec::new());
        for (t, _) in list {
            let label = numbers.label(t.kind);
            if self.track_edits.contains_key(&t.id) {
                continue;
            }
            let one = |e: &Entry| {
                let t = e.tracks.iter().find(|o| o.id == t.id)?;
                let name = self.tracks_follow.then(|| self.followed(e, t)).flatten().unwrap_or_else(|| t.name.clone());
                let (to, why) = track_name(t, &self.title_of(e)?, &name)?;
                Some((name, to, why))
            };
            let mut all = files.iter().map(|e| one(e));
            let Some(Some((from, to, why))) = all.next() else { continue };
            if all.all(|o| o.as_ref().is_some_and(|(f, t, _)| *f == from && *t == to)) && !known.is_kept(self.mode, Field::Title, &from, &to) {
                let files = files.iter().map(|e| e.path.clone()).collect();
                out.push(Suggestion { field: Field::Title, track: Some((t.id, label)), from, to, why, files });
            }
        }
        out
    }

    /// The title of `e` as it stands in the form.
    fn title_of(&self, e: &Entry) -> Option<String> {
        let row = self.row_edits.get(&(e.path.clone(), FieldOrder(Field::Title)));
        row.or_else(|| self.edits.get(&FieldOrder(Field::Title))).or(e.tags.title.as_ref()).cloned()
    }

    /// Put a suggestion into the form; Save writes it.
    pub fn accept(&mut self, s: &Suggestion) {
        if let Some((id, _)) = &s.track {
            return self.edit_track(*id, s.to.clone());
        }
        if !self.per_file(s.field) && self.targets().count() == s.files.len() {
            return self.edit(s.field, s.to.clone());
        }
        for path in &s.files {
            self.edit_row(path.clone(), s.field, s.to.clone());
        }
    }

    /// The files of the folder with names the user has picked another spelling
    /// for, with that one.
    pub fn respelled(&self, known: &Known) -> Vec<Change> {
        let files = self.entries.iter().filter(|e| self.in_mode(e) && e.error.is_none());
        let of = |e: &Entry| {
            let f = self.mode.filters().into_iter().filter(|f| PEOPLE.contains(f));
            let fields: Vec<_> = f.filter_map(|f| Some((f, suggest::spelled(f, &e.tags.get(f), known)?))).collect();
            (!fields.is_empty()).then(|| Change { path: e.path.clone(), fields, ..Default::default() })
        };
        files.filter_map(of).collect()
    }

    pub fn clear_field(&mut self, f: Field) {
        self.drop_rows(f);
        if self.shared(f) != Shared::Same(String::new()) {
            self.edits.insert(FieldOrder(f), String::new());
        }
    }

    pub fn revert_field(&mut self, f: Field) {
        self.tracks_titled &= f != Field::Title;
        self.edits.remove(&FieldOrder(f));
        self.drop_rows(f);
    }

    /// Number the selected files in the order they are shown.
    pub fn number_rows(&mut self) {
        let paths: Vec<PathBuf> = self.targets().take(MAX_ROWS).map(|e| e.path.clone()).collect();
        for (i, p) in paths.into_iter().enumerate() {
            self.edit_row(p, self.mode.number(), (i + 1).to_string());
        }
    }

    /// Did suggestions or the files' names give the selected files different
    /// values?
    pub fn rows_differ(&self, f: Field) -> bool {
        self.selected.len() > 1 && !self.edits.contains_key(&FieldOrder(f)) && self.is_edited(f)
    }

    fn real(&self, e: &Entry) -> PathBuf {
        let below = self.called.as_ref().and_then(|(under, real)| Some(real.join(e.path.strip_prefix(under).ok()?)));
        below.unwrap_or_else(|| e.path.clone())
    }

    /// The button that offers what the names of the selected videos say; `None`
    /// when that is in the form already, or nothing.
    pub fn suggested(&self) -> Option<String> {
        if self.mode != Mode::Video {
            return None;
        }
        let n = self.selected.len();
        if n > 1 {
            let any = self.targets().any(|e| episode::read(&self.real(e)).is_some() || episode::film(&self.real(e)).is_some());
            return any.then(|| format!("Suggest titles for {n} videos"));
        }
        let p = self.plan_episodes(Fill::default()).pop().filter(|p| !p.same)?;
        Some(format!("Suggested: {}", if p.year.is_empty() { p.title } else { format!("{} · {}", p.title, p.year) }))
    }

    /// Title, show, season, episode and year of the selected videos, from the
    /// names of the files and their folders. A show or season typed in the
    /// form stays.
    pub fn plan_episodes(&self, fill: Fill) -> Vec<Planned> {
        if self.mode != Mode::Video {
            return Vec::new();
        }
        self.targets().filter_map(|e| self.plan(e, fill)).collect()
    }

    fn plan(&self, e: &Entry, fill: Fill) -> Option<Planned> {
        let old_title = self.now(e, Field::Title);
        let old = [Field::Series, Field::Disc, Field::SeriesPart].map(|f| self.now(e, f));
        let mut p = match episode::read(&self.real(e)) {
            Some(found) => {
                let show = match found.show {
                    // (A tag that only differs in dots and capitals stays.)
                    Some(s) if !self.is_edited(Field::Series) && names::key(&s) != names::key(&old[0]) => s,
                    _ => old[0].clone(),
                };
                let season = match found.season {
                    Some(s) if !self.is_edited(Field::Disc) => s.to_string(),
                    _ => old[1].clone(),
                };
                let title = match (fill.titles, found.name) {
                    (Titles::Keep, _) => old_title.clone(),
                    (Titles::Name, Some(name)) => name,
                    _ => episode::title(&show, &season, found.episode),
                };
                Planned { show, season, episode: found.episode.to_string(), title, ..Default::default() }
            }
            None => {
                let (title, year) = episode::film(&self.real(e))?;
                let old_year = self.now(e, Field::Year);
                // The year in the tag may be the better one.
                let year = Some(old_year.clone()).filter(|y| !y.is_empty()).or(year).unwrap_or_default();
                let title = if fill.titles == Titles::Keep { old_title.clone() } else { title };
                Planned { film: true, title, year, old_year, ..Default::default() }
            }
        };
        if fill.tracks && fill.titles != Titles::Keep {
            let named = |t: &Track| self.titled(e, t, &p.title).filter(|n| *n != t.name);
            p.tracks = e.tracks.iter().filter(|t| !self.track_edits.contains_key(&t.id)).filter_map(named).collect();
        }
        p.same = p.title == old_title && p.year == p.old_year && p.tracks.is_empty() && (p.film || [&p.show, &p.season, &p.episode] == old.each_ref());
        Some(Planned { path: e.path.clone(), old_title, ..p })
    }

    /// The titles to choose from, and what to call them.
    pub fn episode_titles(&self) -> Vec<(Titles, &'static str)> {
        let found: Vec<_> = self.targets().map(|e| episode::read(&self.real(e))).collect();
        let any = found.iter().any(Option::is_some);
        let named = found.iter().flatten().any(|e| e.name.is_some());
        let first = if any { "Show and episode" } else { "From the file name" };
        let all = [(Titles::Show, first), (Titles::Name, "Episode name"), (Titles::Keep, "Keep titles")];
        all.into_iter().filter(|(t, _)| named || *t != Titles::Name).collect()
    }

    /// Put that into the form.
    pub fn use_episodes(&mut self, fill: Fill) {
        let plan = self.plan_episodes(fill);
        let all = |film: bool, of: fn(&Planned) -> &String| {
            let rows = plan.iter().filter(|p| p.film == film).map(|p| (p.path.clone(), of(p).clone()));
            rows.filter(|(_, t)| !t.is_empty()).collect::<Vec<_>>()
        };
        let mut to = vec![(Field::SeriesPart, all(false, |p| &p.episode)), (Field::Year, all(true, |p| &p.year))];
        // What is typed is in the form already.
        for (f, l) in [(Field::Series, all(false, |p| &p.show)), (Field::Disc, all(false, |p| &p.season))] {
            if !self.is_edited(f) {
                to.push((f, l));
            }
        }
        if fill.titles != Titles::Keep {
            to.push((Field::Title, plan.iter().filter(|p| !p.title.is_empty()).map(|p| (p.path.clone(), p.title.clone())).collect()));
        }
        for (f, l) in to {
            self.edit_each(f, l);
        }
        self.tracks_titled = fill.tracks && fill.titles != Titles::Keep;
        self.tracks_follow |= self.tracks_titled;
    }

    // ── IMDb numbers ──────────────────────────────────────────────────────────

    /// The selected film's file name with its IMDb number in it, as Jellyfin
    /// reads it: "Nayakan [imdbid-tt0093603]". (It doesn't read tags for that.)
    /// `None` for several files, and for episodes: there it belongs in the
    /// name of the series' folder.
    fn name_with_imdb(&self, id: &str) -> Option<String> {
        let e = self.one().filter(|_| self.mode == Mode::Video)?;
        if episode::read(&self.real(e)).is_some() || !self.now(e, Field::SeriesPart).trim().is_empty() {
            return None;
        }
        let name = self.file_edit.clone().or_else(|| self.file_stem())?;
        Some(online::with_imdb(&name, id))
    }

    /// Will keeping the number change the file name as well?
    pub fn imdb_renames(&self, id: &str, in_name: bool) -> bool {
        in_name && self.name_with_imdb(id).is_some()
    }

    /// Note the IMDb number in the comments of the selected videos; with
    /// `in_name` in a film's file name too.
    pub fn keep_imdb(&mut self, id: &str, in_name: bool) {
        if self.mode != Mode::Video {
            return;
        }
        let all = self.targets().map(|e| (e.path.clone(), online::comment_with_imdb(&self.now(e, Field::Comment), id))).collect();
        self.edit_each(Field::Comment, all);
        if let Some(name) = self.name_with_imdb(id).filter(|_| in_name) {
            self.edit_file_name(name);
        }
    }

    /// Is it there already?
    pub fn imdb_kept(&self, id: &str, in_name: bool) -> bool {
        let noted = |e: &Entry| online::imdb_in_comment(&self.now(e, Field::Comment)).as_deref() == Some(id);
        let named = !in_name || self.name_with_imdb(id).is_none_or(|n| Some(n) == self.file_edit.clone().or_else(|| self.file_stem()));
        named && self.targets().all(noted)
    }

    /// A field of `e` as it stands in the form.
    fn now(&self, e: &Entry, f: Field) -> String {
        let row = self.row_edits.get(&(e.path.clone(), FieldOrder(f)));
        row.or_else(|| self.edits.get(&FieldOrder(f))).cloned().unwrap_or_else(|| names::to_text(&e.tags.get(f)))
    }

    /// Set a field in single files; as if typed when that is all of them.
    fn edit_each(&mut self, f: Field, all: Vec<(PathBuf, String)>) {
        let Some((_, first)) = all.first().cloned() else { return };
        if !self.per_file(f) && all.len() == self.targets().count() && all.iter().all(|(_, t)| *t == first) {
            return self.edit(f, first);
        }
        // Typed for all of them: it stays in the others.
        if let Some(typed) = self.edits.remove(&FieldOrder(f)) {
            let others: Vec<PathBuf> = self.targets().map(|e| e.path.clone()).filter(|p| all.iter().all(|(of, _)| of != p)).collect();
            for p in others {
                self.edit_row(p, f, typed.clone());
            }
        }
        for (path, text) in all {
            self.edit_row(path, f, text);
        }
    }

    pub fn edit_track(&mut self, id: u64, name: String) {
        let old = self.tracks().and_then(|t| t.into_iter().find(|(t, _)| t.id == id)).and_then(|(_, n)| n);
        // As with fields: typing the old name back, or emptying
        // differing ones, is no edit.
        // Typed back though the title changed: the name must stay.
        let follows = self.targets().any(|e| e.tracks.iter().any(|t| t.id == id && self.followed(e, t).is_some()));
        match !follows && old.unwrap_or_default() == name {
            true => self.track_edits.remove(&id),
            false => self.track_edits.insert(id, name),
        };
    }

    pub fn edit_file_name(&mut self, name: String) {
        self.file_edit = Some(name).filter(|n| self.file_stem().is_some_and(|old| old != *n));
    }

    // ── Saving ────────────────────────────────────────────────────────────────

    /// The selected files (all shown when none is) for renaming by a pattern.
    pub fn renaming(&self) -> Option<Renaming> {
        let files: Vec<&Entry> = match self.selected.is_empty() {
            true => self.shown.iter().map(|i| &self.entries[*i]).collect(),
            false => self.targets().collect(),
        };
        Renaming::new(&files)
    }

    /// `written` was carried out. Keeps its undo, follows renamed files, and
    /// drops the typed edits unless something failed. A new scan has to follow.
    pub fn saved(&mut self, written: Written, outcome: &Outcome) -> Done {
        let done = outcome.undo.len();
        let mut renamed = 0;
        for c in &outcome.undo {
            let Some(old) = &c.rename else { continue };
            renamed += 1;
            if self.selected.remove(old) {
                self.selected.insert(c.path.clone());
            }
        }
        let failed: HashSet<&PathBuf> = outcome.failed.iter().map(|(p, _)| p).collect();
        self.rename_typed = false;
        match written {
            Written::Edit(what) => {
                if done > 0 {
                    self.undo.push((what, outcome.undo.clone()));
                    if self.undo.len() > UNDO {
                        self.undo.remove(0);
                    }
                }
                // The edits stay when something failed, to try again.
                if failed.is_empty() {
                    self.discard();
                }
                let did = if renamed > 0 { "Renamed" } else { "Saved" };
                Done { note: format!("{did} {}.", count(done)), again: !failed.is_empty() }
            }
            Written::Undo(what, mut changes) => {
                changes.retain(|c| failed.contains(&c.path));
                if !changes.is_empty() {
                    self.undo.push((what, changes));
                }
                Done { note: format!("Restored {}.", count(done)), again: false }
            }
        }
    }

    fn refresh_form(&mut self) {
        self.form = Field::ALL.into_iter().map(|f| (f, shared(self.targets(), f))).collect();
    }

    // ── What is shown and written ─────────────────────────────────────────────

    /// What Save writes.
    pub fn changes(&self) -> Result<Vec<Change>, String> {
        let mut common = Vec::new();
        for (f, text) in &self.edits {
            common.push((f.0, names::from_text(f.0, text)?));
        }
        let mut out: Vec<Change> = Vec::new();
        for e in self.targets() {
            let mut fields = common.clone();
            for ((path, FieldOrder(f)), text) in &self.row_edits {
                if *path == e.path {
                    let f = *f;
                    fields.retain(|(of, _)| *of != f);
                    fields.push((f, names::from_text(f, text)?));
                }
            }
            let named = |t: &Track| match self.track_edits.get(&t.id) {
                Some(n) => Some((t.id, n.trim().to_string())),
                None if self.tracks_follow => self.followed(e, t).map(|n| (t.id, n)),
                None => None,
            };
            let tracks: Vec<_> = e.tracks.iter().filter_map(named).filter(|(id, n)| !e.tracks.iter().any(|t| t.id == *id && t.name == *n)).collect();
            let rename = match &self.file_edit {
                Some(name) if self.selected.len() == 1 => Some(rename::to(&e.path, name)?),
                _ => None,
            };
            // A file being saved gets its other names written the same way too.
            if self.tidy_names && !fields.is_empty() && self.mode != Mode::Video {
                for f in Field::ALL.into_iter().filter(|f| f.kind() == halo_tags::Kind::List) {
                    if let Value::List(l) = e.tags.get(f) {
                        let tidy = names::tidy(&l);
                        if tidy != l && !fields.iter().any(|(of, _)| *of == f) {
                            fields.push((f, Value::List(tidy)));
                        }
                    }
                }
            }
            out.push(Change { path: e.path.clone(), fields, tracks, rename });
        }
        if let Some(c) = &self.cover_edit {
            let pictures = match c {
                CoverEdit::Set(file) => vec![(file.to_string_lossy().into_owned(), FRONT_COVER)],
                CoverEdit::Remove => Vec::new(),
            };
            for c in &mut out {
                c.fields.push((Field::Cover, Value::Pictures(pictures.clone())));
            }
            for path in self.album_mates() {
                out.push(Change { path, fields: vec![(Field::Cover, Value::Pictures(pictures.clone()))], ..Default::default() });
            }
        }
        out.retain(|c| !c.fields.is_empty() || !c.tracks.is_empty() || c.rename.is_some());
        Ok(out)
    }

    /// The other files of the selected files' albums, when the cover is for the
    /// whole album.
    pub fn album_mates(&self) -> Vec<PathBuf> {
        if !self.whole_album || self.mode == Mode::Video {
            return Vec::new();
        }
        let albums: HashSet<_> = self.targets().filter_map(Entry::album_key).collect();
        let mates = self.entries.iter().filter(|e| {
            !self.selected.contains(&e.path) && e.error.is_none() && e.album_key().is_some_and(|k| albums.contains(&k))
        });
        mates.map(|e| e.path.clone()).collect()
    }

    /// What renaming the ticked names to `rename_to` writes.
    pub fn rename_changes(&self) -> Vec<Change> {
        let Some(chosen) = self.chosen() else { return Vec::new() };
        let f = self.filter_field;
        let files = self.shown.iter().map(|i| &self.entries[*i]);
        files
            .filter_map(|e| {
                let v = names::rename(&e.tags, f, chosen, &self.rename_to)?;
                Some(Change { path: e.path.clone(), fields: vec![(f, v)], ..Default::default() })
            })
            .collect()
    }

    /// Drop everything typed.
    pub fn discard(&mut self) {
        self.edits.clear();
        self.row_edits.clear();
        self.cover_edit = None;
        self.track_edits.clear();
        self.file_edit = None;
        self.tracks_follow = true;
        self.tracks_titled = false;
    }

    /// A field of one of several selected files.
    pub fn edit_row(&mut self, path: PathBuf, f: Field, text: String) {
        let Some(e) = self.entries.iter().find(|e| e.path == path) else { return };
        let same = names::to_text(&e.tags.get(f)) == text;
        let key = (path, FieldOrder(f));
        match same {
            true => self.row_edits.remove(&key),
            false => self.row_edits.insert(key, text),
        };
    }

    fn in_mode(&self, e: &Entry) -> bool {
        self.is_in(self.mode, e)
    }

    fn is_in(&self, m: Mode, e: &Entry) -> bool {
        match self.all_books && !e.is_video() {
            true => m == Mode::Books,
            false => m.has(e),
        }
    }

    /// Files, filters or search changed: work out what is shown. Says whether
    /// typed edits had to be dropped because their files are gone.
    pub fn refresh(&mut self) -> bool {
        // Names that no file has any more (just renamed) can't be unticked.
        let mut filters = std::mem::take(&mut self.filters);
        for (f, chosen) in &mut filters {
            let have: HashSet<String> = folder::facet(self.entries.iter().filter(|e| self.in_mode(e)), f.0)
                .into_iter()
                .map(|(n, _)| n)
                .collect();
            chosen.retain(|c| have.contains(c));
        }
        filters.retain(|_, c| !c.is_empty());
        self.filters = filters;
        self.refresh_files();
        self.refresh_names();
        let shown: HashSet<&PathBuf> = self.shown.iter().map(|i| &self.entries[*i].path).collect();
        self.selected.retain(|p| shown.contains(p));
        let dropped = self.selected.is_empty() && self.dirty();
        if dropped {
            self.discard();
        }
        self.row_edits.retain(|(p, _), _| self.selected.contains(p));
        self.refresh_form();
        dropped
    }

    fn refresh_files(&mut self) {
        let query = self.query.to_lowercase();
        let mut shown: Vec<usize> = (0..self.entries.len())
            .filter(|i| {
                let e = &self.entries[*i];
                self.in_mode(e) && folder::passes(e, &self.filters, None) && folder::matches(e, &query)
            })
            .collect();
        if let Some((f, down)) = self.sort {
            // Empty values last, numbers as numbers.
            shown.sort_by_cached_key(|i| {
                let v = self.entries[*i].tags.get(f);
                let text = names::to_text(&v).to_lowercase();
                let n = match v {
                    Value::Number(n) => n.unwrap_or(0),
                    // Its text can be "2.5", but is a whole number mostly.
                    _ if f == Field::SeriesPart => text.parse().unwrap_or(0),
                    _ => 0,
                };
                (text.is_empty() != down, n, text)
            });
            if down {
                shown.reverse();
            }
        }
        self.shown = shown;
    }

    fn refresh_names(&mut self) {
        let f = self.filter_field;
        let query = self.query.to_lowercase();
        // This field's own ticks don't hide its other names.
        let files = self
            .entries
            .iter()
            .filter(|e| self.in_mode(e) && folder::passes(e, &self.filters, Some(f)) && folder::matches(e, &query));
        self.names = folder::facet(files, f);
        self.search_names();
        if !self.rename_typed {
            // Suggest the most used of the ticked spellings.
            let chosen = self.chosen().cloned().unwrap_or_default();
            let best = self.names.iter().filter(|(n, _)| !n.is_empty() && chosen.contains(n)).max_by_key(|(_, c)| *c);
            self.rename_to = best.map(|(n, _)| n.clone()).unwrap_or_default();
        }
        self.rename_count = self.rename_changes().len();
    }

    fn search_names(&mut self) {
        let q = self.name_search.trim().to_lowercase();
        let key = names::key(&q);
        let hit = |n: &str| q.is_empty() || n.to_lowercase().contains(&q) || !key.is_empty() && names::key(n).contains(&key);
        self.names_shown = self.names.iter().filter(|(n, _)| hit(n)).cloned().collect();
    }

    fn name_range(&self, to: &str) -> Option<Vec<String>> {
        let at = |n: &str| self.names_shown.iter().position(|(m, _)| m == n);
        let (a, b) = (at(self.name_anchor.as_deref()?)?, at(to)?);
        Some(self.names_shown[a.min(b)..=a.max(b)].iter().map(|(n, _)| n.clone()).collect())
    }

    pub fn shared(&self, f: Field) -> Shared {
        self.form.iter().find(|(g, _)| *g == f).map_or(Shared::Same(String::new()), |(_, s)| s.clone())
    }

    /// The name a track gets because it holds the title being changed (or the
    /// file's name).
    fn followed(&self, e: &Entry, t: &Track) -> Option<String> {
        if self.mode != Mode::Video || t.kind == TrackKind::Other {
            return None;
        }
        if let Some(title) = self.title_of(e).filter(|_| self.tracks_titled) {
            return self.titled(e, t, &title).filter(|n| *n != t.name);
        }
        let row = self.row_edits.get(&(e.path.clone(), FieldOrder(Field::Title)));
        let title = row.or_else(|| self.edits.get(&FieldOrder(Field::Title)));
        let file = self.file_edit.as_ref().filter(|_| self.selected.len() == 1);
        let stem = e.path.file_stem().map(|s| s.to_string_lossy().into_owned());
        // Either name can be in there; each becomes its own new one, or else
        // the only new one.
        let mut old = [(e.tags.title.clone(), title.or(file)), (stem, file.or(title))];
        old.sort_by_key(|(o, _)| std::cmp::Reverse(o.as_ref().map_or(0, String::len)));
        old.into_iter().find_map(|(o, new)| names::retitle(&t.name, &o?, new?))
    }

    /// The name of `t` with `title` in it: instead of the old one, or before
    /// its language.
    fn titled(&self, e: &Entry, t: &Track, title: &str) -> Option<String> {
        if t.kind == TrackKind::Other {
            return None;
        }
        let stem = e.path.file_stem().map(|s| s.to_string_lossy().into_owned());
        let name = [e.tags.title.clone(), stem].into_iter().flatten().find_map(|old| names::retitle(&t.name, &old, title));
        let to = track_name(t, title, name.as_ref().unwrap_or(&t.name));
        to.map(|(n, _)| n).or(name)
    }

    /// How many track names the changed title is in.
    pub fn following(&self) -> usize {
        self.targets().map(|e| e.tracks.iter().filter(|t| !self.track_edits.contains_key(&t.id) && self.followed(e, t).is_some()).count()).sum()
    }

    /// What the form shows for a track not typed in: its new name when that
    /// follows the title. `None` = no change, or not the same in all files.
    pub fn followed_name(&self, id: u64) -> Option<String> {
        if !self.tracks_follow {
            return None;
        }
        let mut all = self.targets().map(|e| self.followed(e, e.tracks.iter().find(|t| t.id == id)?));
        let first = all.next()??;
        all.all(|n| n.as_ref() == Some(&first)).then_some(first)
    }

    fn one(&self) -> Option<&Entry> {
        self.targets().next().filter(|_| self.selected.len() == 1)
    }

    /// The one selected file's name without extension.
    pub fn file_stem(&self) -> Option<String> {
        self.one()?.path.file_stem()?.to_str().map(String::from)
    }

    /// The one selected file's name (as typed), unless that is its title
    /// already; a film's without the year and the rest that isn't its title.
    pub fn file_title(&self) -> Option<String> {
        let mut name = online::without_imdb(&self.file_edit.clone().or_else(|| self.file_stem())?);
        let as_file = PathBuf::from(format!("{name}.mkv"));
        if self.mode == Mode::Video && episode::read(&as_file).is_none() {
            name = episode::film(&as_file).map_or(name, |(title, _)| title);
        }
        let title = self.edits.get(&FieldOrder(Field::Title)).or(self.one()?.tags.title.as_ref());
        (title != Some(&name)).then_some(name)
    }

    /// The other way round: its title, as far as file names can hold it.
    pub fn title_file(&self) -> Option<String> {
        let title = self.edits.get(&FieldOrder(Field::Title)).or(self.one()?.tags.title.as_ref())?;
        let mut title = rename::clean(title);
        let name = self.file_edit.clone().or_else(|| self.file_stem())?;
        if let Some(id) = online::imdb_in(&name).filter(|_| !title.is_empty()) {
            title = online::with_imdb(&title, &id);
        }
        (!title.is_empty() && title != name).then_some(title)
    }

    /// Picture, audio and subtitle tracks of the selected videos, in this
    /// order, with their name (`None` = differs); `None` when the videos don't have the same tracks.
    pub fn tracks(&self) -> Option<Vec<(&Track, Option<String>)>> {
        let named = |e: &'_ Entry| -> Vec<(u64, TrackKind)> { e.tracks.iter().map(|t| (t.id, t.kind)).collect() };
        let files: Vec<&Entry> = self.targets().collect();
        let first = files.first()?;
        if files.iter().any(|e| named(e) != named(first)) {
            return None;
        }
        let mut list: Vec<_> = first.tracks.iter().enumerate().filter(|(_, t)| t.kind != TrackKind::Other).collect();
        list.sort_by_key(|(_, t)| t.kind != TrackKind::Video);
        Some(list.into_iter().map(|(i, t)| (t, files.iter().all(|e| e.tracks[i].name == t.name).then(|| t.name.clone()))).collect())
    }
}
