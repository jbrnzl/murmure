use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Action, AnyView, App, BoxShadow, Div, ElementId, Hsla, MouseButton, Pixels, Stateful, Window,
    black, div, hsla, linear_color_stop, linear_gradient, prelude::*, px, transparent_black, white,
};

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
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), black().opacity(0.1)).blur_radius(px(3.)),
            ])
    } else {
        this.border_color(transparent_black())
    }
}

pub fn sidebar_row(id: impl Into<ElementId>, selected: bool, palette: &Palette) -> Stateful<Div> {
    let hover = palette.hover;
    let row = div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap_2()
        .h(px(30.))
        .px_2()
        .rounded(px(7.));
    raised(row, selected, palette).when(!selected, |this| this.hover(|style| style.bg(hover)))
}

fn hue(name: &str) -> u32 {
    name.bytes().fold(0u32, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(byte as u32)
    }) % 360
}

pub fn tint(name: &str) -> Hsla {
    hsla(hue(name) as f32 / 360., 0.62, 0.64, 1.)
}

pub fn avatar_radius(size: Pixels, round: bool) -> Pixels {
    if round { size } else { size * 0.3 }
}

pub fn avatar(name: &str, size: Pixels, round: bool) -> Div {
    let hue = hue(name);
    let from = tint(name);
    let to = hsla(((hue + 40) % 360) as f32 / 360., 0.58, 0.48, 1.);
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();

    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(size)
        .rounded(avatar_radius(size, round))
        .bg(linear_gradient(
            160.,
            linear_color_stop(from, 0.),
            linear_color_stop(to, 1.),
        ))
        .text_color(white())
        .text_size(size * 0.46)
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .child(initial)
}
