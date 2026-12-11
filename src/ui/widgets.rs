use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Action, AnyView, App, BoxShadow, Div, ElementId, FontWeight, Hsla, MouseButton, Pixels,
    SharedString, Stateful, Window, black, div, hsla, prelude::*, px, transparent_black,
};

use crate::model::Presence;
use crate::theme::Palette;

pub fn icon_button(id: &'static str, icon: IconName, palette: &Palette) -> Stateful<Div> {
    let Palette {
        hover,
        selected,
        text,
        text_muted,
        ..
    } = *palette;
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(px(7.))
        .text_color(text_muted)
        .hover(|style| style.bg(hover).text_color(text))
        .active(|style| style.bg(selected))
        // Keeps a press on the button from starting a window drag.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(Icon::new(icon).size_4())
}

pub fn hint(label: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |window, cx| Tooltip::new(label).build(window, cx)
}

pub fn hint_for(
    label: &'static str,
    action: impl Action,
) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |window, cx| Tooltip::new(label).action(&action, None).build(window, cx)
}

const NAMED: usize = 12;

pub fn name_list<'a>(names: impl ExactSizeIterator<Item = &'a SharedString>) -> String {
    let more = names.len().saturating_sub(NAMED);
    let shown: Vec<&str> = names.take(NAMED).map(AsRef::as_ref).collect();
    match more {
        0 => shown.join(", "),
        _ => format!("{} and {more} more", shown.join(", ")),
    }
}

pub fn shortcut(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl {key}")
    }
}

pub fn raised(this: Stateful<Div>, on: bool, palette: &Palette) -> Stateful<Div> {
    let this = this.border_1();
    if on {
        this.bg(palette.raised)
            .border_color(palette.raised_border)
            .shadow(soft_shadow())
    } else {
        this.border_color(transparent_black())
    }
}

pub const ROW_HEIGHT: Pixels = px(62.);
pub const ROW_RADIUS: Pixels = px(18.);

pub fn soft_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(1.), black().opacity(0.06)).blur_radius(px(2.)),
        BoxShadow::new(px(0.), px(6.), black().opacity(0.06)).blur_radius(px(18.)),
    ]
}

pub fn list_row(id: impl Into<ElementId>, selected: bool, palette: &Palette) -> Stateful<Div> {
    let Palette {
        hover,
        selected: pressed,
        ..
    } = *palette;
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap_3()
        .h(ROW_HEIGHT)
        .pl(px(10.))
        .pr_3()
        .rounded(ROW_RADIUS)
        .when(!selected, |this| {
            this.hover(|style| style.bg(hover))
                .active(|style| style.bg(pressed))
        })
}

pub fn list_row_text(
    name: SharedString,
    time: SharedString,
    strong: bool,
    detail: Div,
    palette: &Palette,
) -> Div {
    let weight = if strong {
        FontWeight::BOLD
    } else {
        FontWeight::MEDIUM
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap_1p5()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.5))
                        .line_height(px(19.))
                        .font_weight(weight)
                        .child(name),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(palette.text_faint)
                        .child(time),
                ),
        )
        .child(
            detail
                .flex()
                .items_center()
                .gap_1p5()
                .h(px(18.))
                .text_size(px(13.))
                .line_height(px(18.)),
        )
}

pub fn tag(label: &'static str, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .h(px(18.))
        .px(px(7.))
        .rounded_full()
        .bg(palette.accent.opacity(0.12))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.accent)
        .child(label)
}

pub fn avatar_radius(size: Pixels, round: bool) -> Pixels {
    if round { size } else { size * 0.3 }
}

pub fn with_presence(
    face: Div,
    presence: Option<Presence>,
    size: Pixels,
    behind: Hsla,
    palette: &Palette,
) -> Div {
    let Some(presence) = presence else {
        return face;
    };
    let dot = (size * 0.27).clamp(px(9.), px(14.));
    // Centres the dot on the rim of a round face, down and to the right.
    let inset = size * 0.146 - dot / 2.;
    div().relative().flex_shrink_0().child(face).child(
        div()
            .absolute()
            .right(inset)
            .bottom(inset)
            .size(dot)
            .rounded_full()
            .border_2()
            .border_color(behind)
            .bg(match presence {
                Presence::Online => palette.online,
                Presence::Away => palette.away,
            }),
    )
}

const SHADES: [f32; 6] = [135., 25., 320., 265., 215., 45.];

pub fn shade(seed: &str) -> Hsla {
    let pick = seed.bytes().fold(0usize, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(byte as usize)
    });
    hsla(SHADES[pick % SHADES.len()] / 360., 0.72, 0.64, 1.)
}

pub fn avatar(name: &str, size: Pixels, round: bool) -> Div {
    monogram(name, size, avatar_radius(size, round))
}

pub fn monogram(name: &str, size: Pixels, radius: Pixels) -> Div {
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();

    // A mid grey reads on both themes, so the monogram needs no palette.
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(size)
        .rounded(radius)
        .bg(hsla(0., 0., 0.5, 0.16))
        .text_color(hsla(0., 0., 0.5, 1.))
        .text_size(size * 0.42)
        .font_weight(FontWeight::SEMIBOLD)
        .child(initial)
}

#[cfg(test)]
mod tests {
    use super::{SharedString, name_list};

    #[test]
    fn lists_names_and_counts_the_rest() {
        let names: Vec<SharedString> = (1..=14).map(|n| format!("P{n}").into()).collect();
        assert_eq!(name_list(names[..2].iter()), "P1, P2");
        assert!(name_list(names.iter()).ends_with("P12 and 2 more"));
    }
}

pub const MENU_ROW: Pixels = px(32.);

pub fn menu_item(label: impl Into<SharedString>, icon: IconName) -> PopupMenuItem {
    menu_row(label.into(), icon, false)
}

pub fn menu_danger(label: impl Into<SharedString>, icon: IconName) -> PopupMenuItem {
    menu_row(label.into(), icon, true)
}

fn menu_row(label: SharedString, icon: IconName, danger: bool) -> PopupMenuItem {
    let name = label.clone();
    PopupMenuItem::element(move |_, cx| {
        let danger = danger.then(|| Palette::of(cx).danger);
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(MENU_ROW)
            .pr_2()
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .when_some(danger, |this, danger| this.text_color(danger))
            .child(Icon::new(icon).size(px(16.)))
            .child(label.clone())
    })
    .accessibility_label(name)
}

pub fn menu_heading(title: SharedString, detail: SharedString) -> PopupMenuItem {
    let name = title.clone();
    PopupMenuItem::element(move |_, cx| {
        let palette = Palette::of(cx);
        div()
            .flex()
            .flex_col()
            .justify_center()
            .h(px(44.))
            .pr_2()
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text)
                    .child(title.clone()),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .child(detail.clone()),
            )
    })
    .accessibility_label(name)
    .disabled(true)
}
