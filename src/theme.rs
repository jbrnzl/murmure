use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode, ThemeToken};
use gpui_kit::{App, Hsla, Pixels, Window, black, px, rgb, transparent_black, white};

use crate::prefs::Appearance;

pub const SIDEBAR_DEFAULT_WIDTH: f32 = 300.;
pub const SIDEBAR_MIN_WIDTH: f32 = 272.;
pub const SIDEBAR_MAX_WIDTH: f32 = 440.;
pub const SHEET_RADIUS: Pixels = px(14.);
pub const HEADER_HEIGHT: Pixels = px(48.);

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
    pub raised: Hsla,
    pub raised_border: Hsla,
    pub layer: Hsla,
    pub backdrop: Hsla,
    pub control: Hsla,
    pub panel: Hsla,
    pub card: Hsla,
    pub ink: Hsla,
    pub on_ink: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub draft: Hsla,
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
            wash: Hsla::from(rgb(0x141316)).opacity(wash_opacity(0.74)),
            surface: rgb(0x1c1c1f).into(),
            surface_border: white().opacity(0.08),
            separator: white().opacity(0.07),
            text: rgb(0xf2f2f5).into(),
            text_muted: rgb(0xa3a3ad).into(),
            text_faint: rgb(0x85858f).into(),
            hover: white().opacity(0.06),
            selected: white().opacity(0.10),
            raised: white().opacity(0.13),
            raised_border: white().opacity(0.06),
            layer: rgb(0x242427).into(),
            backdrop: black().opacity(0.4),
            control: white().opacity(0.08),
            panel: rgb(0x161618).into(),
            card: white().opacity(0.05),
            ink: rgb(0xf2f2f5).into(),
            on_ink: rgb(0x111113).into(),
            accent: rgb(0x3d8bff).into(),
            on_accent: white(),
            draft: rgb(0xf0a070).into(),
            danger: rgb(0xff6b6b).into(),
        }
    }

    fn light() -> Self {
        Self {
            wash: Hsla::from(rgb(0xf5f3f0)).opacity(wash_opacity(0.5)),
            surface: white(),
            surface_border: black().opacity(0.08),
            separator: black().opacity(0.07),
            text: rgb(0x1d1d1f).into(),
            text_muted: rgb(0x6e6e76).into(),
            text_faint: rgb(0x9b9ba3).into(),
            hover: black().opacity(0.045),
            selected: black().opacity(0.07),
            raised: white(),
            raised_border: black().opacity(0.06),
            layer: rgb(0xfcfcfd).into(),
            backdrop: black().opacity(0.22),
            control: black().opacity(0.055),
            panel: rgb(0xf5f5f7).into(),
            card: white(),
            ink: rgb(0x111113).into(),
            on_ink: white(),
            accent: rgb(0x2b7af5).into(),
            on_accent: white(),
            draft: rgb(0xd9743f).into(),
            danger: rgb(0xd92d2d).into(),
        }
    }
}

// Background blur is not guaranteed on Linux compositors, so the wash stays near-opaque there.
const fn wash_opacity(blurred: f32) -> f32 {
    if cfg!(target_os = "linux") {
        0.97
    } else {
        blurred
    }
}

pub fn sync(appearance: Appearance, window: &mut Window, cx: &mut App) {
    // The variable lets scripts open the app in a given mode whatever was chosen in it.
    let appearance = match std::env::var("MURMURE_APPEARANCE").as_deref() {
        Ok("dark") => Appearance::Dark,
        Ok("light") => Appearance::Light,
        _ => appearance,
    };
    match appearance {
        Appearance::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        Appearance::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        Appearance::System => Theme::sync_system_appearance(Some(window), cx),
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
        theme.colors.link = palette.accent;
        theme.colors.link_hover = palette.accent.opacity(0.8);
        theme.colors.link_active = palette.accent.opacity(0.7);
        theme.colors.accent = palette.hover;
        theme.colors.accent_foreground = palette.text;
        theme.colors.popover = palette.layer;
        theme.colors.popover_foreground = palette.text;
        theme.colors.muted_foreground = palette.text_muted;
        theme.colors.border = palette.separator;
        theme.radius = px(10.);
        theme.radius_lg = px(14.);
    });

    // The window surface paints this token, so clearing it lets the blur show through.
    // Dialogs paint it too and need their own background.
    let clear = transparent_black();
    let tokens = &mut Theme::global_mut(cx).tokens;
    tokens.background = ThemeToken::new(clear, clear.into());
    tokens.popover = ThemeToken::new(palette.layer, palette.layer.into());
    cx.refresh_windows();
}
