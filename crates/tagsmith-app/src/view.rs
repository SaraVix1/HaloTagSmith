//! Drawing: names on the left, files in the middle, the form on the right.

use std::sync::atomic::Ordering;

use iced::widget::{
    button, center, checkbox, column, container, image, mouse_area, opaque, pick_list, progress_bar, responsive, row,
    scrollable, space, stack, text, text_editor, text_input, tooltip, Column, Row,
};
use iced::{Alignment, ContentFit, Element, Length, Padding};
use tagsmith_core::folder::{Entry, FieldOrder};
use tagsmith_core::{names, Field, Kind};

use crate::app::{count, folder_name, App, CoverEdit, Message, MAX_ROWS};
use crate::form::{FieldChoice, Mode, Shared};
use crate::icons::{icon, Icon};
use crate::theme::{self, BODY, SMALL, TITLE};

const NAMES_W: f32 = 270.0;
const FORM_W: f32 = 340.0;
const ROW_H: f32 = 32.0;
/// Padding at both ends of a table row.
const CELL_PAD: f32 = 8.0;
/// Room for the scrollbar beside a list.
const SCROLL_PAD: f32 = 12.0;
/// The draggable strip at a column's right edge.
const GRIP: f32 = 11.0;

type El<'a> = Element<'a, Message>;

pub fn view(app: &App) -> El<'_> {
    let page = match (&app.folder, &app.job) {
        (None, _) => start(app),
        (Some(_), Some(j)) if app.entries.is_empty() && !j.quiet => center(muted("Reading tags…")).into(),
        _ => row![names_pane(app), files_pane(app), form_pane(app)].into(),
    };
    let base = column![top_bar(app), container(page).height(Length::Fill), status_bar(app)];
    let mut layers = stack![base];
    if app.asking.is_some() {
        layers = layers.push(unsaved_dialog());
    } else if !app.failed.is_empty() {
        layers = layers.push(failed_dialog(app));
    }
    layers.into()
}

// ── Small pieces ──────────────────────────────────────────────────────────────

fn muted<'a>(s: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(s).size(SMALL).color(theme::t().muted_fg)
}

/// One line of text, cut off at the edge.
fn line<'a>(s: impl text::IntoFragment<'a>, size: f32) -> text::Text<'a> {
    text(s).size(size).wrapping(text::Wrapping::None)
}

fn label_button<'a>(i: Option<Icon>, label: impl text::IntoFragment<'a>) -> button::Button<'a, Message> {
    let mut r = Row::new().spacing(6).align_y(Alignment::Center);
    if let Some(i) = i {
        r = r.push(icon(i, 14.0));
    }
    button(r.push(text(label).size(13).font(theme::MEDIUM))).padding([6, 12])
}

fn icon_button<'a>(i: Icon, tip: &'a str, msg: Message) -> El<'a> {
    let b = button(center(icon(i, 14.0))).width(26).height(26).padding(0).style(theme::btn_ghost).on_press(msg);
    tooltip(b, container(text(tip).size(SMALL)).padding([4, 8]).style(theme::tooltip), tooltip::Position::Bottom).into()
}

fn input<'a>(hint: &str, value: &str, edited: bool) -> text_input::TextInput<'a, Message> {
    text_input(hint, value)
        .size(13)
        .padding([6, 9])
        .style(if edited { theme::input_edited } else { theme::input_muted })
}

fn vscroll() -> scrollable::Direction {
    scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(8).scroller_width(8).margin(2))
}

/// A list that only builds the rows in sight.
fn vlist<'a>(
    n: usize,
    offset: f32,
    scrolled: fn(f32) -> Message,
    draw: impl Fn(usize) -> El<'a> + 'a,
) -> El<'a> {
    responsive(move |size| {
        // The stored offset can be past the end when the list got shorter.
        let offset = offset.min((n as f32 * ROW_H - size.height).max(0.0));
        let first = ((offset / ROW_H) as usize).saturating_sub(4).min(n);
        let last = (first + (size.height / ROW_H) as usize + 10).min(n);
        let mut col = Column::new().push(space().height(first as f32 * ROW_H));
        for i in first..last {
            col = col.push(container(draw(i)).height(ROW_H));
        }
        col = col.push(space().height((n - last) as f32 * ROW_H));
        scrollable(col.width(Length::Fill).padding(Padding::ZERO.right(SCROLL_PAD)))
            .on_scroll(move |v| scrolled(v.absolute_offset().y))
            .direction(vscroll())
            .style(theme::scroll)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    })
    .into()
}

// ── Frame ─────────────────────────────────────────────────────────────────────

fn top_bar(app: &App) -> El<'_> {
    let mut bar = Row::new().spacing(8).align_y(Alignment::Center).padding([8, 12]);
    if let Some(f) = &app.folder {
        let open = label_button(Some(Icon::FolderOpen), folder_name(f)).style(theme::btn_outline).on_press(Message::PickFolder);
        let tip = format!("{}\nClick to open another folder (Ctrl+O)", f.display());
        bar = bar.push(tooltip(
            open,
            container(text(tip).size(SMALL)).padding([4, 8]).style(theme::tooltip),
            tooltip::Position::Bottom,
        ));
        let books = app.books();
        for (m, i, label, n) in [
            (Mode::Music, Icon::Music, "Music", app.entries.len() - books),
            (Mode::Books, Icon::BookHeadphones, "Audiobooks", books),
        ] {
            bar = bar.push(
                label_button(Some(i), format!("{label}  {n}"))
                    .style(theme::btn_segment(app.mode == m))
                    .on_press_maybe((app.mode != m).then_some(Message::SetMode(m))),
            );
        }
        bar = bar.push(space().width(Length::Fill));
        bar = bar.push(input("Search files and tags", &app.query, false).on_input(Message::Search).width(260));
        let last = app.undo.last().map(|(what, _)| format!("Undo: {what}")).unwrap_or("Nothing to undo".into());
        bar = bar.push(tooltip(
            label_button(Some(Icon::RotateCcw), "Undo")
                .style(theme::btn_ghost)
                .on_press_maybe((!app.undo.is_empty()).then_some(Message::Undo)),
            container(text(last).size(SMALL)).padding([4, 8]).style(theme::tooltip),
            tooltip::Position::Bottom,
        ));
    } else {
        bar = bar.push(space().width(Length::Fill));
    }
    let (i, tip) = if app.settings.light { (Icon::Moon, "Dark theme") } else { (Icon::Sun, "Light theme") };
    bar = bar.push(icon_button(i, tip, Message::ToggleTheme));
    container(bar).width(Length::Fill).style(theme::sidebar).into()
}

fn status_bar(app: &App) -> El<'_> {
    let k = theme::t();
    let mut bar = Row::new().spacing(8).align_y(Alignment::Center).padding([0, 12]);
    if let Some(j) = app.job.as_ref().filter(|j| !j.quiet) {
        let (done, total) = (j.progress.done.load(Ordering::Relaxed), j.progress.total.load(Ordering::Relaxed));
        bar = bar.push(muted(format!("{} {done} of {total}", j.label)));
        bar = bar.push(container(progress_bar(0.0..=(total.max(1) as f32), done as f32).girth(4)).width(160));
    } else if let Some((note, bad)) = &app.note {
        if *bad {
            bar = bar.push(icon(Icon::CircleAlert, 14.0).color(k.destructive));
        }
        bar = bar.push(line(note.as_str(), SMALL).color(if *bad { k.destructive } else { k.foreground }));
        bar = bar.push(icon_button(Icon::X, "Dismiss", Message::CloseNote));
    }
    if app.folder.is_some() {
        bar = bar.push(space().width(Length::Fill));
        let n = match app.selected.len() {
            0 => count(app.shown.len()),
            s => format!("{s} of {} selected", count(app.shown.len())),
        };
        bar = bar.push(muted(n));
    }
    container(bar.height(28)).width(Length::Fill).clip(true).style(theme::sidebar).into()
}

fn start(app: &App) -> El<'_> {
    let mut col = column![
        text("Open a folder to edit its tags").size(TITLE).font(theme::SEMIBOLD),
        text("Tagsmith loads only that folder. Changes are saved in the files themselves.")
            .size(BODY)
            .color(theme::t().muted_fg),
        space().height(4),
        label_button(Some(Icon::FolderOpen), "Open folder…").style(theme::btn_primary).on_press(Message::PickFolder),
    ]
    .spacing(10)
    .max_width(520);
    if !app.settings.recent.is_empty() {
        col = col.push(space().height(12)).push(text("Recent").size(SMALL).font(theme::MEDIUM));
        for r in &app.settings.recent {
            let label = row![
                icon(Icon::Folder, 14.0),
                line(folder_name(r), BODY),
                container(line(r.display().to_string(), SMALL).color(theme::t().muted_fg)).clip(true).width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            col = col.push(button(label).padding([6, 8]).style(theme::btn_row(false)).on_press(Message::Open(r.clone())));
        }
    }
    center(col).padding(24).into()
}

// ── Left: names ───────────────────────────────────────────────────────────────

fn names_pane(app: &App) -> El<'_> {
    let chosen = app.chosen();
    let field = FieldChoice { field: app.filter_field, mode: app.mode };
    let head = column![
        row![
            muted("Filter by"),
            pick_list(app.mode.filters(), Some(field), |c| Message::FilterBy(c.field))
                .text_size(13)
                .padding([5, 9])
                .width(Length::Fill)
                .menu_height(420.0)
                .style(theme::pick)
                .menu_style(theme::pick_menu),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        input("Find a name", &app.name_search, false).on_input(Message::SearchNames),
    ]
    .spacing(8);

    let list: El = match app.names_shown.is_empty() {
        true => center(muted("Nothing here")).into(),
        false => vlist(app.names_shown.len(), app.names_offset, Message::NamesScrolled, move |i| {
            let (name, n) = &app.names_shown[i];
            let on = chosen.is_some_and(|c| c.contains(name));
            let k = theme::t();
            let label = match name.is_empty() {
                true => line("(empty)", BODY).color(k.muted_fg),
                false => line(name.as_str(), BODY),
            };
            let tick: El = match on {
                true => icon(Icon::Check, 13.0).color(k.primary).into(),
                false => space().into(),
            };
            let r = row![container(tick).width(14), container(label).clip(true).width(Length::Fill), muted(n.to_string())];
            button(r.spacing(6).height(Length::Fill).align_y(Alignment::Center))
                .padding([0, 8])
                .height(ROW_H - 2.0)
                .style(theme::btn_row(on))
                .on_press(Message::NameClicked(name.clone()))
                .into()
        }),
    };

    let mut col = column![head, list].spacing(8);
    if let Some(c) = chosen {
        let real = c.iter().filter(|n| !n.is_empty()).count();
        let mut tools = Row::new().spacing(6).align_y(Alignment::Center);
        tools = tools.push(muted(format!("{} ticked", c.len()))).push(space().width(Length::Fill));
        if real > 0 {
            tools = tools.push(tooltip(
                label_button(Some(Icon::Sparkles), "Similar").style(theme::btn_ghost).on_press(Message::AddSimilar),
                container(text("Also tick other spellings of these names").size(SMALL)).padding([4, 8]).style(theme::tooltip),
                tooltip::Position::Top,
            ));
        }
        tools = tools.push(label_button(None, "Clear").style(theme::btn_ghost).on_press(Message::ClearNames));
        col = col.push(tools);
        if real > 0 {
            let ready = app.rename_count > 0;
            let what = if real == 1 { "Rename to".to_string() } else { format!("Replace these {real} names with") };
            let go = ready.then_some(Message::Rename);
            col = col.push(
                container(
                    column![
                        muted(what),
                        input("New name", &app.rename_to, false).on_input(Message::RenameTo).on_submit_maybe(go.clone()),
                        label_button(Some(Icon::Pencil), format!("Rename in {}", count(app.rename_count)))
                            .style(theme::btn_primary)
                            .on_press_maybe(go),
                    ]
                    .spacing(8),
                )
                .padding(10)
                .width(Length::Fill)
                .style(theme::muted_box(0.5, theme::R_LG)),
            );
        }
    }
    container(col).width(NAMES_W).height(Length::Fill).padding(10).style(theme::sidebar).into()
}

// ── Middle: files ─────────────────────────────────────────────────────────────

fn files_pane(app: &App) -> El<'_> {
    let k = theme::t();
    let mut col = Column::new().spacing(6).padding(10);
    if !app.filters.is_empty() {
        let mut chips = Row::new().spacing(6);
        for (f, chosen) in &app.filters {
            let mut shown: Vec<&str> =
                chosen.iter().take(3).map(|n| if n.is_empty() { "(empty)" } else { n.as_str() }).collect();
            if chosen.len() > 3 {
                shown.push("…");
            }
            let label = format!("{}: {}", app.mode.label(f.0), shown.join(" or "));
            chips = chips.push(
                button(row![text(label).size(SMALL), icon(Icon::X, 11.0)].spacing(6).align_y(Alignment::Center))
                    .padding([4, 10])
                    .style(theme::btn_outline)
                    .on_press(Message::DropFilter(f.0)),
            );
        }
        col = col.push(chips.wrap());
    }
    if app.shown.is_empty() {
        let why = match (app.entries.is_empty(), app.mode) {
            (true, _) => "No music or audiobook files in this folder",
            (false, _) if !app.filters.is_empty() || !app.query.is_empty() => "No files match",
            (false, Mode::Music) => "No music here: these files are all audiobooks",
            (false, Mode::Books) => "No audiobooks here. A file counts as one when it is an .m4b or its genre is Audiobook.",
        };
        return col.push(center(text(why).size(BODY).color(k.muted_fg))).width(Length::Fill).into();
    }
    col.push(responsive(move |size| {
        // Row padding, and the strip kept for the scrollbar.
        let room = (size.width - 2.0 * CELL_PAD - SCROLL_PAD).max(1.0);
        let widths = app.widths();
        let scale = room / widths.iter().sum::<f32>();
        let px: Vec<f32> = widths.iter().map(|w| w * scale).collect();
        let head = table_head(app, &px, scale);
        let rows = vlist(app.shown.len(), app.table_offset, Message::TableScrolled, move |i| {
            file_row(app, &app.entries[app.shown[i]], i, &px)
        });
        column![head, rows].spacing(4).into()
    }))
    .width(Length::Fill)
    .into()
}

/// Column names (click sorts) with dividers to drag.
fn table_head<'a>(app: &'a App, px: &[f32], scale: f32) -> El<'a> {
    let k = theme::t();
    let mut head = Row::new().height(Length::Fill).align_y(Alignment::Center);
    for (i, (f, _)) in app.mode.columns().iter().enumerate() {
        let name = if *f == Field::Track { "#" } else { app.mode.label(*f) };
        let mut r = row![line(name, 13.0).font(theme::SEMIBOLD)].spacing(4).align_y(Alignment::Center);
        if let Some((_, down)) = app.sort.filter(|(s, _)| s == f) {
            r = r.push(icon(if down { Icon::ChevronDown } else { Icon::ChevronUp }, 12.0).color(k.primary));
        }
        let b = button(r.height(Length::Fill)).padding(0).width(Length::Fill).height(Length::Fill).style(|_, s| {
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            let k = theme::t();
            button::Style { text_color: if hovered { k.primary } else { k.foreground }, ..Default::default() }
        });
        let mut cell = row![container(b.on_press(Message::SortBy(*f))).clip(true).width(Length::Fill)];
        if i + 1 < px.len() {
            let dragged = app.drag.as_ref().is_some_and(|d| d.column == i);
            let color = if dragged { k.primary } else { theme::a(k.foreground, 0.3) };
            let bar = container(space()).width(if dragged { 2 } else { 1 }).height(16).style(move |_| container::Style {
                background: Some(color.into()),
                ..Default::default()
            });
            cell = cell.push(
                mouse_area(center(bar).width(GRIP))
                    .interaction(iced::mouse::Interaction::ResizingHorizontally)
                    .on_press(Message::ResizeColumn(i, scale))
                    .on_double_click(Message::ResetColumns),
            );
        }
        head = head.push(container(cell).width(px[i]));
    }
    container(head.padding(Padding::from([0.0, CELL_PAD])))
        .width(Length::Fill)
        .height(ROW_H)
        .style(theme::table_head)
        .into()
}

fn file_row<'a>(app: &App, e: &'a Entry, i: usize, px: &[f32]) -> El<'a> {
    let k = theme::t();
    let mut r = Row::new().height(Length::Fill).align_y(Alignment::Center);
    for ((f, _), w) in app.mode.columns().iter().zip(px) {
        let s = names::to_text(&e.tags.get(*f));
        let cell: El = match (*f, s.is_empty()) {
            (Field::Title, _) if e.error.is_some() => row![
                icon(Icon::CircleAlert, 13.0).color(k.destructive),
                line(e.file_name(), BODY).color(k.muted_fg),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into(),
            // No title: show which file it is.
            (Field::Title, true) => line(e.file_name(), BODY).color(k.muted_fg).into(),
            (Field::Title, false) => line(s, BODY).into(),
            _ => line(s, 13.0).color(theme::a(k.foreground, 0.75)).into(),
        };
        let inner = container(cell).clip(true).width(Length::Fill);
        r = r.push(container(inner).padding(Padding::ZERO.right(GRIP)).width(*w));
    }
    button(r)
        .padding([0.0, CELL_PAD])
        .height(ROW_H - 2.0)
        .style(theme::btn_file(app.selected.contains(&e.path), i % 2 == 1))
        .on_press(Message::RowClicked(i))
        .into()
}

// ── Right: the form ───────────────────────────────────────────────────────────

fn form_pane(app: &App) -> El<'_> {
    let n = app.selected.len();
    let k = theme::t();
    let mut targets = app.targets();
    let Some(first) = targets.next() else {
        let help = column![
            text("Select files to edit them").size(BODY).font(theme::MEDIUM),
            muted("Ctrl+click adds a file, Shift+click a range."),
            label_button(None, format!("Select all {}", count(app.shown.len())))
                .style(theme::btn_outline)
                .on_press_maybe((!app.shown.is_empty()).then_some(Message::SelectAll)),
        ]
        .spacing(10)
        .align_x(Alignment::Center);
        return container(center(help)).width(FORM_W).style(theme::sidebar).into();
    };

    let mut col = Column::new().spacing(10);
    let heading = if n == 1 { first.file_name() } else { format!("{} selected", count(n)) };
    col = col.push(text(heading).size(BODY).font(theme::SEMIBOLD).wrapping(text::Wrapping::WordOrGlyph));
    if let Some(e) = &first.error {
        col = col.push(text(format!("Can't read this file's tags: {e}")).size(SMALL).color(k.destructive));
        if n == 1 {
            return container(col).width(FORM_W).height(Length::Fill).padding(14).style(theme::sidebar).into();
        }
    }
    col = col.push(cover(app));

    // With several files, title and number are per file (below).
    let own = |f: &Field| n > 1 && matches!(f, Field::Title | Field::Track);
    let mut numbers = Vec::new();
    for f in app.mode.main().iter().copied().filter(|f| !own(f)) {
        // Numbers sit two to a line.
        if f.kind() == Kind::Number || f == Field::SeriesPart {
            numbers.push(field(app, f));
            // Year alone, so that Track # and Track total share a line.
            if numbers.len() == 2 || (n == 1 && f == Field::Year) {
                col = col.push(Row::with_children(numbers.drain(..)).spacing(10));
            }
            continue;
        }
        if let Some(x) = numbers.pop() {
            col = col.push(x);
        }
        col = col.push(field(app, f));
    }
    if let Some(x) = numbers.pop() {
        col = col.push(x);
    }
    let arrow = if app.more { Icon::ChevronDown } else { Icon::ChevronRight };
    let changed = app.mode.more().filter(|f| app.edits.contains_key(&FieldOrder(*f))).count();
    let label = if changed > 0 && !app.more { format!("More fields ({changed} changed)") } else { "More fields".into() };
    col = col.push(label_button(Some(arrow), label).style(theme::btn_ghost).on_press(Message::ToggleMore));
    if app.more {
        for f in app.mode.more() {
            col = col.push(field(app, f));
        }
    }
    if n > 1 {
        col = col.push(per_file(app, n));
    }

    let body = scrollable(col.padding(Padding::new(14.0).right(18))).direction(vscroll()).style(theme::scroll);
    let mut foot = Row::new().spacing(8).padding([10, 14]);
    let dirty = app.dirty();
    let extra = if app.cover_edit.is_some() { app.album_mates().len() } else { 0 };
    foot = foot.push(
        label_button(Some(Icon::Check), format!("Save {}", count(n + extra)))
            .style(theme::btn_primary)
            .on_press_maybe(dirty.then_some(Message::Save)),
    );
    if dirty {
        foot = foot.push(label_button(None, "Discard").style(theme::btn_ghost).on_press(Message::Discard));
    }
    container(column![body.height(Length::Fill), foot]).width(FORM_W).style(theme::sidebar).into()
}

fn field(app: &App, f: Field) -> El<'_> {
    let edit = app.edits.get(&FieldOrder(f));
    let base = app.shared(f);
    let edited = edit.is_some();
    let hint = match (&base, edit) {
        (_, Some(e)) if e.is_empty() => "Will be cleared",
        (Shared::Mixed, _) => "Different values",
        _ => "",
    };
    let mut head = row![muted(app.mode.label(f))].align_y(Alignment::Center).height(20);
    head = head.push(space().width(Length::Fill));
    if edited {
        head = head.push(small_icon(Icon::RotateCcw, "Undo this edit", Message::RevertField(f)));
    } else if base == Shared::Mixed {
        head = head.push(small_icon(Icon::Eraser, "Clear in all selected files", Message::ClearField(f)));
    }
    let control: El = if f == Field::Description {
        text_editor(&app.description)
            .placeholder(hint)
            .on_action(Message::Description)
            .size(13)
            .padding(8)
            .height(110)
            .style(theme::editor)
            .into()
    } else {
        let value = match (edit, &base) {
            (Some(e), _) => e.as_str(),
            (None, Shared::Same(s)) => s.as_str(),
            (None, Shared::Mixed) => "",
        };
        let list_hint = if hint.is_empty() && f.kind() == Kind::List { "Separate names with ;" } else { hint };
        input(list_hint, value, edited).on_input(move |s| Message::Edit(f, s)).on_submit(Message::Save).into()
    };
    column![head, control].spacing(2).width(Length::Fill).into()
}

fn small_icon<'a>(i: Icon, tip: &'a str, msg: Message) -> El<'a> {
    let b = button(center(icon(i, 12.0))).width(20).height(20).padding(0).style(theme::btn_ghost).on_press(msg);
    tooltip(b, container(text(tip).size(SMALL)).padding([4, 8]).style(theme::tooltip), tooltip::Position::Left).into()
}

fn cover(app: &App) -> El<'_> {
    const SIZE: f32 = 116.0;
    let k = theme::t();
    let (handle, state) = match &app.cover_edit {
        Some(CoverEdit::Set(_, h)) => (Some(h), "New cover"),
        Some(CoverEdit::Remove) => (None, "Will be removed"),
        None if app.covers_differ => (app.cover.as_ref(), "Covers differ"),
        None if app.cover.is_none() => (None, "No cover"),
        None => (app.cover.as_ref(), ""),
    };
    let art: El = match handle {
        Some(h) => image(h.clone()).width(SIZE).height(SIZE).content_fit(ContentFit::Contain).into(),
        None => icon(Icon::ImageOff, 24.0).color(k.muted_fg).into(),
    };
    let art = container(center(art)).width(SIZE).height(SIZE).style(theme::muted_box(0.6, theme::R_MD));
    let mut tools = column![label_button(None, "Change…").style(theme::btn_outline).on_press(Message::PickCover)].spacing(6);
    if app.cover_edit.is_some() {
        tools = tools.push(label_button(Some(Icon::RotateCcw), "Keep old").style(theme::btn_ghost).on_press(Message::RevertCover));
        tools = tools.push(
            checkbox(app.whole_album)
                .label(if app.mode == Mode::Books { "Whole book" } else { "Whole album" })
                .on_toggle(Message::WholeAlbum)
                .size(16)
                .text_size(SMALL),
        );
    } else if app.cover.is_some() || app.covers_differ {
        tools = tools.push(label_button(Some(Icon::Trash2), "Remove").style(theme::btn_ghost).on_press(Message::RemoveCover));
    }
    if !state.is_empty() {
        tools = tools.push(muted(state));
    }
    row![art, tools].spacing(12).into()
}

/// Number and title of each selected file.
fn per_file(app: &App, n: usize) -> El<'_> {
    let what = if app.mode == Mode::Books { "Chapters" } else { "Songs" };
    let head = row![
        text(what).size(BODY).font(theme::MEDIUM),
        space().width(Length::Fill),
        tooltip(
            label_button(Some(Icon::ListOrdered), format!("Number 1–{}", n.min(MAX_ROWS)))
                .style(theme::btn_ghost)
                .on_press_maybe((n <= MAX_ROWS).then_some(Message::NumberRows)),
            container(text("Number the files in the order of the list").size(SMALL)).padding([4, 8]).style(theme::tooltip),
            tooltip::Position::Top,
        ),
    ]
    .align_y(Alignment::Center);
    let mut col = column![head].spacing(6);
    if n > MAX_ROWS {
        return col.push(muted(format!("Select up to {MAX_ROWS} files to edit their titles and numbers here."))).into();
    }
    for e in app.targets() {
        let cell = |f: Field, hint: String| {
            let edit = app.row_edits.get(&(e.path.clone(), FieldOrder(f)));
            let value = edit.cloned().unwrap_or_else(|| names::to_text(&e.tags.get(f)));
            let path = e.path.clone();
            input(&hint, &value, edit.is_some())
                .on_input(move |s| Message::EditRow(path.clone(), f, s))
                .on_submit(Message::Save)
        };
        col = col.push(row![cell(Field::Track, "#".into()).width(48), cell(Field::Title, e.file_name())].spacing(6));
    }
    col.into()
}

// ── Dialogs ───────────────────────────────────────────────────────────────────

fn dialog<'a>(title: &'a str, body: El<'a>, buttons: Row<'a, Message>) -> El<'a> {
    let card = column![text(title).size(BODY).font(theme::SEMIBOLD), body, buttons.spacing(8)].spacing(14);
    let card = container(card).padding(18).width(460).style(theme::dialog);
    opaque(mouse_area(center(opaque(card)).style(theme::backdrop(0.45))))
}

fn unsaved_dialog<'a>() -> El<'a> {
    dialog(
        "Save your edits first?",
        text("The selected files have edits that aren't saved yet.").size(13).into(),
        row![
            label_button(None, "Save").style(theme::btn_primary).on_press(Message::SaveAndGo),
            label_button(None, "Discard").style(theme::btn_outline).on_press(Message::DiscardAndGo),
            label_button(None, "Keep editing").style(theme::btn_ghost).on_press(Message::Stay),
        ],
    )
}

fn failed_dialog(app: &App) -> El<'_> {
    let mut list = Column::new().spacing(8);
    for (p, e) in app.failed.iter().take(200) {
        list = list.push(column![text(folder_name(p)).size(13), muted(e.as_str())]);
    }
    let body = column![
        text(format!("{} couldn't be saved. The others were.", count(app.failed.len()))).size(13),
        scrollable(list.width(Length::Fill)).direction(vscroll()).style(theme::scroll).height(Length::Shrink),
    ]
    .spacing(10);
    dialog(
        "Some files weren't saved",
        container(body).max_height(360).into(),
        row![label_button(None, "Close").style(theme::btn_primary).on_press(Message::CloseFailed)],
    )
}
