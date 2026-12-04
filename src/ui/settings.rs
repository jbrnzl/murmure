use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, BoxShadow, Context, Div, FontWeight, MouseButton,
    Pixels, Stateful, Window, black, div, ease_out_quint, prelude::*, px,
};

use super::shell::{AppShell, OpenSettings};
use super::widgets::{hint, icon_button, raised};
use crate::matrix::Command;
use crate::model::Trust;
use crate::prefs::Appearance;
use crate::theme::{self, Palette};
use crate::{flavor, notify};

const SHEET_WIDTH: Pixels = px(480.);
const SHEET_MARGIN: Pixels = px(28.);

#[derive(Clone, Copy)]
enum Toggle {
    NotificationText,
    TypingNotices,
    ReadReceipts,
}

impl AppShell {
    pub(super) fn open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.account.is_none() {
            return;
        }
        self.close_popups(window, cx);
        self.layer_open = false;
        self.settings_open = true;
        self.focus_handle.focus(window, cx);
        self.check_notifications(cx);
        cx.notify();
    }

    pub(super) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.focus_conversation(window, cx);
        cx.notify();
    }

    fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs.appearance = appearance;
        theme::sync(appearance, window, cx);
        self.save_prefs(cx);
    }

    fn set_toggle(&mut self, toggle: Toggle, on: bool, cx: &mut Context<Self>) {
        match toggle {
            Toggle::NotificationText => self.prefs.notification_text = on,
            Toggle::TypingNotices => {
                self.prefs.typing_notices = on;
                if !on {
                    self.matrix.send(Command::Typing(false));
                }
            }
            Toggle::ReadReceipts => {
                self.prefs.read_receipts = on;
                self.matrix.send(Command::ShareReceipts(on));
            }
        }
        self.save_prefs(cx);
    }

    fn toggle(
        &self,
        id: &'static str,
        toggle: Toggle,
        on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Switch::new(id)
            .checked(on)
            .on_click(cx.listener(move |this, on: &bool, _, cx| this.set_toggle(toggle, *on, cx)))
            .into_any_element()
    }

    fn render_account_card(&self, palette: &Palette, cx: &mut Context<Self>) -> Div {
        let (name, user_id, picture) = self
            .account
            .as_ref()
            .map(|account| {
                (
                    account.display_name.clone(),
                    account.user_id.clone(),
                    account.avatar.clone(),
                )
            })
            .unwrap_or_default();
        let identity = h_flex()
            .gap_3()
            .px(px(14.))
            .py_3()
            .child(self.media.avatar(picture.as_ref(), &name, px(40.), true))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(palette.text_muted)
                            .child(user_id),
                    ),
            )
            .child(
                Button::new("settings-sign-out")
                    .label("Sign out…")
                    .small()
                    .outline()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings_open = false;
                        this.confirm_sign_out(window, cx);
                        cx.notify();
                    })),
            );
        let session = match self.trust {
            Trust::Verified => Some(row(
                "This session is verified",
                "It can read your encrypted history.",
                Icon::new(IconName::ShieldCheck)
                    .size_4()
                    .text_color(palette.accent)
                    .into_any_element(),
                palette,
            )),
            Trust::Unverified => Some(row(
                "This session is not verified",
                "It cannot read your encrypted history yet.",
                Button::new("settings-verify")
                    .label("Verify…")
                    .small()
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings_open = false;
                        this.open_verify(window, cx);
                    }))
                    .into_any_element(),
                palette,
            )),
            Trust::Unknown | Trust::Unset => None,
        };
        card(palette)
            .child(identity)
            .children(session.map(|session| v_flex().child(separator(palette)).child(session)))
    }

    fn render_appearance(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let current = self.prefs.appearance;
        let choices = [
            ("System", IconName::Monitor, Appearance::System),
            ("Light", IconName::Sun, Appearance::Light),
            ("Dark", IconName::Moon, Appearance::Dark),
        ];
        h_flex()
            .gap_0p5()
            .p(px(2.))
            .rounded(px(10.))
            .bg(palette.control)
            .children(choices.into_iter().map(|(label, icon, appearance)| {
                let on = appearance == current;
                let choice = h_flex()
                    .id(label)
                    .gap_1p5()
                    .h(px(26.))
                    .px_2p5()
                    .rounded(px(8.))
                    .text_size(px(12.5))
                    .text_color(if on { palette.text } else { palette.text_muted })
                    .child(Icon::new(icon).size_3p5())
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_appearance(appearance, window, cx)
                    }));
                raised(choice, on, palette)
            }))
            .into_any_element()
    }

    pub(super) fn render_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);
        let prefs = self.prefs;

        let notifications = if self.notifications_off {
            row(
                "Notifications are off",
                "Allow them for Murmure in System Settings.",
                Button::new("settings-notifications")
                    .label("Open Settings")
                    .small()
                    .outline()
                    .on_click(|_, _, cx| cx.open_url(&notify::settings_url()))
                    .into_any_element(),
                &palette,
            )
        } else {
            row(
                "Notifications are on",
                "A banner for direct messages and mentions.",
                Icon::new(IconName::Check)
                    .size_4()
                    .text_color(palette.accent)
                    .into_any_element(),
                &palette,
            )
        };

        let body = v_flex()
            .id("settings-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_5()
            .pb_5()
            .child(self.render_account_card(&palette, cx))
            .child(section("Appearance", &palette))
            .child(card(&palette).child(row(
                "Theme",
                "",
                self.render_appearance(&palette, cx),
                &palette,
            )))
            .child(section("Notifications", &palette))
            .child(
                card(&palette)
                    .child(notifications)
                    .child(separator(&palette))
                    .child(row(
                        "Show message text",
                        "When off, a banner only says who wrote.",
                        self.toggle(
                            "notification-text",
                            Toggle::NotificationText,
                            prefs.notification_text,
                            cx,
                        ),
                        &palette,
                    )),
            )
            .child(section("Privacy", &palette))
            .child(
                card(&palette)
                    .child(row(
                        "Typing notices",
                        "Let others see when you are typing.",
                        self.toggle(
                            "typing-notices",
                            Toggle::TypingNotices,
                            prefs.typing_notices,
                            cx,
                        ),
                        &palette,
                    ))
                    .child(separator(&palette))
                    .child(row(
                        "Read receipts",
                        "Let others see what you have read.",
                        self.toggle(
                            "read-receipts",
                            Toggle::ReadReceipts,
                            prefs.read_receipts,
                            cx,
                        ),
                        &palette,
                    )),
            )
            .child(
                div()
                    .pt_4()
                    .text_size(px(11.5))
                    .text_color(palette.text_faint)
                    .child(format!(
                        "{} {}",
                        flavor::APP_NAME,
                        env!("CARGO_PKG_VERSION")
                    )),
            );

        let header = h_flex()
            .flex_shrink_0()
            .h(px(56.))
            .pl_5()
            .pr_3()
            .child(
                div()
                    .flex_1()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(
                icon_button("settings-close", IconName::X, &palette)
                    .rounded_full()
                    .tooltip(hint("Close"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_settings(window, cx))),
            );

        let panel = v_flex()
            .id("settings")
            .w(SHEET_WIDTH)
            .max_h(window.viewport_size().height - SHEET_MARGIN * 2.)
            .rounded(px(22.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.surface_border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(18.), black().opacity(0.22)).blur_radius(px(48.)),
            ])
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(body);

        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(palette.backdrop)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
            )
            .child(panel.with_animation(
                "settings-in",
                Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                |this, delta| this.opacity(delta).mt(px(-10. * (1. - delta))),
            ))
    }
}

fn section(label: &'static str, palette: &Palette) -> Div {
    div()
        .px_1()
        .pt_4()
        .pb_1p5()
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.text_muted)
        .child(label)
}

fn card(palette: &Palette) -> Div {
    v_flex()
        .flex_shrink_0()
        .rounded(px(14.))
        .bg(palette.control)
}

fn separator(palette: &Palette) -> Div {
    div().h_px().mx(px(14.)).bg(palette.separator)
}

fn row(
    title: &'static str,
    detail: &'static str,
    control: AnyElement,
    palette: &Palette,
) -> Stateful<Div> {
    h_flex()
        .id(title)
        .gap_3()
        .min_h(px(52.))
        .px(px(14.))
        .py_2()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .child(title),
                )
                .when(!detail.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(12.))
                            .text_color(palette.text_muted)
                            .child(detail),
                    )
                }),
        )
        .child(div().flex_shrink_0().child(control))
}
