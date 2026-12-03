use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, BoxShadow, Context, Focusable as _, FontWeight,
    MouseButton, SharedString, Window, black, div, ease_out_quint, prelude::*, px,
};

use super::shell::AppShell;
use crate::matrix::{Answer, Command};
use crate::model::{Trust, Verifying};
use crate::theme::Palette;

#[derive(Clone)]
pub(super) enum VerifyUi {
    Choice,
    Key,
    Recovering,
    Flow(Verifying),
}

impl AppShell {
    pub(super) fn open_verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.layer_open = false;
        self.verify = Some(VerifyUi::Choice);
        self.recovery_key
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.verify, Some(VerifyUi::Flow(_))) {
            self.matrix
                .send(Command::VerificationAnswer(Answer::Cancel));
        }
        self.verify = None;
        self.recovery_key
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn show_verifying(
        &mut self,
        step: Verifying,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(step, Verifying::Incoming) {
            self.layer_open = false;
            self.focus_handle.focus(window, cx);
        } else if self.verify.is_none() {
            return;
        }
        if matches!(step, Verifying::Done) {
            self.recovery_key
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.verify = Some(VerifyUi::Flow(step));
    }

    fn enter_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.verify = Some(VerifyUi::Key);
        self.recovery_key.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub(super) fn submit_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.recovery_key.read(cx).value().trim().to_string();
        if key.is_empty() || !matches!(self.verify, Some(VerifyUi::Key)) {
            return;
        }
        self.focus_handle.focus(window, cx);
        self.matrix.send(Command::Recover(key));
        self.verify = Some(VerifyUi::Recovering);
        cx.notify();
    }

    fn request_verification(&mut self, cx: &mut Context<Self>) {
        self.matrix.send(Command::Verify);
        self.verify = Some(VerifyUi::Flow(Verifying::Waiting));
        cx.notify();
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        self.matrix.send(Command::VerificationAnswer(answer));
        cx.notify();
    }

    pub(super) fn render_verify(
        &mut self,
        state: &VerifyUi,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);
        let done = matches!(state, VerifyUi::Flow(Verifying::Done));
        let (title, detail): (&str, SharedString) = match state {
            VerifyUi::Choice => (
                "Verify this session",
                "Until it is verified, this session cannot read your encrypted history \
                 and your contacts see it as untrusted."
                    .into(),
            ),
            VerifyUi::Key | VerifyUi::Recovering => (
                "Enter your recovery key",
                "The key you saved when you set up encryption on this account.".into(),
            ),
            VerifyUi::Flow(Verifying::Incoming) => (
                "Verify another session?",
                "Another session of your account asks to be verified. Accept only if \
                 you just started this yourself."
                    .into(),
            ),
            VerifyUi::Flow(Verifying::Waiting) => (
                "Waiting for your other device",
                "Continue there: accept the request and choose to compare emoji.".into(),
            ),
            VerifyUi::Flow(Verifying::Emoji(_)) => (
                "Compare the emoji",
                "The same emoji, in the same order, must show on your other device.".into(),
            ),
            VerifyUi::Flow(Verifying::Confirming) => {
                ("Almost done", "Confirm on your other device too.".into())
            }
            VerifyUi::Flow(Verifying::Done) => (
                "Session verified",
                "Encrypted history loads as its keys arrive.".into(),
            ),
            VerifyUi::Flow(Verifying::Failed(reason)) => {
                ("Verification did not finish", reason.clone())
            }
        };

        let button = |id: &'static str, label: &'static str| Button::new(id).label(label).w_full();
        let close = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            button(id, label)
                .outline()
                .on_click(cx.listener(|this, _, window, cx| this.close_verify(window, cx)))
        };
        let actions: Vec<AnyElement> = match state {
            VerifyUi::Choice => vec![
                button("verify-device", "Use another device")
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| this.request_verification(cx)))
                    .into_any_element(),
                button("verify-key", "Enter recovery key")
                    .outline()
                    .on_click(cx.listener(|this, _, window, cx| this.enter_key(window, cx)))
                    .into_any_element(),
                button("verify-later", "Not now")
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| this.close_verify(window, cx)))
                    .into_any_element(),
            ],
            VerifyUi::Key | VerifyUi::Recovering => {
                let busy = matches!(state, VerifyUi::Recovering);
                vec![
                    Input::new(&self.recovery_key)
                        .disabled(busy)
                        .into_any_element(),
                    button("verify-submit", "Verify")
                        .primary()
                        .loading(busy)
                        .on_click(cx.listener(|this, _, window, cx| this.submit_key(window, cx)))
                        .into_any_element(),
                    close("verify-cancel", "Cancel", cx).into_any_element(),
                ]
            }
            VerifyUi::Flow(Verifying::Incoming) => vec![
                button("verify-accept", "Accept")
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| this.answer(Answer::Accept, cx)))
                    .into_any_element(),
                close("verify-decline", "Decline", cx).into_any_element(),
            ],
            VerifyUi::Flow(Verifying::Waiting | Verifying::Confirming) => {
                vec![close("verify-cancel", "Cancel", cx).into_any_element()]
            }
            VerifyUi::Flow(Verifying::Emoji(emojis)) => vec![
                h_flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_x_1()
                    .gap_y_3()
                    .py_2()
                    .children(emojis.iter().map(|(symbol, name)| {
                        v_flex()
                            .w(px(72.))
                            .items_center()
                            .gap_1()
                            .child(div().text_size(px(30.)).child(symbol.clone()))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(palette.text_muted)
                                    .child(name.clone()),
                            )
                    }))
                    .into_any_element(),
                button("verify-match", "They match")
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| this.answer(Answer::Match, cx)))
                    .into_any_element(),
                button("verify-mismatch", "They don't match")
                    .outline()
                    .on_click(cx.listener(|this, _, _, cx| this.answer(Answer::Mismatch, cx)))
                    .into_any_element(),
            ],
            VerifyUi::Flow(Verifying::Done) => {
                vec![close("verify-done", "Done", cx).into_any_element()]
            }
            VerifyUi::Flow(Verifying::Failed(_)) if self.trust == Trust::Unverified => vec![
                button("verify-retry", "Try again")
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| this.open_verify(window, cx)))
                    .into_any_element(),
                close("verify-close", "Close", cx).into_any_element(),
            ],
            VerifyUi::Flow(Verifying::Failed(_)) => {
                vec![close("verify-close", "Close", cx).into_any_element()]
            }
        };

        let (icon, colour) = if done {
            (IconName::ShieldCheck, palette.accent)
        } else {
            (IconName::ShieldAlert, palette.text_muted)
        };
        let panel = v_flex()
            .id("verify")
            .w(px(380.))
            .gap_2()
            .p_6()
            .rounded(px(22.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.surface_border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(18.), black().opacity(0.22)).blur_radius(px(48.)),
            ])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(40.))
                    .rounded(px(12.))
                    .bg(palette.control)
                    .text_color(colour)
                    .child(Icon::new(icon).size_5()),
            )
            .child(
                div()
                    .pt_1()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().pb_2().text_color(palette.text_muted).child(detail))
            .children(actions);

        div()
            .id("verify-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .pl(self.sidebar_width())
            .bg(palette.backdrop)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_verify(window, cx)),
            )
            .child(panel.with_animation(
                "verify-in",
                Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                |this, delta| this.opacity(delta).mt(px(-10. * (1. - delta))),
            ))
    }
}
