//! Lucide icons (ISC license, https://lucide.dev) from the bundled icon font, so
//! an icon takes the colour of the text around it.

use iced::widget::{text, Text};
use iced::Font;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    ArrowLeft,
    BookHeadphones,
    Check,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    CircleAlert,
    Crop,
    Eraser,
    FilePen,
    Film,
    Folder,
    FolderOpen,
    ImageOff,
    Link,
    ListOrdered,
    Moon,
    Music,
    Pause,
    Pencil,
    Play,
    RotateCcw,
    Search,
    Sparkles,
    SpellCheck,
    Volume2,
    VolumeX,
    Wrench,
    Settings,
    Sun,
    Trash2,
    X,
}

pub fn icon<'a>(i: Icon, size: f32) -> Text<'a> {
    let glyph = match i {
        Icon::ArrowLeft => '\u{e048}',
        Icon::BookHeadphones => '\u{e547}',
        Icon::Check => '\u{e06c}',
        Icon::ChevronDown => '\u{e06d}',
        Icon::ChevronRight => '\u{e06f}',
        Icon::ChevronUp => '\u{e070}',
        Icon::CircleAlert => '\u{e077}',
        Icon::Crop => '\u{e0ab}',
        Icon::Eraser => '\u{e28f}',
        Icon::FilePen => '\u{e320}',
        Icon::Film => '\u{e0d0}',
        Icon::Folder => '\u{e0d7}',
        Icon::FolderOpen => '\u{e247}',
        Icon::ImageOff => '\u{e1c0}',
        Icon::Link => '\u{e103}',
        Icon::ListOrdered => '\u{e1d1}',
        Icon::Moon => '\u{e11e}',
        Icon::Music => '\u{e122}',
        Icon::Pause => '\u{e12e}',
        Icon::Pencil => '\u{e1f9}',
        Icon::Play => '\u{e13c}',
        Icon::RotateCcw => '\u{e148}',
        Icon::Search => '\u{e151}',
        Icon::Sparkles => '\u{e412}',
        Icon::SpellCheck => '\u{e49a}',
        Icon::Volume2 => '\u{e1ab}',
        Icon::VolumeX => '\u{e1ac}',
        Icon::Wrench => '\u{e1b1}',
        Icon::Settings => '\u{e154}',
        Icon::Sun => '\u{e178}',
        Icon::Trash2 => '\u{e18e}',
        Icon::X => '\u{e1b2}',
    };
    text(glyph).font(Font::with_name("lucide")).size(size).line_height(1.0)
}
