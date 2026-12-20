//! Halo Tagsmith — placeholder window. The real editor comes next.

use iced::widget::{center, column, text};
use iced::{Element, Theme};

fn main() -> iced::Result {
    iced::application(|| (), update, view)
        .title("Halo Tagsmith")
        .theme(|_: &()| Theme::Dark)
        .run()
}

#[derive(Debug, Clone)]
enum Message {}

fn update(_: &mut (), message: Message) {
    match message {}
}

fn view(_: &()) -> Element<'_, Message> {
    center(
        column![
            text("Halo Tagsmith").size(32),
            text(format!("v{} — coming soon", env!("CARGO_PKG_VERSION"))),
        ]
        .spacing(8),
    )
    .into()
}
