//! Drawing: names on the left, files in the middle, the form on the right.

use std::sync::atomic::Ordering;
use std::sync::LazyLock;

use iced::widget::{
    button, center, checkbox, column, container, image, mouse_area, opaque, pick_list, progress_bar, responsive, row,
    scrollable, space, stack, text, text_editor, text_input, tooltip, Column, Row, slider,
};
use iced::{Alignment, ContentFit, Element, Length, Padding};
use tagsmith_core::columns::{columns, Column as Col};
use tagsmith_core::crop::Shape;
use tagsmith_core::editor::{count, CoverEdit, MAX_ROWS};
use tagsmith_core::folder::{Entry, FieldOrder};
use tagsmith_core::known::{self, State, PEOPLE};
use tagsmith_core::episode::{Fill, Titles};
use tagsmith_core::mode::{Mode, Shared};
use tagsmith_core::online::{self, Choice};
use tagsmith_core::rename::Renaming;
use tagsmith_core::update::{Package, Version};
use tagsmith_core::video::{size, Numbers};
use tagsmith_core::{names, Field, Kind};

use crate::app::{folder_name, App, Cropping, Message, Online, Opt, Typing};
use crate::crop;
use crate::form::{filters, FieldChoice};
use crate::halo;
use crate::icons::{icon, Icon};
use crate::update::{Msg, Step};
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
        _ if app.settings_open => settings_page(app),
        _ if app.names.open => names_page(app),
        (None, _) => start(app),
        (Some(_), Some(j)) if app.editor.entries.is_empty() && !j.quiet => center(muted("Reading tags…")).into(),
        _ => row![names_pane(app), files_pane(app), form_pane(app)].into(),
    };
    let base = column![top_bar(app)].push(update_bar(app)).push(container(page).height(Length::Fill)).push(status_bar(app));
    let mut layers = stack![base];
    if app.asking.is_some() {
        layers = layers.push(unsaved_dialog());
    } else if !app.failed.is_empty() {
        layers = layers.push(failed_dialog(app));
    } else if let Some(r) = &app.renaming {
        layers = layers.push(rename_dialog(app, r));
    } else if let Some(o) = &app.online {
        layers = layers.push(online_dialog(app, o));
    } else if let Some(t) = app.episodes {
        layers = layers.push(episodes_dialog(app, t));
    } else if let Some(c) = &app.crop {
        layers = layers.push(crop_dialog(app, c));
    } else if let Some(c) = app.shown_cover().filter(|_| app.enlarged) {
        layers = layers.push(enlarged(c));
    } else if app.folders_open {
        layers = layers.push(folders_dialog(app));
    } else if let Some((path, at)) = &app.menu {
        layers = layers.push(row_menu(app, path, *at));
    }
    crate::pointer::right_press(layers, Message::RightAt).into()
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

fn tip<'a>(of: impl Into<El<'a>>, label: impl text::IntoFragment<'a>, at: tooltip::Position) -> El<'a> {
    tooltip(of, container(text(label).size(SMALL)).padding([4, 8]).style(theme::tooltip), at).into()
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
        bar = bar.push(icon_button(Icon::ArrowLeft, "Back to Music, Audiobooks and Video", Message::Home));
        let open = label_button(Some(Icon::FolderOpen), folder_name(f)).style(theme::btn_outline);
        let hint = format!("{}\nClick to open another folder (Ctrl+O)", f.display());
        bar = bar.push(tip(open.on_press(Message::ShowFolders(true)), hint, tooltip::Position::Bottom));
        for m in Mode::ALL {
            bar = bar.push(
                label_button(Some(mode_icon(m)), format!("{}  {}", m.name(), app.editor.count_of(m)))
                    .style(theme::btn_segment(app.editor.mode == m))
                    .on_press_maybe((app.editor.mode != m).then_some(Message::SetMode(m))),
            );
        }
        if app.editor.mode == Mode::Books {
            let all = app.editor.selected.is_empty();
            let n = if all { app.editor.shown.len() } else { app.editor.selected.len() };
            let hint = format!("Name and number {} {} by one pattern", if all { "all" } else { "the selected" }, count(n));
            let b = label_button(Some(Icon::FilePen), "Rename files…").style(theme::btn_outline);
            bar = bar.push(tip(b.on_press_maybe((n > 0).then_some(Message::OpenRename)), hint, tooltip::Position::Bottom));
        }
        let search = input("Search files and tags", &app.editor.query, false).on_input(Message::Search);
        bar = bar.push(container(container(search).max_width(260)).width(Length::Fill).align_right(Length::Fill));
        let last = app.editor.undo.last().map(|(what, _)| format!("Undo: {what}")).unwrap_or("Nothing to undo".into());
        bar = bar.push(tooltip(
            label_button(Some(Icon::RotateCcw), "Undo")
                .style(theme::btn_ghost)
                .on_press_maybe((!app.editor.undo.is_empty()).then_some(Message::Undo)),
            container(text(last).size(SMALL)).padding([4, 8]).style(theme::tooltip),
            tooltip::Position::Bottom,
        ));
    } else {
        bar = bar.push(space().width(Length::Fill));
    }
    let names = label_button(Some(Icon::SpellCheck), "Names").style(theme::btn_segment(app.names.open));
    bar = bar.push(tip(names.on_press(Message::ShowNames(!app.names.open)), "Names of all folders, and their spelling", tooltip::Position::Bottom));
    let (i, tip) = if app.settings.light { (Icon::Moon, "Dark theme") } else { (Icon::Sun, "Light theme") };
    bar = bar.push(icon_button(i, tip, Message::ToggleTheme));
    let gear = button(center(icon(Icon::Settings, 14.0))).width(26).height(26).padding(0).style(theme::btn_segment(app.settings_open));
    bar = bar.push(tooltip(
        gear.on_press(Message::ShowSettings(!app.settings_open)),
        container(text("Settings").size(SMALL)).padding([4, 8]).style(theme::tooltip),
        tooltip::Position::Bottom,
    ));
    container(bar).width(Length::Fill).style(theme::sidebar).into()
}

/// A newer version of Tagsmith is out, or on its way.
fn update_bar(app: &App) -> Option<El<'_>> {
    let new = app.updates.new.as_ref()?;
    let name = format!("Halo Tagsmith {}", new.version.label());
    let press = |label: &'static str, m: Msg| label_button(None, label).on_press(Message::Update(m));
    let mut bar = Row::new().spacing(8).align_y(Alignment::Center).padding([6, 12]);
    bar = bar.push(icon(Icon::Sparkles, 14.0).color(theme::t().primary));
    bar = match &app.updates.step {
        Step::Offered => {
            let get = if new.package == Package::Page { "Download page" } else { "Update" };
            bar.push(line(format!("{name} is out"), BODY).width(Length::Fill))
                .push(press("What's new", Msg::WhatsNew).style(theme::btn_ghost))
                .push(press("Later", Msg::Later).style(theme::btn_ghost))
                .push(press(get, Msg::Get).style(theme::btn_primary))
        }
        Step::Loading(p, _) => {
            let (done, of) = (p.bytes.load(Ordering::Relaxed), p.bytes_total.load(Ordering::Relaxed).max(1));
            let mb = |b: u64| b as f64 / 1e6;
            bar.push(line(format!("Downloading {name}: {:.1} of {:.1} MB", mb(done), mb(of)), BODY))
                .push(container(progress_bar(0.0..=1.0, done as f32 / of as f32).girth(4)).width(Length::Fill))
                .push(press("Cancel", Msg::Stop).style(theme::btn_ghost))
        }
        Step::Loaded(file) => bar
            .push(line(format!("{name} is ready to be installed"), BODY).width(Length::Fill))
            .push(press("Later", Msg::Later).style(theme::btn_ghost))
            .push(press("Install", Msg::Install(file.clone())).style(theme::btn_primary)),
        Step::Restart => bar
            .push(line(format!("{name} is installed. It is used from the next start."), BODY).width(Length::Fill))
            .push(press("Restart now", Msg::Restart).style(theme::btn_primary)),
    };
    Some(container(bar).width(Length::Fill).style(theme::muted_box(0.5, 0.0)).into())
}

fn status_bar(app: &App) -> El<'_> {
    let k = theme::t();
    let mut bar = Row::new().spacing(8).align_y(Alignment::Center).padding([0, 12]);
    if let Some(j) = app.job.as_ref().filter(|j| !j.quiet) {
        let (done, total) = (j.progress.done.load(Ordering::Relaxed), j.progress.total.load(Ordering::Relaxed));
        // Large videos: how far the copy of the current one is.
        let (b, of) = (j.progress.bytes.load(Ordering::Relaxed), j.progress.bytes_total.load(Ordering::Relaxed));
        let part = if of > 0 { (b as f32 / of as f32).min(1.0) } else { 0.0 };
        let now = if of > 0 { format!(" — {:.0}% of the current video", part * 100.0) } else { String::new() };
        let found = j.progress.found.load(Ordering::Relaxed);
        let at = match total {
            0 if found > 0 => format!("{}: {found} files found", j.label),
            0 => format!("{}…", j.label),
            _ => format!("{} {done} of {total} files · {}%{now}", j.label, done * 100 / total),
        };
        bar = bar.push(muted(at));
        bar = bar.push(container(progress_bar(0.0..=(total.max(1) as f32), done as f32 + part).girth(4)).width(160));
    } else if let Some((note, bad)) = &app.note {
        if *bad {
            bar = bar.push(icon(Icon::CircleAlert, 14.0).color(k.destructive));
        }
        bar = bar.push(line(note.as_str(), SMALL).color(if *bad { k.destructive } else { k.foreground }));
        bar = bar.push(icon_button(Icon::X, "Dismiss", Message::CloseNote));
    }
    if app.folder.is_some() {
        bar = bar.push(space().width(Length::Fill));
        let n = match app.editor.selected.len() {
            0 => count(app.editor.shown.len()),
            s => format!("{s} of {} selected", count(app.editor.shown.len())),
        };
        bar = bar.push(muted(n));
    }
    container(bar.height(28)).width(Length::Fill).clip(true).style(theme::sidebar).into()
}

fn mode_icon(m: Mode) -> Icon {
    match m {
        Mode::Music => Icon::Music,
        Mode::Books => Icon::BookHeadphones,
        Mode::Video => Icon::Film,
    }
}

/// First the type of files, then its folders.
fn start(app: &App) -> El<'_> {
    let k = theme::t();
    let Some(m) = app.picked else {
        let card = |m: Mode| {
            let what = match m {
                Mode::Music => "Songs and albums",
                Mode::Books => "Books, chapters, file names",
                Mode::Video => "Movies, series, track names",
            };
            let c = column![
                icon(mode_icon(m), 34.0).color(k.primary),
                text(m.name()).size(17).font(theme::SEMIBOLD),
                muted(what),
            ];
            button(center(c.spacing(12).align_x(Alignment::Center)))
                .width(210)
                .height(170)
                .style(theme::btn_outline)
                .on_press(Message::Choose(Some(m)))
        };
        let col = column![
            text("What do you want to edit?").size(TITLE).font(theme::SEMIBOLD),
            Row::with_children(Mode::ALL.map(|m| card(m).into())).spacing(16),
            muted("Changes are saved in the files themselves."),
        ];
        return center(col.spacing(22).align_x(Alignment::Center)).padding(24).into();
    };
    let head = row![
        icon_button(Icon::ArrowLeft, "Back", Message::Choose(None)),
        icon(mode_icon(m), 20.0).color(k.primary),
        text(m.name()).size(TITLE).font(theme::SEMIBOLD),
    ];
    let col = column![head.spacing(10).align_y(Alignment::Center), folder_list(app, m)].spacing(16).max_width(620);
    // From the top, not centered: the list must not jump when a row goes.
    container(col).center_x(Length::Fill).padding(Padding::new(24.0).top(90)).into()
}

/// The folders opened before for this type, each with a button to take it off
/// the list; last, the button for another one.
fn folder_list(app: &App, m: Mode) -> El<'_> {
    let k = theme::t();
    let folders = app.settings.folders(m);
    let mut list = Column::new().spacing(2);
    for f in folders {
        let label = row![
            icon(Icon::Folder, 14.0),
            line(folder_name(f), BODY),
            container(line(f.display().to_string(), SMALL).color(k.muted_fg)).clip(true).width(Length::Fill),
        ];
        let open = button(label.spacing(8).align_y(Alignment::Center))
            .padding([7, 8])
            .width(Length::Fill)
            .style(theme::btn_row(app.folder.as_ref() == Some(f)))
            .on_press(Message::Open(f.clone(), Some(m)));
        let forget = small_icon(Icon::X, "Remove from this list (the folder itself stays)", Message::Forget(m, f.clone()));
        list = list.push(row![open, forget].spacing(6).align_y(Alignment::Center));
    }
    let mut col = Column::new().spacing(10);
    col = match folders.is_empty() {
        true => col.push(text("No folders opened here yet.").size(BODY).color(k.muted_fg)),
        false => col.push(
            container(
                scrollable(list.padding(Padding::ZERO.right(SCROLL_PAD)))
                    .direction(vscroll())
                    .style(theme::scroll)
                    .height(Length::Shrink),
            )
            .max_height(420),
        ),
    };
    col.push(label_button(Some(Icon::FolderOpen), "Browse…").style(theme::btn_primary).on_press(Message::PickFolder)).into()
}

// ── Settings ──────────────────────────────────────────────────────────────────

/// What can go between names when they are saved.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Separator(String, String);

impl std::fmt::Display for Separator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// A title and what the section is about.
fn section<'a>(title: &'a str, about: &'a str) -> El<'a> {
    let mut col = column![text(title).size(15).font(theme::SEMIBOLD)].spacing(2).padding(Padding::ZERO.top(18.0));
    if !about.is_empty() {
        col = col.push(muted(about));
    }
    col.into()
}

/// A label and its description on the left, the control on the right.
fn setting<'a>(label: &'a str, about: &'a str, control: impl Into<El<'a>>) -> El<'a> {
    let mut left = column![text(label).size(BODY).font(theme::MEDIUM)].spacing(2).width(Length::Fill);
    if !about.is_empty() {
        left = left.push(muted(about));
    }
    container(row![left, control.into()].spacing(24).align_y(Alignment::Center))
        .padding([10, 14])
        .style(theme::muted_box(0.5, theme::R_MD))
        .into()
}

/// Halo Music Player: open it, or its download page.
fn halo_card<'a>(installed: bool) -> El<'a> {
    static ICON: LazyLock<image::Handle> = LazyLock::new(|| image::Handle::from_bytes(include_bytes!("../assets/halo.png").as_slice()));
    let texts = column![text("Halo Music Player").size(BODY).font(theme::MEDIUM), muted("Plays your music and audiobooks.")].spacing(2).width(Length::Fill);
    let open = label_button(None, if installed { "Open" } else { "Get it" }).style(theme::btn_outline).on_press(Message::Halo(halo::Msg::Open));
    container(row![image(ICON.clone()).width(36).height(36), texts, open].spacing(14).align_y(Alignment::Center))
        .padding([10, 14])
        .style(theme::muted_box(0.5, theme::R_MD))
        .into()
}

fn switch<'a>(on: bool, to: fn(bool) -> Opt) -> El<'a> {
    checkbox(on).on_toggle(move |b| Message::Setting(to(b))).size(18).into()
}

fn settings_page(app: &App) -> El<'_> {
    let s = &app.settings;
    let segment = |on: bool, label: &'static str, msg: Message| {
        label_button(None, label).style(theme::btn_segment(on)).on_press_maybe((!on).then_some(msg))
    };
    let mut col = column![
        row![
            icon_button(Icon::ArrowLeft, "Back", Message::ShowSettings(false)),
            text("Settings").size(TITLE).font(theme::SEMIBOLD),
            space().width(Length::Fill),
            label_button(Some(Icon::RotateCcw), "Reset to defaults").style(theme::btn_outline).on_press(Message::Setting(Opt::Reset)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        muted("Changes are used at once and kept between runs. Reset puts back every option as it first was; your folders and TMDB key stay."),
    ]
    .spacing(8);

    col = col.push(section("Appearance", "How Tagsmith looks."));
    col = col.push(setting(
        "Theme",
        "",
        row![
            segment(!s.light, "Dark", Message::ToggleTheme),
            segment(s.light, "Light", Message::ToggleTheme),
        ]
        .spacing(6),
    ));

    col = col.push(section("Names", "Artists, album artists, composers, genres and other fields that hold several names."));
    let (own, usual): (Vec<_>, Vec<_>) = s.splits().into_iter().partition(|x| x.own);
    let usual = usual.into_iter().map(|x| {
        let b = checkbox(x.on).label(format!("{}  {}", x.label, x.text)).size(16).text_size(SMALL);
        match x.text.as_str() {
            ";" => b.into(),
            _ => b.on_toggle(move |v| Message::Setting(Opt::Split(x.text.clone(), v))).into(),
        }
    });
    let own = own.into_iter().map(|x| {
        let off = Message::Setting(Opt::Split(x.text.clone(), false));
        label_button(Some(Icon::X), x.text).style(theme::btn_outline).on_press(off).into()
    });
    let add = (!app.split_typed.trim().is_empty()).then(|| Message::Setting(Opt::Split(app.split_typed.clone(), true)));
    let add = row![
        input("Your own, such as feat.", &app.split_typed, false)
            .on_input(|t| Message::Setting(Opt::SplitTyped(t)))
            .on_submit_maybe(add.clone())
            .width(190),
        label_button(None, "Add").style(theme::btn_outline).on_press_maybe(add),
    ]
    .extend(own)
    .spacing(6)
    .align_y(Alignment::Center)
    .wrap();
    let mut splits = column![Row::with_children(usual).spacing(14).align_y(Alignment::Center).wrap(), add].spacing(8).width(400);
    if let Some(why) = &app.split_problem {
        splits = splits.push(text(why).size(SMALL).color(theme::t().destructive));
    }
    col = col.push(setting(
        "Names are separated by",
        "Where one name ends and the next begins, in your files and as you type. The semicolon always separates names. A slash splits names like AC/DC, the word \"and\" those like Earth, Wind and Fire.",
        splits,
    ));
    let joiners: Vec<Separator> = s.joiners().into_iter().map(|(j, label)| Separator(j, label)).collect();
    let sep = joiners.iter().find(|x| x.0 == s.name_separator).cloned();
    col = col.push(setting(
        "Written between names",
        "When saving. Most players, Android ones too, split names at a semicolon.",
        pick_list(joiners, sep, |x| Message::Setting(Opt::Separator(x.0)))
            .placeholder(s.name_separator.clone())
            .text_size(13)
            .padding([5, 9])
            .width(250)
            .style(theme::pick)
            .menu_style(theme::pick_menu),
    ));
    col = col.push(setting(
        "Tidy the other names of a file you save",
        "Its other name fields are written the same way too, though you didn't change them.",
        switch(s.tidy_names, Opt::TidyNames),
    ));
    col = col.push(setting(
        "Suggest names while typing",
        "Names from the folders you opened, each only in its own field.",
        switch(s.name_hints, Opt::NameHints),
    ));

    col = col.push(section("Suggestions", "Help with tags that look wrong."));
    col = col.push(setting(
        "Point out tags that look wrong",
        "Spelling, names written in different ways, track names without the video's title. Shown above the form.",
        switch(s.show_suggestions, Opt::Suggestions),
    ));

    col = col.push(section("Saving", "How tags are written into your files."));
    col = col.push(setting(
        "Videos",
        if s.video_direct {
            "Only the tags are written, in the video itself: fast, no extra space."
        } else {
            "A copy is written, checked, then replaces the video. Safest, but needs room for the copy."
        },
        row![
            segment(!s.video_direct, "Through a copy", Message::SaveDirectly(false)),
            segment(s.video_direct, "Directly", Message::SaveDirectly(true)),
        ]
        .spacing(6),
    ));
    col = col.push(setting(
        "Mend damaged files",
        "Junk that other programs left around the sound, or old tag leftovers, are cut off while saving, so these files can be saved. The sound isn't changed.",
        switch(s.mend, Opt::Mend),
    ));

    col = col.push(section("Online", "Covers and posters found online."));
    col = col.push(setting(
        "IMDb ID in the file name too",
        "The ID you keep goes into the comments. With this on, a movie's file name gets it as well, the way Jellyfin reads it: Movie [imdbid-tt0093603].",
        switch(s.imdb_in_name, Opt::ImdbInName),
    ));
    col = col.push(setting(
        "Language of covers",
        "Which country's store and posters are searched first.",
        pick_list(online::Language::ALL, Some(s.cover_language), Message::OnlineLanguage)
            .text_size(13)
            .padding([5, 9])
            .width(200)
            .style(theme::pick)
            .menu_style(theme::pick_menu),
    ));
    let key: El = if s.tmdb_key.is_empty() {
        let save = (!app.key_typed.trim().is_empty()).then(|| Message::SaveKey(app.key_typed.clone()));
        row![
            input("TMDB key", &app.key_typed, false)
                .secure(true)
                .on_input(|k| Message::Setting(Opt::KeyTyped(k)))
                .on_submit_maybe(save.clone())
                .width(220),
            label_button(None, "Use").style(theme::btn_outline).on_press_maybe(save),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    } else {
        label_button(None, "Remove key").style(theme::btn_outline).on_press(Message::SaveKey(String::new())).into()
    };
    col = col.push(setting(
        "TMDB key",
        if s.tmdb_key.is_empty() {
            "For large posters of nearly every movie: make a free key at themoviedb.org (Settings, API)."
        } else {
            "Your key is used. This product uses the TMDB API but is not endorsed or certified by TMDB."
        },
        key,
    ));

    col = col.push(section("Player", "The player above the form."));
    let volume = app.player.volume();
    col = col.push(setting(
        "Volume",
        "",
        row![
            icon(Icon::Volume2, 14.0),
            slider(0.0..=1.0, volume, Message::Volume)
                .step(0.02_f32)
                .on_release(Message::VolumeSet)
                .style(theme::slider)
                .width(160),
            container(muted(format!("{:.0}%", volume * 100.0))).width(40),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ));

    col = col.push(section("Recent folders", "The folders opened before, offered when you open one. The folders themselves stay."));
    for m in Mode::ALL {
        let n = s.folders(m).len();
        let about = match n {
            0 => "None yet".to_string(),
            1 => "1 folder".to_string(),
            n => format!("{n} folders"),
        };
        col = col.push(setting(
            m.name(),
            "",
            row![
                muted(about),
                label_button(None, "Clear").style(theme::btn_outline).on_press_maybe((n > 0).then_some(Message::Setting(Opt::ForgetAll(m)))),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ));
    }

    col = col.push(section("Updates", "New versions come from Tagsmith's page on GitHub. Nothing about you or your files is sent."));
    col = col.push(setting(
        "Look for new versions",
        "When Tagsmith starts, at most once a day. Nothing is installed before you say so.",
        switch(s.look_for_updates, Opt::LookForUpdates),
    ));
    col = col.push(setting(
        "Offer previews too",
        "Versions for testing, before they are stable.",
        switch(s.preview_updates, Opt::PreviewUpdates),
    ));
    let said = match (&app.updates.said, app.updates.looking) {
        (_, true) => "Looking…",
        (Some(s), _) => s.as_str(),
        _ => "",
    };
    let look = label_button(None, "Check now").style(theme::btn_outline);
    col = col.push(setting(
        "Look now",
        said,
        look.on_press_maybe((!app.updates.looking).then_some(Message::Update(Msg::Look(true)))),
    ));

    col = col.push(space().height(10));
    col = col.push(halo_card(app.halo_installed));

    col = col.push(section("About", ""));
    col = col.push(setting(
        "Halo Tagsmith",
        "Edits the tags of music, audiobooks and videos.",
        muted(format!("Version {}", Version::this().label())),
    ));

    let body = container(col.spacing(8).padding(Padding::from([16.0, 24.0]).bottom(32.0))).max_width(860);
    scrollable(center_x(body)).direction(vscroll()).style(theme::scroll).height(Length::Fill).into()
}

/// `el` in the middle of the width.
fn center_x<'a>(el: impl Into<El<'a>>) -> El<'a> {
    container(el).width(Length::Fill).center_x(Length::Fill).into()
}

// ── The page of known names ───────────────────────────────────────────────────

fn names_page(app: &App) -> El<'_> {
    let k = theme::t();
    let p = &app.names;
    let mut head = row![
        icon_button(Icon::ArrowLeft, "Back", Message::ShowNames(false)),
        text("Names").size(TITLE).font(theme::SEMIBOLD),
        space().width(Length::Fill),
    ];
    if p.queue.is_empty() {
        let n = app.to_check().len();
        let label = match n {
            0 => "No new names to check".to_string(),
            1 => "Check 1 new name online".to_string(),
            n => format!("Check {n} new names online"),
        };
        head = head.push(label_button(Some(Icon::Search), label).style(theme::btn_primary).on_press_maybe((n > 0).then_some(Message::CheckNames)));
    } else {
        let done = p.total - p.queue.len();
        head = head.push(muted(format!("Checking {} of {}", done + 1, p.total)));
        head = head.push(container(progress_bar(0.0..=p.total as f32, done as f32).girth(4)).width(120));
        head = head.push(label_button(None, "Stop").style(theme::btn_outline).on_press(Message::StopCheck));
    }
    let mut col = column![
        head.spacing(10).align_y(Alignment::Center),
        muted(if !p.queue.is_empty() { "This can take a while: Wikipedia allows only about ten lookups a minute. You can go on working meanwhile, or stop and go on later." } else { "Every folder you open adds its names here. They are suggested while you type, each only in its own field. The button looks up the new names of people on Wikipedia, and for music also on MusicBrainz. Nothing is sent unless you press it." }),
    ]
    .spacing(12);

    if !p.found.is_empty() || p.respell > 0 {
        let mut list = Column::new().spacing(6).padding(Padding::ZERO.right(SCROLL_PAD));
        for (i, (wrong, right)) in p.found.iter().enumerate() {
            list = list.push(
                row![
                    container(line(wrong.as_str(), BODY).color(k.muted_fg)).clip(true).width(Length::Fill),
                    icon(Icon::ChevronRight, 14.0).color(k.muted_fg),
                    container(line(right.as_str(), BODY)).clip(true).width(Length::Fill),
                    label_button(None, "Use").style(theme::btn_outline).on_press(Message::PickSpelling(i, true)),
                    label_button(None, "Keep mine").style(theme::btn_ghost).on_press(Message::PickSpelling(i, false)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        let mut found = Column::new().spacing(8);
        if !p.found.is_empty() {
            found = found.push(text("Written differently online").size(BODY).font(theme::MEDIUM));
            found = found.push(container(scrollable(list).direction(vscroll()).style(theme::scroll)).max_height(240));
        }
        if let (Some(f), true) = (&app.folder, p.respell > 0) {
            let label = format!("Change in {} of {}", count(p.respell), folder_name(f));
            found = found.push(
                row![
                    container(muted("Your picks aren't in the files yet.")).width(Length::Fill),
                    label_button(Some(Icon::Pencil), label).style(theme::btn_primary).on_press_maybe(app.job.is_none().then_some(Message::Respell)),
                ]
                .align_y(Alignment::Center),
            );
        }
        col = col.push(container(found).padding(12).width(Length::Fill).style(theme::muted_box(0.5, theme::R_LG)));
    }

    let modes = Mode::ALL.map(|m| {
        label_button(Some(mode_icon(m)), m.name()).style(theme::btn_segment(p.mode == m)).on_press(Message::NamesOf(m)).into()
    });
    let fields: Vec<FieldChoice> = known::fields(p.mode).map(|field| FieldChoice { field, mode: p.mode }).collect();
    let field = pick_list(fields, Some(FieldChoice { field: p.field, mode: p.mode }), |c| Message::NamesIn(c.field))
        .text_size(13)
        .padding([5, 9])
        .width(170)
        .style(theme::pick)
        .menu_style(theme::pick_menu);
    let find = input("Find a name", &p.search, false).on_input(Message::FindKnown);
    col = col.push(row![Row::with_children(modes), field, find].spacing(8).align_y(Alignment::Center));

    let want = p.search.trim().to_lowercase();
    let names: Vec<(&str, State)> = app.known.list(p.mode, p.field).filter(|(n, _)| n.to_lowercase().contains(&want)).collect();
    let person = PEOPLE.contains(&p.field);
    let list: El = match names.is_empty() {
        true => center(muted("No names here yet")).into(),
        false => vlist(names.len(), p.offset, Message::KnownScrolled, move |i| {
            let (name, state) = names[i];
            let state = match state {
                _ if !person => "",
                State::New if p.found.iter().any(|(wrong, _)| wrong == name) => "pick one above",
                State::New => "not checked",
                State::Right => "right",
                State::Unknown => "not found online",
            };
            row![
                container(line(name.to_string(), BODY)).clip(true).width(Length::Fill),
                muted(state),
                small_icon(Icon::X, "Take it off this list (files stay as they are)", Message::ForgetName(name.to_string())),
            ]
            .spacing(10)
            .height(ROW_H)
            .align_y(Alignment::Center)
            .into()
        }),
    };
    col = col.push(container(list).height(Length::Fill));
    container(col.max_width(760)).center_x(Length::Fill).height(Length::Fill).padding(24).into()
}

// ── Left: names ───────────────────────────────────────────────────────────────

fn names_pane(app: &App) -> El<'_> {
    let chosen = app.editor.chosen();
    let field = FieldChoice { field: app.editor.filter_field, mode: app.editor.mode };
    let head = column![
        row![
            muted("Filter by"),
            pick_list(filters(app.editor.mode), Some(field), |c| Message::FilterBy(c.field))
                .text_size(13)
                .padding([5, 9])
                .width(Length::Fill)
                .menu_height(420.0)
                .style(theme::pick)
                .menu_style(theme::pick_menu),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        input("Find a name", &app.editor.name_search, false).on_input(Message::SearchNames),
    ]
    .spacing(8);

    let list: El = match app.editor.names_shown.is_empty() {
        true => center(muted("Nothing here")).into(),
        false => vlist(app.editor.names_shown.len(), app.names_offset, Message::NamesScrolled, move |i| {
            let (name, n) = &app.editor.names_shown[i];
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
            let ready = app.editor.rename_count > 0;
            let what = if real == 1 { "Rename to".to_string() } else { format!("Replace these {real} names with") };
            let go = ready.then_some(Message::Rename);
            col = col.push(
                container(
                    column![
                        muted(what),
                        column![
                            input("New name", &app.editor.rename_to, false).on_input(Message::RenameTo).on_submit_maybe(go.clone()),
                            matches(app, Typing::Rename),
                        ],
                        label_button(Some(Icon::Pencil), format!("Rename in {}", count(app.editor.rename_count)))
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
    if !app.editor.filters.is_empty() {
        let mut chips = Row::new().spacing(6);
        for (f, chosen) in &app.editor.filters {
            let mut shown: Vec<&str> =
                chosen.iter().take(3).map(|n| if n.is_empty() { "(empty)" } else { n.as_str() }).collect();
            if chosen.len() > 3 {
                shown.push("…");
            }
            let label = format!("{}: {}", app.editor.mode.label(f.0), shown.join(" or "));
            chips = chips.push(
                button(row![text(label).size(SMALL), icon(Icon::X, 11.0)].spacing(6).align_y(Alignment::Center))
                    .padding([4, 10])
                    .style(theme::btn_outline)
                    .on_press(Message::DropFilter(f.0)),
            );
        }
        col = col.push(chips.wrap());
    }
    if app.editor.shown.is_empty() {
        let why = match (app.editor.entries.is_empty(), app.editor.mode) {
            (true, _) => "No music, audiobook or video files in this folder",
            (false, _) if !app.editor.filters.is_empty() || !app.editor.query.is_empty() => "No files match",
            (false, Mode::Music) => "No music here. See the other tabs above.",
            (false, Mode::Video) => "No videos here. See the other tabs above.",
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
        let rows = vlist(app.editor.shown.len(), app.table_offset, Message::TableScrolled, move |i| {
            file_row(app, &app.editor.entries[app.editor.shown[i]], i, &px)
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
    for (i, (f, _)) in columns(app.editor.mode).iter().enumerate() {
        let name = f.label(app.editor.mode);
        let mut r = row![line(name, 13.0).font(theme::SEMIBOLD)].spacing(4).align_y(Alignment::Center);
        if let Some((_, down)) = app.editor.sort.filter(|(s, _)| Col::Of(*s) == *f) {
            r = r.push(icon(if down { Icon::ChevronDown } else { Icon::ChevronUp }, 12.0).color(k.primary));
        }
        let b = button(r.height(Length::Fill)).padding(0).width(Length::Fill).height(Length::Fill).style(|_, s| {
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            let k = theme::t();
            button::Style { text_color: if hovered { k.primary } else { k.foreground }, ..Default::default() }
        });
        let sort = match f {
            Col::FileName => Message::SortByName,
            Col::Of(f) => Message::SortBy(*f),
        };
        let mut cell = row![container(b.on_press(sort)).clip(true).width(Length::Fill)];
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
    for ((f, _), w) in columns(app.editor.mode).iter().zip(px) {
        let s = f.text(e);
        let video = app.editor.mode == Mode::Video;
        let cell: El = match (*f, s.is_empty()) {
            (Col::FileName, _) | (Col::Of(Field::Title), _) if e.error.is_some() && (*f == Col::FileName || !video) => row![
                icon(Icon::CircleAlert, 13.0).color(k.destructive),
                line(e.file_name(), BODY).color(k.muted_fg),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into(),
            // No title: show which file it is.
            (Col::Of(Field::Title), true) if !video => line(e.file_name(), BODY).color(k.muted_fg).into(),
            (Col::FileName, _) => line(s, BODY).into(),
            (Col::Of(Field::Title), false) if !video => line(s, BODY).into(),
            _ => line(s, 13.0).color(theme::a(k.foreground, 0.75)).into(),
        };
        let inner = container(cell).clip(true).width(Length::Fill);
        r = r.push(container(inner).padding(Padding::ZERO.right(GRIP)).width(*w));
    }
    let menu_on = app.menu.as_ref().is_some_and(|(p, _)| *p == e.path);
    let b = button(r)
        .padding([0.0, CELL_PAD])
        .height(ROW_H - 2.0)
        .style(theme::btn_file(menu_on || app.editor.selected.contains(&e.path), i % 2 == 1))
        .on_press(Message::RowClicked(i));
    mouse_area(b).on_right_press(Message::RowMenu(e.path.clone())).into()
}

/// The right-click menu of a file: play it, or select the files that share
/// one of its tags with it.
fn row_menu<'a>(app: &'a App, path: &'a std::path::Path, at: iced::Point) -> El<'a> {
    const W: f32 = 300.0;
    responsive(move |size| {
        let (list, tall) = menu_list(app, path);
        let tall = tall.min(size.height - 16.0);
        let (x, y) = (at.x.min(size.width - W - 8.0).max(8.0), at.y.min(size.height - tall - 8.0).max(8.0));
        let menu = container(list).padding(4).width(W).height(tall).style(theme::dialog);
        let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill)).on_press(Message::CloseMenu).on_right_press(Message::CloseMenu);
        stack![backdrop, container(opaque(menu)).padding(Padding { top: y, left: x, right: 0.0, bottom: 0.0 })].into()
    })
    .into()
}

/// The menu's items, and how tall they are.
fn menu_list<'a>(app: &'a App, path: &'a std::path::Path) -> (El<'a>, f32) {
    const ITEM: f32 = 28.0;
    let k = theme::t();
    let mode = app.editor.mode;
    let item = |label: &str, value: String, msg: Message| -> El<'a> {
        let r = row![
            container(line(label.to_string(), 13.0).color(k.muted_fg)).width(104).clip(true),
            container(line(value, 13.0)).width(Length::Fill).clip(true),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        button(r).padding([0, 9]).height(ITEM).width(Length::Fill).style(theme::btn_row(false)).on_press(msg).into()
    };
    let mut col = Column::new().spacing(1);
    let mut rows = 2.0;
    if mode != Mode::Video && crate::player::can_play(path) {
        let play = row![icon(Icon::Play, 13.0), line("Play", 13.0)].spacing(8).align_y(Alignment::Center);
        col = col.push(button(play).padding([0, 9]).height(ITEM).width(Length::Fill).style(theme::btn_row(false)).on_press(Message::PlayOnly(path.to_path_buf())));
        rows += 1.0;
    }
    let values = app.editor.values_of(path);
    if !values.is_empty() {
        col = col.push(container(muted("Show and select all with the same")).padding(Padding::new(9.0).top(8.0).bottom(4.0)));
    }
    for (f, v) in values {
        col = col.push(item(mode.label(f), v.clone(), Message::SelectSame(f, v)));
        rows += 1.0;
    }
    col = col.push(container(muted("Ctrl+click adds to what is shown.")).padding(Padding::new(9.0).top(6.0).bottom(2.0)));
    col = col.push(item("Select all", count(app.editor.shown.len()), Message::SelectAll));
    (scrollable(col).direction(vscroll()).into(), rows * (ITEM + 1.0) + 40.0)
}

// ── Right: the form ───────────────────────────────────────────────────────────

fn form_pane(app: &App) -> El<'_> {
    let n = app.editor.selected.len();
    let k = theme::t();
    let mut targets = app.editor.targets();
    let Some(first) = targets.next() else {
        let help = column![
            text("Select files to edit them").size(BODY).font(theme::MEDIUM),
            muted("Ctrl+click adds a file, Shift+click a range."),
            label_button(None, format!("Select all {}", count(app.editor.shown.len())))
                .style(theme::btn_outline)
                .on_press_maybe((!app.editor.shown.is_empty()).then_some(Message::SelectAll)),
        ]
        .spacing(10)
        .align_x(Alignment::Center);
        return container(center(help)).width(FORM_W).style(theme::sidebar).into();
    };

    // Name and player stay in sight above the scrolling fields.
    let mut top = Column::new().spacing(6).width(Length::Fill).padding(Padding::new(14.0).bottom(0));
    let mut col = Column::new().spacing(10);
    let heading = if n == 1 { first.file_name() } else { format!("{} selected", count(n)) };
    top = top.push(text(heading).size(BODY).font(theme::SEMIBOLD).wrapping(text::Wrapping::WordOrGlyph));
    if let Some(e) = &first.error {
        col = col.push(text(format!("Can't read this file's tags: {e}")).size(SMALL).color(k.destructive));
        if n == 1 && first.repairable {
            let b = label_button(Some(Icon::Wrench), "Repair").style(theme::btn_outline).on_press(Message::Repair(first.path.clone()));
            col = col.push(b);
        }
        if n == 1 {
            return container(column![top, col.padding(14)]).width(FORM_W).height(Length::Fill).style(theme::sidebar).into();
        }
    }
    if let Some(s) = suggestions(app, n) {
        col = col.push(s);
    }
    col = col.push(cover(app));
    if let Some(bar) = listen(app, n) {
        top = top.push(bar);
    }
    if let Some(stem) = app.editor.file_stem() {
        col = col.push(file_name(app, stem));
    }
    if let Some(what) = app.editor.suggested() {
        col = col.push(label_button(Some(Icon::ListOrdered), what).style(theme::btn_outline).on_press(Message::Episodes(Some(Fill::default()))));
    }

    // With several files, title and number are per file (below).
    let own = |f: &Field| n > 1 && (*f == Field::Title || *f == app.editor.mode.number());
    let mut numbers = Vec::new();
    for f in app.editor.mode.main().iter().copied().filter(|f| !own(f)) {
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
    if app.editor.mode == Mode::Video {
        col = col.push(tracks(app));
    }
    let arrow = if app.more { Icon::ChevronDown } else { Icon::ChevronRight };
    let changed = app.editor.mode.more().filter(|f| app.editor.edits.contains_key(&FieldOrder(*f))).count();
    let label = if changed > 0 && !app.more { format!("More fields ({changed} changed)") } else { "More fields".into() };
    col = col.push(label_button(Some(arrow), label).style(theme::btn_ghost).on_press(Message::ToggleMore));
    if app.more {
        for f in app.editor.mode.more() {
            col = col.push(field(app, f));
        }
    }
    if n > 1 {
        col = col.push(per_file(app, n));
    }

    let body = scrollable(col.padding(Padding::new(14.0).right(18))).direction(vscroll()).style(theme::scroll);
    let mut foot = Row::new().spacing(8).padding([10, 14]);
    let dirty = app.editor.dirty();
    let extra = if app.editor.cover_edit.is_some() { app.editor.album_mates().len() } else { 0 };
    foot = foot.push(
        label_button(Some(Icon::Check), format!("Save {}", count(n + extra)))
            .style(theme::btn_primary)
            .on_press_maybe(dirty.then_some(Message::Save)),
    );
    if dirty {
        foot = foot.push(label_button(None, "Discard").style(theme::btn_ghost).on_press(Message::Discard));
    }
    let mut bottom = Column::new();
    if app.editor.mode == Mode::Video {
        let n = app.editor.following();
        if n > 0 {
            let label = match n {
                1 => "Change the title in 1 audio or subtitle name too".to_string(),
                n => format!("Change the title in {n} track names too"),
            };
            let b = checkbox(app.editor.tracks_follow).label(label).on_toggle(Message::TracksFollow).size(16).text_size(SMALL);
            bottom = bottom.push(container(b).padding(Padding::new(14.0).bottom(0)));
        }
        bottom = bottom.push(save_choice(app));
    }
    container(column![top, body.height(Length::Fill), bottom.push(foot)]).width(FORM_W).style(theme::sidebar).into()
}

/// Hear what the file is: play / pause, position, time. With several files,
/// each has its own button in the list below; the bar shows the one that plays.
fn listen(app: &App, n: usize) -> Option<El<'_>> {
    let now = app.player.now();
    let first = app.editor.targets().next()?;
    // (With several, it plays the first unless one of the list below plays.)
    if app.editor.mode == Mode::Video {
        return None;
    }
    let path = now.path.clone().unwrap_or_else(|| first.path.clone());
    if !crate::player::can_play(&path) {
        return Some(muted("Opus files can't be played here yet.").into());
    }
    let length = now.length.map_or(0.0, |d| d.as_secs_f32());
    let at = app.listen_to.unwrap_or(now.position.as_secs_f32()).min(length.max(now.position.as_secs_f32()));
    let bar: El = match length > 0.0 {
        true => slider(0.0..=length, at, Message::ListenTo).step(0.5_f32).on_release(Message::ListenFrom).style(theme::slider).into(),
        false => space().width(Length::Fill).into(),
    };
    let time = match length > 0.0 {
        true => format!("{} / {}", clock(at), clock(length)),
        false if now.playing => clock(at),
        false => "Listen".into(),
    };
    let play = play_button(&now, path.clone());
    let volume = app.player.volume();
    let speaker = icon(if volume > 0.0 { Icon::Volume2 } else { Icon::VolumeX }, 14.0).color(theme::t().muted_fg);
    let loud = slider(0.0..=1.0, volume, Message::Volume).step(0.02_f32).on_release(Message::VolumeSet).style(theme::slider).width(60);
    let controls = match now.path.is_some() {
        true => row![play, bar, muted(time), speaker, loud],
        false => row![play, muted(time), space().width(Length::Fill), speaker, loud],
    };
    let controls = controls.spacing(8).align_y(Alignment::Center);
    let mut col = column![controls].spacing(2);
    if n > 1 {
        col = col.push(container(line(folder_name(&path), SMALL).color(theme::t().muted_fg)).clip(true));
    }
    if let Some(e) = now.error {
        col = col.push(text(e).size(SMALL).color(theme::t().destructive));
    }
    Some(col.into())
}

fn play_button<'a>(now: &crate::player::Now, path: std::path::PathBuf) -> El<'a> {
    match now.playing && now.path.as_ref() == Some(&path) {
        true => icon_button(Icon::Pause, "Pause (Space)", Message::Listen(path)),
        false => icon_button(Icon::Play, "Play (Space)", Message::Listen(path)),
    }
}

fn clock(seconds: f32) -> String {
    let s = seconds as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

fn file_name(app: &App, stem: String) -> El<'_> {
    let mut head = row![muted("File name"), space().width(Length::Fill)].align_y(Alignment::Center).height(20);
    if app.editor.title_file().is_some() {
        head = head.push(small_icon(Icon::Pencil, "Same as the title", Message::FileFromTitle));
    }
    let edited = app.editor.file_edit.is_some();
    if edited {
        head = head.push(small_icon(Icon::RotateCcw, "Undo this edit", Message::EditFileName(stem.clone())));
    }
    let ext = app.editor.targets().next().and_then(|e| e.path.extension()).map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let value = app.editor.file_edit.as_deref().unwrap_or(&stem);
    let field = input("", value, edited).on_input(Message::EditFileName).on_submit(Message::Save);
    column![head, row![field, muted(ext)].spacing(6).align_y(Alignment::Center)].spacing(2).into()
}

fn field(app: &App, f: Field) -> El<'_> {
    let edit = app.editor.edits.get(&FieldOrder(f));
    let base = app.editor.shared(f);
    let edited = app.editor.is_edited(f);
    let hint = match (&base, edit) {
        (_, Some(e)) if e.is_empty() => "Will be cleared",
        (Shared::Mixed, _) => "Different values",
        _ if app.editor.rows_differ(f) => "Different values",
        _ => "",
    };
    let mut head = row![muted(app.editor.mode.label(f))].align_y(Alignment::Center).height(20);
    head = head.push(space().width(Length::Fill));
    if f == Field::Title && app.editor.file_title().is_some() {
        head = head.push(small_icon(Icon::FilePen, "Same as the file name", Message::TitleFromFile));
    }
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
            (None, Shared::Same(s)) if !app.editor.rows_differ(f) => s.as_str(),
            (None, _) => "",
        };
        let list_hint = if hint.is_empty() && f.kind() == Kind::List { "Separate names with ;" } else { hint };
        let i = input(list_hint, value, edited).on_input(move |s| Message::Edit(f, s)).on_submit(Message::Save);
        column![i, matches(app, Typing::Form(f))].into()
    };
    column![head, control].spacing(2).width(Length::Fill).into()
}

/// Known names for what is being typed in this field.
fn matches(app: &App, of: Typing) -> El<'_> {
    let Some((_, list)) = app.matches.as_ref().filter(|(t, _)| *t == of) else { return Column::new().into() };
    let rows = list.iter().map(|n| {
        button(container(line(n.as_str(), 13.0)).clip(true))
            .padding([4, 9])
            .width(Length::Fill)
            .style(theme::btn_row(false))
            .on_press(Message::UseName(n.clone()))
            .into()
    });
    container(Column::with_children(rows)).padding(3).width(Length::Fill).style(theme::muted_box(0.8, theme::R_MD)).into()
}

/// Tags that look wrong: take the suggestion, or say it's right.
fn suggestions(app: &App, selected: usize) -> Option<El<'_>> {
    const SHOWN: usize = 6;
    let k = theme::t();
    let list = app.suggestions();
    let all = list.len();
    if all == 0 {
        return None;
    }
    let mut head = row![icon(Icon::Sparkles, 13.0).color(k.primary), text("Suggestions").size(13).font(theme::MEDIUM)];
    head = head.push(space().width(Length::Fill));
    if all > 1 {
        let b = button(text(format!("Use all {all}")).size(SMALL)).padding([2, 8]).style(theme::btn_ghost);
        head = head.push(b.on_press(Message::AcceptAll));
    }
    let mut col = column![head.spacing(6).align_y(Alignment::Center).height(22)].spacing(8);
    for s in list.into_iter().take(SHOWN) {
        let field = s.track.as_ref().map_or(app.editor.mode.label(s.field), |(_, name)| name.as_str());
        let mut what = format!("{field}: {}", s.why.label());
        if selected > 1 {
            what = format!("{what}, {}", count(s.files.len()));
        }
        let from = if s.from.is_empty() { "(empty)".to_string() } else { s.from.clone() };
        let value = |s| text(s).size(13).wrapping(text::Wrapping::WordOrGlyph);
        col = col.push(
            row![
                column![muted(what), value(from).color(k.muted_fg), value(s.to.clone())].spacing(1).width(Length::Fill),
                small_icon(Icon::Check, "Use the lower one", Message::Accept(s.clone())),
                small_icon(Icon::X, "It's right as it is", Message::KeepTag(s.clone())),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    if all > SHOWN {
        col = col.push(muted(format!("and {} more", all - SHOWN)));
    }
    Some(container(col).padding(10).width(Length::Fill).style(theme::muted_box(0.5, theme::R_LG)).into())
}

fn small_icon<'a>(i: Icon, tip: &'a str, msg: Message) -> El<'a> {
    let b = button(center(icon(i, 12.0))).width(20).height(20).padding(0).style(theme::btn_ghost).on_press(msg);
    tooltip(b, container(text(tip).size(SMALL)).padding([4, 8]).style(theme::tooltip), tooltip::Position::Left).into()
}

fn cover(app: &App) -> El<'_> {
    /// The picture is as wide as the form; tall ones end here.
    const HEIGHT: f32 = 270.0;
    let k = theme::t();
    let shown = app.shown_cover();
    let state = match &app.editor.cover_edit {
        Some(CoverEdit::Set(_)) => "New cover",
        Some(CoverEdit::Remove) => "Will be removed",
        None if app.covers_differ => "Covers differ",
        None if app.cover.is_none() => "No cover",
        None => "",
    };
    let art: El = match shown {
        Some(h) => {
            let art = center(image(h.clone()).width(Length::Fill).height(HEIGHT).content_fit(ContentFit::Contain));
            let art = container(art).height(HEIGHT).style(theme::muted_box(0.6, theme::R_MD));
            let art = mouse_area(art).on_double_click(Message::Enlarge(true)).interaction(iced::mouse::Interaction::Pointer);
            tip(art, "Double-click to enlarge", tooltip::Position::Left)
        }
        None => container(center(icon(Icon::ImageOff, 24.0).color(k.muted_fg)))
            .height(110)
            .style(theme::muted_box(0.6, theme::R_MD))
            .into(),
    };
    let mut tools = row![
        icon_button(Icon::Search, "Find online", Message::OpenOnline),
        icon_button(Icon::Link, "From a link", Message::OpenLink),
        icon_button(Icon::FolderOpen, "From a file", Message::PickCover),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    // (Different covers have no one picture to crop.)
    if shown.is_some() && (app.editor.cover_edit.is_some() || !app.covers_differ) {
        tools = tools.push(icon_button(Icon::Crop, "Crop", Message::OpenCrop));
    }
    if app.editor.cover_edit.is_some() {
        tools = tools.push(icon_button(Icon::RotateCcw, "Keep the old cover", Message::RevertCover));
    } else if app.cover.is_some() || app.covers_differ {
        tools = tools.push(icon_button(Icon::Trash2, "Remove", Message::RemoveCover));
    }
    tools = tools.push(space().width(Length::Fill)).push(muted(state));
    let mut col = column![art, tools].spacing(6);
    if app.editor.cover_edit.is_some() && app.editor.mode != Mode::Video {
        col = col.push(
            checkbox(app.editor.whole_album)
                .label(if app.editor.mode == Mode::Books { "Whole book" } else { "Whole album" })
                .on_toggle(Message::WholeAlbum)
                .size(16)
                .text_size(SMALL),
        );
    }
    col.into()
}

/// The cover as large as the window allows; a click closes it.
fn enlarged(cover: &image::Handle) -> El<'_> {
    let art = image(cover.clone()).width(Length::Fill).height(Length::Fill).content_fit(ContentFit::Contain);
    let close = icon_button(Icon::X, "Close", Message::Enlarge(false));
    let close = container(container(close).style(theme::dialog)).width(Length::Fill).align_x(Alignment::End).padding(12);
    opaque(stack![
        mouse_area(container(art).padding(32).style(theme::backdrop(0.8)))
            .on_press(Message::Enlarge(false))
            .interaction(iced::mouse::Interaction::Pointer),
        close,
    ])
}

fn crop_dialog<'a>(app: &'a App, c: &'a Cropping) -> El<'a> {
    let shapes = Row::with_children(Shape::of(app.editor.mode).iter().map(|s| {
        let on = c.ready.as_ref().is_some_and(|(_, c)| c.shape == *s);
        label_button(None, s.label()).style(theme::btn_segment(on)).on_press(Message::CropShape(*s)).into()
    }));
    let area = match &c.ready {
        Some((picture, crop)) => center(crop::view(picture, crop)),
        None => center(muted(if c.error.is_some() { "" } else { "Loading…" })),
    };
    let state = match (&c.error, &c.ready) {
        (Some(e), _) => text(e.as_str()).size(SMALL).color(theme::t().destructive),
        (_, Some((_, c))) => {
            let (_, _, w, h) = c.pixels();
            muted(format!("{w} × {h} pixels"))
        }
        _ => muted(""),
    };
    let ready = c.ready.is_some() && !c.busy;
    wide_dialog(
        crop::MOST.width + 36.0,
        "Crop the cover",
        column![
            row![
                shapes.spacing(4),
                container(muted("Drag the box, its sides or corners.")).width(Length::Fill).align_x(Alignment::End),
            ]
            .align_y(Alignment::Center),
            area.height(crop::MOST.height),
        ]
        .spacing(12)
        .into(),
        row![
            container(state).width(Length::Fill),
            label_button(None, "Whole picture").style(theme::btn_outline).on_press_maybe(ready.then_some(Message::CropWhole)),
            label_button(None, "Cancel").style(theme::btn_ghost).on_press(Message::CloseCrop),
            label_button(Some(Icon::Crop), if c.busy { "Cropping…" } else { "Crop" })
                .style(theme::btn_primary)
                .on_press_maybe(ready.then_some(Message::ApplyCrop)),
        ]
        .align_y(Alignment::Center),
    )
}

/// Names of the picture, audio and subtitle tracks.
fn tracks(app: &App) -> El<'_> {
    let mut col = column![text("Video, audio and subtitle names").size(BODY).font(theme::MEDIUM)].spacing(8);
    let Some(list) = app.editor.tracks() else {
        return col.push(muted("These videos don't have the same tracks. Select one, or similar ones, to name them.")).into();
    };
    if list.is_empty() {
        return col.push(muted("No tracks")).into();
    }
    let mut numbers = Numbers::default();
    for (t, name) in list {
        let mut label = numbers.label(t.kind);
        for part in [&t.language, &t.codec] {
            if !part.is_empty() {
                label += &format!("  ·  {part}");
            }
        }
        let edit = app.editor.track_edits.get(&t.id);
        let hint = if name.is_none() { "Different names" } else { "No name" };
        let follows = if edit.is_none() { app.editor.followed_name(t.id) } else { None };
        let edited = edit.is_some() || follows.is_some();
        let value = edit.cloned().or(follows).or(name).unwrap_or_default();
        let id = t.id;
        let field = input(hint, &value, edited).on_input(move |s| Message::EditTrack(id, s)).on_submit(Message::Save);
        col = col.push(column![container(line(label, SMALL).color(theme::t().muted_fg)).clip(true), field].spacing(4));
    }
    col.into()
}

/// How videos are saved: the user knows best what their disk and files need.
fn save_choice(app: &App) -> El<'_> {
    let direct = app.settings.video_direct;
    let option = |on: bool, label: &'static str| {
        label_button(None, label)
            .style(theme::btn_segment(direct == on))
            .on_press_maybe((direct != on).then_some(Message::SaveDirectly(on)))
    };
    let largest = app.editor.targets().map(Entry::size).max().unwrap_or(0);
    let what = match direct {
        true => "Only the tags are written, in the video itself: fast, no extra space. If saving is cut off, the old tags are put back at the next start.".to_string(),
        false => format!(
            "Writes a copy, checks it, then replaces the video. Safest; needs {} free while saving, one video at a time.",
            size(largest)
        ),
    };
    column![
        row![muted("Save"), option(false, "Through a copy"), option(true, "Directly")].spacing(6).align_y(Alignment::Center),
        muted(what),
    ]
    .spacing(6)
    .padding(Padding::new(14.0).bottom(0))
    .into()
}

/// Number and title of each selected file.
fn per_file(app: &App, n: usize) -> El<'_> {
    let what = match app.editor.mode {
        Mode::Music => "Songs",
        Mode::Books => "Chapters",
        Mode::Video => "Episodes and titles",
    };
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
    let now = app.player.now();
    for e in app.editor.targets() {
        let cell = |f: Field, hint: String| {
            let edit = app.editor.row_edits.get(&(e.path.clone(), FieldOrder(f)));
            let value = edit.cloned().unwrap_or_else(|| names::to_text(&e.tags.get(f)));
            let path = e.path.clone();
            input(&hint, &value, edit.is_some())
                .on_input(move |s| Message::EditRow(path.clone(), f, s))
                .on_submit(Message::Save)
        };
        let fields = row![cell(app.editor.mode.number(), "#".into()).width(48), cell(Field::Title, "No title".into())].spacing(6);
        let name = container(line(e.file_name(), SMALL).color(theme::t().muted_fg)).clip(true).width(Length::Fill);
        let mut head = row![name].align_y(Alignment::Center);
        if app.editor.mode != Mode::Video && crate::player::can_play(&e.path) {
            head = head.push(play_button(&now, e.path.clone()));
        }
        col = col.push(column![head, fields].spacing(1));
    }
    col.into()
}

// ── Dialogs ───────────────────────────────────────────────────────────────────

fn dialog<'a>(title: &'a str, body: El<'a>, buttons: Row<'a, Message>) -> El<'a> {
    wide_dialog(460.0, title, body, buttons)
}

fn wide_dialog<'a>(width: f32, title: &'a str, body: El<'a>, buttons: Row<'a, Message>) -> El<'a> {
    let card = column![text(title).size(BODY).font(theme::SEMIBOLD), body, buttons.spacing(8)].spacing(14);
    let card = container(card).padding(18).width(width).style(theme::dialog);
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

/// What the files' names say, to be confirmed: old titles are struck out by
/// new ones.
fn episodes_dialog(app: &App, fill: Fill) -> El<'_> {
    let k = theme::t();
    let plan = app.editor.plan_episodes(fill);
    let choice = app.editor.episode_titles().into_iter().map(|(t, label)| {
        label_button(None, label).style(theme::btn_segment(t == fill.titles)).on_press(Message::Episodes(Some(Fill { titles: t, ..fill }))).into()
    });
    let n = plan.len();
    let rows = plan.into_iter().take(MAX_ROWS).map(|p| {
        let part = |l: &str, s: &str| if s.is_empty() { String::new() } else { format!("{l} {s}") };
        let about = [p.show.clone(), part("Season", &p.season), part("Episode", &p.episode), part("Year", &p.year)];
        let about = about.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
        let cut = |e: El<'static>| container(e).clip(true).width(Length::Fill);
        let same = p.title == p.old_title;
        let old = match (same, p.old_title.is_empty()) {
            (true, _) => "Title stays".to_string(),
            (_, true) => "No title now".into(),
            _ => format!("Now: {}", p.old_title),
        };
        let title = if p.title.is_empty() { "No title".to_string() } else { p.title };
        let tracks = (!p.tracks.is_empty()).then(|| cut(line(format!("Tracks: {}", p.tracks.join(", ")), SMALL).color(k.muted_fg).into()));
        column![
            cut(line(folder_name(&p.path), SMALL).color(k.muted_fg).into()),
            row![cut(line(title, BODY).font(theme::MEDIUM).into()), cut(line(about, 13.0).into())].spacing(12),
            cut(line(old, SMALL).color(k.muted_fg).into()),
        ]
        .push(tracks)
        .spacing(2)
        .into()
    });
    let list = Column::with_children(rows).spacing(12).padding(Padding::ZERO.right(SCROLL_PAD));
    let body = column![
        row![muted("Title")].extend(choice).spacing(6).align_y(Alignment::Center),
        container(scrollable(list).direction(vscroll()).style(theme::scroll).width(Length::Fill)).max_height(400),
        checkbox(fill.tracks && fill.titles != Titles::Keep)
            .label("The title in the track names too")
            .on_toggle_maybe((fill.titles != Titles::Keep).then_some(move |on| Message::Episodes(Some(Fill { tracks: on, ..fill }))))
            .size(16)
            .text_size(SMALL),
        muted("From the names of the files and their folders. Nothing is saved until you press Save."),
    ];
    wide_dialog(
        720.0,
        "Suggested titles",
        body.spacing(12).into(),
        row![
            label_button(Some(Icon::Check), format!("Fill in {}", count(n))).style(theme::btn_primary).on_press(Message::UseEpisodes),
            label_button(None, "Cancel").style(theme::btn_ghost).on_press(Message::Episodes(None)),
        ],
    )
}

fn folders_dialog(app: &App) -> El<'_> {
    wide_dialog(
        640.0,
        "Open a folder",
        folder_list(app, app.editor.mode),
        row![
            space().width(Length::Fill),
            label_button(None, "Cancel").style(theme::btn_ghost).on_press(Message::ShowFolders(false)),
        ],
    )
}

fn rename_dialog<'a>(app: &'a App, r: &'a Renaming) -> El<'a> {
    let k = theme::t();
    let n = r.files.len();
    let mut body = column![
        muted("New name, with # for each digit of the number"),
        input("Chapter ###", &r.pattern, false).on_input(Message::RenamePattern),
        muted("The chapter title becomes the same as the new name, and the chapter number is saved too."),
    ]
    .spacing(6);
    if r.books > 1 {
        let warn = format!("These files are from {} different books, but all get the same name.", r.books);
        body = body.push(text(warn).size(SMALL).color(k.destructive));
    }
    let cell = |s: String| container(line(s, 13.0)).clip(true).width(Length::Fill);
    let head = row![
        container(line("Number", 13.0).font(theme::SEMIBOLD)).width(70),
        container(line("Now", 13.0).font(theme::SEMIBOLD)).width(Length::Fill),
        container(line("New name", 13.0).font(theme::SEMIBOLD)).width(Length::Fill),
        space().width(20.0 + SCROLL_PAD),
    ];
    let head = container(head.spacing(10).align_y(Alignment::Center)).padding([7.0, CELL_PAD]).style(theme::table_head);
    let rows = vlist(n, app.rename_offset, Message::RenameScrolled, move |i| {
        let (path, number) = &r.files[i];
        let to = match r.to.get(i) {
            Some(Ok(p)) => cell(folder_name(p)),
            Some(Err(e)) => container(line(e.as_str(), 13.0).color(k.destructive)).clip(true).width(Length::Fill),
            None => cell(String::new()),
        };
        let number = input("?", number, false).padding([3, 8]).on_input(move |s| Message::RenameNumber(i, s)).width(70);
        let skip = small_icon(Icon::X, "Leave this file as it is", Message::RenameSkip(i));
        let r = row![number, cell(folder_name(path)), to, skip];
        r.spacing(10).height(ROW_H).align_y(Alignment::Center).padding([0.0, CELL_PAD]).into()
    });
    body = body.push(space().height(4)).push(head).push(container(rows).height(340));
    let state = match (&r.error, r.problems()) {
        (Some(e), _) => text(e.as_str()).size(SMALL).color(k.destructive),
        (_, 0) => muted("Undo brings the old names and tags back."),
        (_, p) => text(format!("{} need another number, or leave them out with ×", count(p))).size(SMALL).color(k.destructive),
    };
    let go = (r.ready() && app.job.is_none()).then_some(Message::RenameFiles);
    wide_dialog(
        860.0,
        "Rename files",
        body.into(),
        row![
            container(state).width(Length::Fill),
            label_button(None, "Cancel").style(theme::btn_ghost).on_press(Message::CloseRename),
            label_button(Some(Icon::FilePen), format!("Rename {}", count(n))).style(theme::btn_primary).on_press_maybe(go),
        ]
        .align_y(Alignment::Center),
    )
}

fn link_dialog(o: &Online) -> El<'_> {
    let busy = o.found.is_none();
    let state = match &o.error {
        Some(e) => text(e.as_str()).size(SMALL).color(theme::t().destructive),
        None if busy => muted("Loading…"),
        None => muted("The link of a picture, or of a page that shows one. It is saved when you press Save."),
    };
    let ready = (!busy && !o.title.trim().is_empty()).then_some(Message::OnlineSearch);
    let field = input("https://…", &o.title, false).id(crate::app::LINK_FIELD).on_input(Message::OnlineTitle).on_submit_maybe(ready.clone());
    dialog(
        "Picture from a link",
        column![field, state].spacing(8).into(),
        row![
            label_button(None, "Use picture").style(theme::btn_primary).on_press_maybe(ready),
            label_button(None, "Cancel").style(theme::btn_ghost).on_press(Message::CloseOnline),
        ],
    )
}

fn online_dialog<'a>(app: &'a App, o: &'a Online) -> El<'a> {
    if o.link {
        return link_dialog(o);
    }
    let k = theme::t();
    let labelled = |l: &'static str, i: El<'a>, w: Length| column![muted(l), i].spacing(4).width(w);
    let title = input("Name", &o.title, false)
        .on_input(Message::OnlineTitle)
        .on_submit(Message::OnlineSearch);
    let by = input("", &o.by, false).on_input(Message::OnlineBy).on_submit(Message::OnlineSearch);
    let what = if app.editor.mode == Mode::Video { "Movie or show" } else { app.editor.mode.label(Field::Album) };
    let go = label_button(Some(Icon::Search), "Search").style(theme::btn_primary);
    let mut search = row![
        labelled(what, title.into(), Length::FillPortion(3)),
        labelled(online::by_label(app.editor.mode), by.into(), Length::FillPortion(2)),
    ];
    if app.editor.mode != Mode::Video {
        let year = input("Any", &o.year, false).on_input(Message::OnlineYear).on_submit(Message::OnlineSearch);
        search = search.push(labelled("Year", year.into(), Length::Fixed(70.0)));
    }
    let search = search
        .push(labelled(
            "Language",
            pick_list(online::Language::ALL, Some(app.settings.cover_language), Message::OnlineLanguage)
                .text_size(13)
                .padding([6, 9])
                .width(Length::Fill)
                .style(theme::pick)
                .menu_style(theme::pick_menu)
                .into(),
            Length::Fixed(140.0),
        ))
        .push(go.on_press_maybe((!o.title.trim().is_empty()).then_some(Message::OnlineSearch)))
        .spacing(10)
        .align_y(Alignment::End);

    let results: El = match &o.found {
        None => center(muted("Searching…")).into(),
        Some(l) if l.is_empty() => center(muted(match o.error.is_some() {
            true => "",
            false if app.editor.mode == Mode::Video => "Nothing found. Try a shorter name, or its IMDb ID (tt and a number).",
            false => "Nothing found. Try a shorter name.",
        }))
        .into(),
        Some(l) => match o.chosen.and_then(|c| l.get(c)) {
            None => choice_list(l),
            Some(c) => choice_pictures(app, o, c),
        },
    };
    let state = match &o.error {
        Some(e) => text(e.as_str()).size(SMALL).color(k.destructive),
        None if o.chosen.is_some() => muted("Click a picture to use it. It is saved when you press Save."),
        None if app.editor.mode == Mode::Video => muted("Click the right one. Not there? Type its IMDb ID (tt…) as the name."),
        None => muted("Click the right one. Only then are its pictures loaded."),
    };
    let mut body = column![search].spacing(12);
    if app.editor.mode == Mode::Video {
        let have = !app.settings.tmdb_key.is_empty();
        let key: El = if have {
            row![
                container(muted("Your TMDB key is used. This product uses the TMDB API but is not endorsed or certified by TMDB.")).width(Length::Fill),
                label_button(None, "Remove key").style(theme::btn_ghost).on_press(Message::SaveKey(String::new())),
            ]
            .align_y(Alignment::Center)
            .into()
        } else {
            let save = (!o.key.trim().is_empty()).then(|| Message::SaveKey(o.key.clone()));
            let field = input("TMDB key", &o.key, false).secure(true).on_input(Message::OnlineKey);
            row![
                container(muted("For large posters of nearly every movie, make a free key at themoviedb.org (Settings, API) and paste it here."))
                    .width(Length::FillPortion(3)),
                field.on_submit_maybe(save.clone()).width(Length::FillPortion(2)),
                label_button(None, "Use").style(theme::btn_outline).on_press_maybe(save),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
        };
        body = body.push(key);
    }
    wide_dialog(
        820.0,
        if app.editor.mode == Mode::Video { "Find a poster online" } else { "Find a cover online" },
        body.push(container(results).height(400)).into(),
        row![
            container(state).width(Length::Fill),
            label_button(None, "Look in more places")
                .style(theme::btn_outline)
                .on_press_maybe((o.more && o.found.is_some() && o.chosen.is_none()).then_some(Message::OnlineMore)),
            label_button(None, "Cancel").style(theme::btn_ghost).on_press(Message::CloseOnline),
        ]
        .align_y(Alignment::Center),
    )
}

/// What the search found, by name: which one is meant?
fn choice_list(list: &[Choice]) -> El<'_> {
    let k = theme::t();
    let rows = list.iter().enumerate().map(|(i, c)| {
        let names = column![
            container(line(c.title.as_str(), BODY).font(theme::MEDIUM)).clip(true),
            container(line([c.by.as_str(), c.imdb.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  "), SMALL).color(k.muted_fg)).clip(true),
        ];
        let r = row![
            names.spacing(2).width(Length::Fill),
            container(line(c.info.as_str(), 13.0)).clip(true).width(190),
            container(muted(c.source)).width(90),
            icon(Icon::ChevronRight, 14.0).color(k.muted_fg),
        ];
        button(r.spacing(10).align_y(Alignment::Center))
            .padding([7, 10])
            .width(Length::Fill)
            .style(theme::btn_row(false))
            .on_press(Message::OnlineChoose(Some(i)))
            .into()
    });
    let col = Column::with_children(rows).spacing(2).padding(Padding::ZERO.right(SCROLL_PAD));
    scrollable(col).direction(vscroll()).style(theme::scroll).width(Length::Fill).height(Length::Fill).into()
}

/// Its IMDb number, to keep in the comments and, if the settings say so, in the
/// file name for Jellyfin.
fn imdb_line<'a>(app: &'a App, id: &'a str) -> El<'a> {
    let in_name = app.settings.imdb_in_name;
    let kept = app.editor.imdb_kept(id, in_name);
    let both = app.editor.imdb_renames(id, in_name);
    let what = match (kept, both) {
        (true, true) => "It is in the comments and the file name. Saved when you press Save.",
        (true, false) => "It is in the comments. Saved when you press Save.",
        (false, _) => "Says which one this is when several have the same name.",
    };
    let mut r = row![text(format!("IMDb ID  {id}")).size(BODY).font(theme::MEDIUM), container(muted(what)).width(Length::Fill)];
    if !kept {
        let label = if both { "Keep in comments and file name" } else { "Keep in comments" };
        r = r.push(label_button(Some(Icon::FilePen), label).style(theme::btn_outline).on_press(Message::KeepImdb(id.to_string())));
    }
    r = r.push(label_button(None, "Copy").style(theme::btn_ghost).on_press(Message::CopyText(id.to_string())));
    r.spacing(10).align_y(Alignment::Center).into()
}

fn choice_pictures<'a>(app: &'a App, o: &'a Online, c: &'a Choice) -> El<'a> {
    /// Columns, and the height of a picture.
    const TALL: (usize, f32) = (4, 230.0);
    const WIDE: (usize, f32) = (3, 142.0);
    let k = theme::t();
    let head = row![
        icon_button(Icon::ArrowLeft, "Back to the list", Message::OnlineChoose(None)),
        line(c.title.as_str(), BODY).font(theme::SEMIBOLD),
        container(line(format!("{}   {}", c.by, c.info), SMALL).color(k.muted_fg)).clip(true).width(Length::Fill),
    ];
    let cell = |i: Option<&usize>, height: f32| -> El<'a> {
        let Some((i, thumb)) = i.and_then(|i| Some((*i, o.thumbs.get(*i)?))) else { return space().width(Length::Fill).into() };
        let art: El = match thumb {
            Some(Some(h)) => image(h.clone()).width(Length::Fill).height(height).content_fit(ContentFit::Contain).into(),
            Some(None) => center(muted("No picture")).height(height).into(),
            None => center(muted("Loading…")).height(height).into(),
        };
        let mut art = stack![container(art).width(Length::Fill).style(theme::muted_box(0.6, theme::R_SM))];
        if o.picking == Some(i) {
            art = art.push(center(text("Loading…").size(SMALL).color(iced::Color::WHITE)).style(theme::backdrop(0.55)));
        }
        let ready = matches!(thumb, Some(Some(_))) && o.picking.is_none();
        let b = button(art).padding(5).width(Length::Fill).style(theme::btn_row(o.picking == Some(i)));
        b.on_press_maybe(ready.then_some(Message::OnlinePick(i))).into()
    };
    let video = app.editor.mode == Mode::Video;
    let mut grid = Column::new().spacing(8).padding(Padding::ZERO.right(SCROLL_PAD));
    if video && !c.imdb.is_empty() {
        grid = grid.push(imdb_line(app, &c.imdb));
    }
    for (wide, label, (columns, height)) in [(false, "Vertical", TALL), (true, "Horizontal", WIDE)] {
        let these: Vec<usize> = c.pictures.iter().enumerate().filter(|(_, f)| f.wide == wide).map(|(i, _)| i).collect();
        if video && !these.is_empty() {
            grid = grid.push(muted(label));
        }
        for r in 0..these.len().div_ceil(columns) {
            grid = grid.push(Row::with_children((0..columns).map(|n| cell(these.get(r * columns + n), height))).spacing(8));
        }
    }
    if video && c.source == "Wikipedia" && app.settings.tmdb_key.is_empty() {
        grid = grid.push(muted("Horizontal pictures of films come from TMDB, with your own free key (above)."));
    }
    let grid = scrollable(grid).direction(vscroll()).style(theme::scroll).width(Length::Fill).height(Length::Fill);
    column![head.spacing(8).align_y(Alignment::Center), grid].spacing(8).into()
}
