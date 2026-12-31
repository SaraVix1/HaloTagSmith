//! Halo Tagsmith: a tag editor for music, audiobooks and videos.

// No console window next to the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod crop;
mod form;
mod halo;
mod icons;
mod once;
mod player;
mod pointer;
mod settings;
#[cfg(test)]
mod tests;
mod theme;
mod update;
mod view;

use app::{App, Message};

/// The name of the menu entry (`halo-tagsmith.desktop`) that the Linux packages
/// install. A window has to say it: the desktop finds its icon by it.
#[cfg(any(target_os = "linux", test))]
const APP_ID: &str = "halo-tagsmith";

/// The icon the window itself carries, for Windows and X11.
fn icon() -> Option<iced::window::Icon> {
    let png = image::load_from_memory(include_bytes!("../assets/icons/128x128.png")).ok()?.into_rgba8();
    let (w, h) = png.dimensions();
    iced::window::icon::from_rgba(png.into_raw(), w, h).ok()
}

fn main() -> iced::Result {
    // `halo-tagsmith <folder>` opens that folder.
    let folder = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let folder = folder.map(|f| std::path::absolute(&f).unwrap_or(f));
    let call = once::Call { folder: folder.clone(), version: format!("Halo Tagsmith {}", tagsmith_core::update::Version::this().label()), pass: once::pass() };
    let line = match once::start(&settings::data_dir(), &call) {
        once::Start::First(line) => std::cell::Cell::new(line),
        once::Start::HandedOver => return Ok(()),
    };
    let boot = move || {
        let mut app = App::new(settings::load());
        app.known = settings::load_names();
        app.recover();
        let open = folder.clone().map_or(iced::Task::none(), |f| iced::Task::done(Message::Open(f, None)));
        let look = iced::Task::done(Message::Update(update::Msg::Look(false)));
        let calls = line.take().map_or(iced::Task::none(), |l| l.calls().map(Message::StartedAgain));
        (app, iced::Task::batch([open, look, calls]))
    };
    let mut a = iced::application(boot, App::update, view::view)
        .title(App::title)
        .theme(|_: &App| theme::iced_theme())
        .subscription(App::subscription)
        .default_font(theme::SANS)
        .window(iced::window::Settings {
            size: iced::Size::new(1280.0, 800.0),
            // `Message::CloseWindow` decides: there may be unsaved edits, or
            // files being written. (Set here: `window` replaces all settings.)
            exit_on_close_request: false,
            min_size: Some(iced::Size::new(960.0, 600.0)),
            icon: icon(),
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific { application_id: APP_ID.into(), ..Default::default() },
            ..Default::default()
        });
    for f in theme::FONT_BYTES {
        a = a.font(f);
    }
    a.run()
}
