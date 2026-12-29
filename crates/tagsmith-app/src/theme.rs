//! Colours and widget styles, taken from Halo Music Player's `theme.rs` so the
//! two apps look alike. Styles read [`t()`], the active colours, so everything
//! follows a light / dark switch at once.

use std::sync::atomic::{AtomicBool, Ordering};

use iced::border::Radius;
use iced::font::Weight;
use iced::widget::{button, container, pick_list, scrollable, text_editor, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme};

pub const SANS: Font = Font::with_name("Geist");
pub const MEDIUM: Font = Font { weight: Weight::Medium, ..SANS };
pub const SEMIBOLD: Font = Font { weight: Weight::Semibold, ..SANS };

pub const FONT_BYTES: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../assets/fonts/Geist-Medium.ttf"),
    include_bytes!("../assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../assets/fonts/lucide.ttf"),
];

/// Three text sizes; hierarchy comes from weight.
pub const TITLE: f32 = 20.0;
pub const BODY: f32 = 14.0;
pub const SMALL: f32 = 12.0;

/// Radii: small things, controls, surfaces.
pub const R_SM: f32 = 6.0;
pub const R_MD: f32 = 8.0;
pub const R_LG: f32 = 12.0;

pub const fn hex(rgb: u32) -> Color {
    Color::from_rgb8(
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
    )
}

/// `color / alpha` (Tailwind opacity modifier).
pub fn a(c: Color, alpha: f32) -> Color {
    Color { a: c.a * alpha, ..c }
}

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub dark: bool,
    pub background: Color,
    pub foreground: Color,
    pub popover: Color,
    pub popover_fg: Color,
    pub primary: Color,
    pub primary_fg: Color,
    pub secondary: Color,
    pub secondary_fg: Color,
    pub muted: Color,
    pub muted_fg: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub destructive: Color,
    pub border: Color,
    pub input: Color,
    pub ring: Color,
    pub sidebar: Color,
    pub sidebar_fg: Color,
}

pub const LIGHT: Tokens = Tokens {
    dark: false,
    background: hex(0xffffff),
    foreground: hex(0x0a0a0a),
    popover: hex(0xffffff),
    popover_fg: hex(0x0a0a0a),
    primary: hex(0x171717),
    primary_fg: hex(0xfafafa),
    secondary: hex(0xf5f5f5),
    secondary_fg: hex(0x171717),
    muted: hex(0xf5f5f5),
    muted_fg: hex(0x737373),
    accent: hex(0xf5f5f5),
    accent_fg: hex(0x171717),
    destructive: hex(0xe7000b),
    border: hex(0xececec),
    input: hex(0xe5e5e5),
    ring: hex(0xa1a1a1),
    sidebar: hex(0xfafafa),
    sidebar_fg: hex(0x0a0a0a),
};

pub const DARK: Tokens = Tokens {
    dark: true,
    background: hex(0x0a0a0a),
    foreground: hex(0xfafafa),
    popover: hex(0x171717),
    popover_fg: hex(0xfafafa),
    primary: hex(0xe5e5e5),
    primary_fg: hex(0x171717),
    secondary: hex(0x262626),
    secondary_fg: hex(0xfafafa),
    muted: hex(0x262626),
    muted_fg: hex(0xa1a1a1),
    accent: hex(0x262626),
    accent_fg: hex(0xfafafa),
    destructive: hex(0xff6467),
    border: Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.06,
    },
    input: Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.15,
    },
    ring: hex(0x737373),
    sidebar: hex(0x171717),
    sidebar_fg: hex(0xfafafa),
};

static IS_DARK: AtomicBool = AtomicBool::new(true);

pub fn set_dark(dark: bool) {
    IS_DARK.store(dark, Ordering::Relaxed);
}

/// The active colours, with Halo's blue as `primary`, lightness-adjusted to
/// read well on the background.
pub fn t() -> Tokens {
    let mut k = if IS_DARK.load(Ordering::Relaxed) { DARK } else { LIGHT };
    (k.primary, k.primary_fg) = if k.dark { (hex(0x3d9bde), hex(0x0a0a0a)) } else { (hex(0x1f76b4), Color::WHITE) };
    k.ring = a(k.primary, 0.7);
    k
}

pub fn iced_theme() -> Theme {
    let k = t();
    Theme::custom(
        if k.dark { "Halo Dark" } else { "Halo Light" },
        iced::theme::Palette {
            background: k.background,
            text: k.foreground,
            primary: k.primary,
            success: hex(0x00bc7d),
            warning: hex(0xffb900),
            danger: k.destructive,
        },
    )
}

pub fn border(color: Color, width: f32, r: f32) -> Border {
    Border {
        color,
        width,
        radius: Radius::from(r),
    }
}

pub fn no_border(r: f32) -> Border {
    border(Color::TRANSPARENT, 0.0, r)
}

pub fn sidebar(_: &Theme) -> container::Style {
    let k = t();
    container::Style {
        background: Some(k.sidebar.into()),
        text_color: Some(k.sidebar_fg),
        ..container::Style::default()
    }
}

/// `bg-muted/<alpha>` box with radius.
pub fn muted_box(alpha: f32, r: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(a(t().muted, alpha).into()),
        border: no_border(r),
        ..container::Style::default()
    }
}

/// Dialog popup (`rounded-xl ring-1 ring-foreground/10 bg-popover`).
pub fn dialog(_: &Theme) -> container::Style {
    let k = t();
    container::Style {
        background: Some(k.popover.into()),
        text_color: Some(k.popover_fg),
        border: border(k.border, 1.0, R_LG),
        shadow: Shadow::default(),
        ..container::Style::default()
    }
}

/// Backdrop behind dialogs (`bg-black/10`) / palette (`bg-black/40`).
pub fn backdrop(alpha: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(a(Color::BLACK, alpha).into()),
        ..container::Style::default()
    }
}

pub fn tooltip(_: &Theme) -> container::Style {
    let k = t();
    container::Style {
        background: Some(k.foreground.into()),
        text_color: Some(k.background),
        border: no_border(R_MD),
        ..container::Style::default()
    }
}

fn btn(background: Option<Color>, text: Color, border_: Border) -> button::Style {
    button::Style {
        background: background.map(Background::Color),
        text_color: text,
        border: border_,
        shadow: Shadow::default(),
        snap: true,
    }
}

fn disabled(mut s: button::Style, opacity: f32) -> button::Style {
    s.text_color = a(s.text_color, opacity);
    s.background = s.background.map(|b| match b {
        Background::Color(c) => Background::Color(a(c, opacity)),
        other => other,
    });
    s.border.color = a(s.border.color, opacity);
    s
}

/// shadcn `variant="default"` (primary fill).
pub fn btn_primary(_: &Theme, status: button::Status) -> button::Style {
    let k = t();
    let base = btn(Some(k.primary), k.primary_fg, no_border(R_MD));
    match status {
        button::Status::Hovered => btn(Some(a(k.primary, 0.8)), k.primary_fg, no_border(R_MD)),
        button::Status::Pressed => btn(Some(a(k.primary, 0.9)), k.primary_fg, no_border(R_MD)),
        button::Status::Disabled => disabled(base, 0.5),
        button::Status::Active => base,
    }
}

/// shadcn `variant="outline"`.
pub fn btn_outline(_: &Theme, status: button::Status) -> button::Style {
    let k = t();
    let fill = if k.dark { a(k.input, 0.3) } else { k.background };
    let border_c = if k.dark { k.input } else { k.border };
    let base = btn(Some(fill), k.foreground, border(border_c, 1.0, R_MD));
    match status {
        button::Status::Hovered | button::Status::Pressed => btn(
            Some(if k.dark { a(k.input, 0.5) } else { k.muted }),
            k.foreground,
            border(border_c, 1.0, R_MD),
        ),
        button::Status::Disabled => disabled(base, 0.5),
        button::Status::Active => base,
    }
}

/// shadcn `variant="ghost"`.
pub fn btn_ghost(_: &Theme, status: button::Status) -> button::Style {
    let k = t();
    let base = btn(None, k.foreground, no_border(R_MD));
    match status {
        button::Status::Hovered | button::Status::Pressed => btn(
            Some(if k.dark { a(k.muted, 0.5) } else { k.muted }),
            k.foreground,
            no_border(R_MD),
        ),
        button::Status::Disabled => disabled(base, 0.5),
        button::Status::Active => base,
    }
}

/// Segmented control item (`bg-secondary` when active).
pub fn btn_segment(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let k = t();
        if active {
            return btn(Some(k.secondary), k.secondary_fg, no_border(R_MD));
        }
        match status {
            button::Status::Hovered | button::Status::Pressed => {
                btn(Some(a(k.muted, 0.6)), k.foreground, no_border(R_MD))
            }
            _ => btn(None, k.muted_fg, no_border(R_MD)),
        }
    }
}

/// Metadata-editor style input (`bg-muted/40`).
pub fn input_muted(_: &Theme, status: text_input::Status) -> text_input::Style {
    let k = t();
    let border_c = match status {
        text_input::Status::Focused { .. } => k.ring,
        _ => k.border,
    };
    text_input::Style {
        background: Background::Color(a(k.muted, 0.4)),
        border: border(border_c, 1.0, R_MD),
        icon: k.muted_fg,
        placeholder: a(k.muted_fg, 0.7),
        value: k.foreground,
        selection: a(k.ring, 0.4),
    }
}

pub fn pick(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let k = t();
    let border_c = match status {
        pick_list::Status::Opened { .. } => k.ring,
        pick_list::Status::Hovered => a(k.foreground, 0.3),
        pick_list::Status::Active => k.input,
    };
    pick_list::Style {
        text_color: k.foreground,
        placeholder_color: k.muted_fg,
        handle_color: k.muted_fg,
        background: Background::Color(if k.dark { a(k.input, 0.3) } else { k.background }),
        border: border(border_c, 1.0, R_MD),
    }
}

pub fn pick_menu(_: &Theme) -> iced::overlay::menu::Style {
    let k = t();
    iced::overlay::menu::Style {
        background: Background::Color(k.popover),
        border: border(k.border, 1.0, R_MD),
        text_color: k.popover_fg,
        selected_text_color: k.accent_fg,
        selected_background: Background::Color(k.accent),
        shadow: Shadow::default(),
    }
}

/// Thin theme-aware scrollbar (index.css `::-webkit-scrollbar`, 5px).
pub fn scroll(_: &Theme, status: scrollable::Status) -> scrollable::Style {
    let k = t();
    let hovered = matches!(
        status,
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered: true,
            ..
        } | scrollable::Status::Hovered {
            is_horizontal_scrollbar_hovered: true,
            ..
        } | scrollable::Status::Dragged { .. }
    );
    let thumb = a(k.foreground, if hovered { 0.32 } else { 0.18 });
    let rail = scrollable::Rail {
        background: None,
        border: no_border(R_MD),
        scroller: scrollable::Scroller {
            background: thumb.into(),
            border: no_border(R_MD),
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: k.popover.into(),
            border: border(k.border, 1.0, R_MD),
            shadow: Shadow::default(),
            icon: k.foreground,
        },
    }
}

/// Multi-line editor (`textarea`): `bg-muted/40 border rounded-md`,
/// ring on focus.
pub fn editor(_: &Theme, status: text_editor::Status) -> text_editor::Style {
    let k = t();
    let border_c = match status {
        text_editor::Status::Focused { .. } => k.ring,
        _ => k.border,
    };
    text_editor::Style {
        background: Background::Color(a(k.muted, 0.4)),
        border: border(border_c, 1.0, R_MD),
        placeholder: k.muted_fg,
        value: k.foreground,
        selection: a(k.ring, 0.4),
    }
}

/// A row in a list: accent-tinted when selected, a light fill on hover.
pub fn slider(_: &Theme, status: iced::widget::slider::Status) -> iced::widget::slider::Style {
    use iced::widget::slider::{Handle, HandleShape, Rail, Status, Style};
    let k = t();
    let radius = if status == Status::Active { 5.0 } else { 6.0 };
    Style {
        rail: Rail { backgrounds: (k.primary.into(), a(k.muted_fg, 0.3).into()), width: 4.0, border: iced::border::rounded(2) },
        handle: Handle {
            shape: HandleShape::Circle { radius },
            background: k.primary.into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

pub fn btn_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let k = t();
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let fill = match (selected, hovered) {
            (true, _) => Some(a(k.primary, if hovered { 0.28 } else { 0.2 })),
            (false, true) => Some(a(k.muted, 0.5)),
            _ => None,
        };
        btn(fill, k.foreground, no_border(R_SM))
    }
}

/// A row of the file list: every other one is shaded.
pub fn btn_file(selected: bool, odd: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = btn_row(selected)(theme, status);
        if odd && style.background.is_none() {
            style.background = Some(a(t().muted, if t().dark { 0.28 } else { 0.55 }).into());
        }
        style
    }
}

/// The band behind the column headers.
pub fn table_head(_: &Theme) -> container::Style {
    let k = t();
    container::Style {
        background: Some(if k.dark { hex(0x2e2e2e) } else { hex(0xe2e6ea) }.into()),
        text_color: Some(k.foreground),
        border: no_border(R_SM),
        ..container::Style::default()
    }
}

/// An input whose value will be written on save.
pub fn input_edited(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let k = t();
    text_input::Style {
        background: a(k.primary, 0.12).into(),
        border: border(a(k.primary, 0.7), 1.0, R_MD),
        ..input_muted(theme, status)
    }
}
