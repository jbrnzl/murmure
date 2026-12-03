use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Animation, AnimationExt as _, BoxShadow, Context, SharedString, black, div, ease_out_quint,
    prelude::*, px,
};

use super::shell::AppShell;
use crate::theme::Palette;

#[derive(Clone)]
pub(super) struct Toast {
    serial: usize,
    message: SharedString,
    error: bool,
}

impl AppShell {
    pub(super) fn show_toast(
        &mut self,
        message: impl Into<SharedString>,
        error: bool,
        cx: &mut Context<Self>,
    ) {
        let serial = self.toast.as_ref().map_or(0, |toast| toast.serial + 1);
        self.toast = Some(Toast {
            serial,
            message: message.into(),
            error,
        });
        let shown_for = Duration::from_secs(if error { 6 } else { 3 });
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(shown_for).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn render_toast(
        &self,
        toast: &Toast,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (icon, colour) = if toast.error {
            (IconName::CircleAlert, palette.danger)
        } else {
            (IconName::Check, palette.text_muted)
        };

        div()
            .absolute()
            .left(self.sidebar_width())
            .right_0()
            .bottom(px(84.))
            .flex()
            .justify_center()
            .child(
                h_flex()
                    .id("toast")
                    .max_w(px(460.))
                    .mx_4()
                    .gap_2()
                    .px_3p5()
                    .py_2()
                    // A capsule on one line, a rounded card when the text wraps.
                    .rounded(px(17.))
                    .bg(palette.layer)
                    .border_1()
                    .border_color(palette.surface_border)
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(8.), black().opacity(0.18)).blur_radius(px(24.)),
                    ])
                    .text_size(px(12.5))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toast = None;
                        cx.notify();
                    }))
                    .child(Icon::new(icon).size_3p5().text_color(colour))
                    .child(div().min_w_0().child(toast.message.clone()))
                    .with_animation(
                        ("toast", toast.serial),
                        Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                        |this, delta| this.opacity(delta).mt(px(8. * (1. - delta))),
                    ),
            )
    }
}
