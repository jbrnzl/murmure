use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode, ThemeToken};
use gpui_kit::{App, Hsla, Pixels, Window, black, px, rgb, transparent_black, white};

pub const SIDEBAR_WIDTH: Pixels = px(264.);
pub const CARD_INSET: Pixels = px(8.);
pub const CARD_RADIUS: Pixels = px(12.);
pub const HEADER_HEIGHT: Pixels = px(52.);

#[derive(Clone, Copy)]
pub struct Palette {
    pub wash: Hsla,
    pub surface: Hsla,
    pub surface_border: Hsla,
    pub separator: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub field: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub danger: Hsla,
}

impl Palette {
    pub fn of(cx: &App) -> Self {
        if cx.theme().is_dark() {
            Self::dark()
        } else {
            Self::light()
        }
    }

    fn dark() -> Self {
        Self {
            wash: Hsla::from(rgb(0x15151b)).opacity(WASH_OPACITY),
            surface: rgb(0x1d1d24).into(),
            surface_border: white().opacity(0.08),
            separator: white().opacity(0.06),
            text: rgb(0xececf1).into(),
            text_muted: rgb(0x9c9ca8).into(),
            text_faint: rgb(0x6d6d79).into(),
            hover: white().opacity(0.05),
            selected: white().opacity(0.09),
            field: white().opacity(0.04),
            accent: rgb(0x7c7fff).into(),
            on_accent: white(),
            danger: rgb(0xff6b6b).into(),
        }
    }

    fn light() -> Self {
        Self {
            wash: Hsla::from(rgb(0xf1f1f4)).opacity(WASH_OPACITY),
            surface: white(),
            surface_border: black().opacity(0.08),
            separator: black().opacity(0.06),
            text: rgb(0x1c1c21).into(),
            text_muted: rgb(0x6b6b76).into(),
            text_faint: rgb(0x9a9aa5).into(),
            hover: black().opacity(0.04),
            selected: black().opacity(0.07),
            field: black().opacity(0.03),
            accent: rgb(0x5b5ef0).into(),
            on_accent: white(),
            danger: rgb(0xd92d2d).into(),
        }
    }
}

// Background blur is not guaranteed on Linux compositors, so the wash stays near-opaque there.
const WASH_OPACITY: f32 = if cfg!(target_os = "linux") {
    0.97
} else {
    0.62
};

pub fn sync(window: &mut Window, cx: &mut App) {
    match std::env::var("MURMURE_APPEARANCE").as_deref() {
        Ok("dark") => Theme::change(ThemeMode::Dark, Some(window), cx),
        Ok("light") => Theme::change(ThemeMode::Light, Some(window), cx),
        _ => Theme::sync_system_appearance(Some(window), cx),
    }

    let palette = Palette::of(cx);
    Theme::update(cx, |theme| {
        theme.colors.primary = palette.accent;
        theme.colors.primary_hover = palette.accent.opacity(0.9);
        theme.colors.primary_active = palette.accent.opacity(0.8);
        theme.colors.primary_foreground = palette.on_accent;
        theme.colors.button_primary = palette.accent;
        theme.colors.button_primary_hover = palette.accent.opacity(0.9);
        theme.colors.button_primary_active = palette.accent.opacity(0.8);
        theme.colors.button_primary_foreground = palette.on_accent;
        theme.colors.ring = palette.accent;
    });

    // The window surface paints this token, so clearing it lets the blur show through.
    // Dialogs paint it too and need their own background.
    let clear = transparent_black();
    Theme::global_mut(cx).tokens.background = ThemeToken::new(clear, clear.into());
    cx.refresh_windows();
}
