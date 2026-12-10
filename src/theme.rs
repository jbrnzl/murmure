use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode, ThemeToken};
use gpui_kit::{App, Hsla, Pixels, Window, black, px, rgb, transparent_black, white};

use crate::notify;
use crate::prefs::Appearance;

pub const SIDEBAR_DEFAULT_WIDTH: f32 = 320.;
pub const SIDEBAR_MIN_WIDTH: f32 = 300.;
pub const SIDEBAR_MAX_WIDTH: f32 = 440.;
pub const SHEET_RADIUS: Pixels = px(22.);
pub const SHEET_INSET: Pixels = px(8.);
pub const HEADER_HEIGHT: Pixels = px(48.);
pub const SHEET_HEADER: Pixels = px(64.);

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
    pub bubble: Hsla,
    pub ink: Hsla,
    pub on_ink: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub draft: Hsla,
    pub danger: Hsla,
    pub online: Hsla,
    pub away: Hsla,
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
        let ink: Hsla = rgb(0xf3f3f1).into();
        Self {
            wash: Hsla::from(rgb(0x0b0b0c)).opacity(wash_opacity(0.9)),
            surface: rgb(0x151517).into(),
            surface_border: white().opacity(0.07),
            separator: white().opacity(0.07),
            text: ink,
            text_muted: ink.opacity(0.58),
            text_faint: ink.opacity(0.4),
            hover: white().opacity(0.05),
            selected: white().opacity(0.1),
            raised: rgb(0x232326).into(),
            raised_border: white().opacity(0.06),
            layer: rgb(0x26262a).into(),
            backdrop: black().opacity(0.4),
            control: white().opacity(0.075),
            panel: rgb(0x111113).into(),
            card: white().opacity(0.05),
            bubble: rgb(0x222225).into(),
            ink,
            on_ink: rgb(0x131315).into(),
            accent: rgb(0x6d86ff).into(),
            on_accent: white(),
            draft: rgb(0xf0a070).into(),
            danger: rgb(0xff6b6b).into(),
            online: rgb(0x3ccf7e).into(),
            away: rgb(0xf0b445).into(),
        }
    }

    fn light() -> Self {
        let ink: Hsla = rgb(0x131315).into();
        Self {
            wash: Hsla::from(rgb(0xf1f1ef)).opacity(wash_opacity(0.78)),
            surface: white(),
            surface_border: ink.opacity(0.06),
            separator: ink.opacity(0.07),
            text: ink,
            text_muted: ink.opacity(0.56),
            text_faint: ink.opacity(0.4),
            hover: ink.opacity(0.04),
            selected: ink.opacity(0.08),
            raised: white(),
            raised_border: ink.opacity(0.06),
            layer: white(),
            backdrop: black().opacity(0.22),
            control: ink.opacity(0.055),
            panel: rgb(0xf6f6f4).into(),
            card: white(),
            bubble: rgb(0xf2f2f0).into(),
            ink,
            on_ink: white(),
            accent: rgb(0x2b4bff).into(),
            on_accent: white(),
            draft: rgb(0xd9743f).into(),
            danger: rgb(0xd92d2d).into(),
            online: rgb(0x23a55a).into(),
            away: rgb(0xe3a008).into(),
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
    notify::set_icon(!cx.theme().is_dark());

    let palette = Palette::of(cx);
    Theme::update(cx, |theme| {
        theme.colors.primary = palette.ink;
        theme.colors.primary_hover = palette.ink.opacity(0.88);
        theme.colors.primary_active = palette.ink.opacity(0.78);
        theme.colors.primary_foreground = palette.on_ink;
        theme.colors.button_primary = palette.ink;
        theme.colors.button_primary_hover = palette.ink.opacity(0.88);
        theme.colors.button_primary_active = palette.ink.opacity(0.78);
        theme.colors.button_primary_foreground = palette.on_ink;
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
