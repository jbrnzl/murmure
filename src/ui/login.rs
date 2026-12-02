use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, v_flex};
use gpui_kit::{BoxShadow, Context, FontWeight, Window, black, div, prelude::*, px};

use super::shell::{AppShell, Phase};
use super::widgets::avatar;
use crate::theme::{HEADER_HEIGHT, Palette};

impl AppShell {
    pub(super) fn render_login(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);
        let waiting_for_browser = self.phase == Phase::SigningIn { browser: true };
        let busy = matches!(self.phase, Phase::SigningIn { .. });

        let card = v_flex()
            .w(px(340.))
            .gap_3()
            .p_6()
            .rounded(px(18.))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.surface_border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(12.), black().opacity(0.16)).blur_radius(px(40.)),
            ])
            .child(avatar("Murmure", px(44.), false))
            .child(
                v_flex()
                    .gap_1()
                    .pb_1()
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Sign in to Murmure"),
                    )
                    .child(
                        div()
                            .text_color(palette.text_muted)
                            .child("Connect to your Matrix homeserver."),
                    ),
            )
            .child(Input::new(&self.homeserver).disabled(busy))
            .map(|this| {
                if waiting_for_browser {
                    this.child(
                        div()
                            .py_2()
                            .text_color(palette.text_muted)
                            .child("Finish signing in from your browser, then come back here."),
                    )
                    .child(
                        Button::new("cancel-login")
                            .outline()
                            .label("Cancel")
                            .w_full()
                            .on_click(cx.listener(|this, _, _, _| {
                                this.matrix.send(crate::matrix::Command::CancelLogin)
                            })),
                    )
                } else {
                    this.child(Input::new(&self.username).disabled(busy))
                        .child(Input::new(&self.password).disabled(busy))
                        .when_some(self.login_error.clone(), |this, error| {
                            this.child(div().text_color(palette.danger).child(error))
                        })
                        .child(
                            Button::new("sign-in")
                                .primary()
                                .label("Sign in")
                                .w_full()
                                .loading(busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.sign_in(window, cx)),
                                ),
                        )
                        .child(
                            Button::new("sign-in-browser")
                                .outline()
                                .label("Continue in browser")
                                .w_full()
                                .disabled(busy)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.sign_in_with_browser(cx)),
                                ),
                        )
                }
            });

        v_flex()
            .size_full()
            .child(
                self.drag_region("window-top", cx)
                    .w_full()
                    .h(HEADER_HEIGHT)
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .pb(HEADER_HEIGHT)
                    .child(card),
            )
    }
}
