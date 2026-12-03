use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::message_scroller::MessageScroller;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, BoxShadow, Context, Div, ExternalPaths,
    FontWeight, MouseButton, Pixels, SharedString, Stateful, StyleRefinement, WeakEntity, Window,
    black, div, ease_out_quint, prelude::*, px,
};

use super::composer::{EmojiTarget, mention_token};
use super::files::file_chip;
use super::media::Media;
use super::message::{
    Compose, MessageAction, act, action_bar, deleted, edited_mark, is_actionable, message_menu,
    message_row, quote, reactions, rich_text,
};
use super::reading::{mention, receipts, unread_divider};
use super::shell::{AppShell, ToggleInfo};
use super::widgets::{hint, hint_for, icon_button};
use crate::model::{Member, Message, Room, Row};
use crate::theme::{HEADER_HEIGHT, Palette, SHEET_RADIUS};

impl AppShell {
    pub(super) fn render_conversation(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);

        let sheet = v_flex()
            .flex_1()
            .min_w_0()
            .when(!self.prefs.sidebar_hidden, |this| {
                this.rounded_tl(SHEET_RADIUS).rounded_bl(SHEET_RADIUS)
            })
            .bg(palette.surface)
            .shadow(vec![
                BoxShadow::new(px(0.), px(0.), black().opacity(0.14)).blur_radius(px(18.)),
            ])
            .overflow_hidden();

        let invitation = self.invitation().cloned();
        let Some(room) = self.room().cloned().filter(|_| invitation.is_none()) else {
            let body = match &invitation {
                Some(invitation) => self
                    .render_invitation(invitation, &palette, cx)
                    .into_any_element(),
                None => empty_state(&palette).into_any_element(),
            };
            return sheet
                .child(
                    self.drag_region("sheet-top", cx)
                        .flex_shrink_0()
                        .h(HEADER_HEIGHT),
                )
                .child(body);
        };

        let rows = self.rows.clone();
        let shell = cx.weak_entity();
        let media = self.media.clone();
        let loading_older = self.loading_older;
        let reacting = self.reacting.clone();
        let timeline = if rows.is_empty() {
            placeholder("No messages yet", &palette).into_any_element()
        } else {
            MessageScroller::new("timeline", self.scroller.clone(), move |index, _, cx| {
                let palette = Palette::of(cx);
                match rows.get(index) {
                    Some(row) => render_row(
                        row,
                        &palette,
                        loading_older,
                        &shell,
                        &media,
                        reacting.as_ref(),
                    ),
                    None => div().into_any_element(),
                }
            })
            .with_list_style(StyleRefinement::default().pt_2().pb_2())
            .with_row_style(StyleRefinement::default().px_0().pb_0())
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        };

        let info_open = self.info_open;
        let drop_tint = palette.accent.opacity(0.07);
        sheet.child(self.render_header(&room, &palette, cx)).child(
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drop_tint))
                        .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                            this.stage_paths(paths.paths().to_vec(), cx);
                        }))
                        .child(timeline)
                        .children(self.render_typing(&palette))
                        .child(self.render_composer(&palette, cx)),
                )
                .when(info_open, |this| {
                    this.child(
                        div()
                            .id("room-info-slot")
                            .flex()
                            .flex_shrink_0()
                            .justify_end()
                            .overflow_hidden()
                            .child(room_info(&room, &self.members, &self.media, &palette))
                            .with_animation(
                                "room-info-in",
                                Animation::new(Duration::from_millis(220))
                                    .with_easing(ease_out_quint()),
                                |this, delta| this.w(INFO_WIDTH * delta).opacity(delta),
                            ),
                    )
                }),
        )
    }

    fn render_header(
        &self,
        room: &Room,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Palette {
            control, selected, ..
        } = *palette;
        let info_open = self.info_open;

        let title = h_flex()
            .id("room-title")
            .gap_2()
            .h(px(30.))
            .max_w(px(360.))
            .pl_1p5()
            .pr_3()
            .rounded_full()
            .bg(control)
            .hover(|style| style.bg(selected))
            // Keeps a press on the title from starting a window drag.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_info(cx)))
            .child(
                self.media
                    .avatar(room.avatar.as_ref(), &room.name, px(20.), room.direct),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(room.name.clone()),
            )
            .when(room.encrypted, |this| {
                this.child(
                    Icon::new(IconName::Lock)
                        .size_3()
                        .text_color(palette.text_faint),
                )
            });

        self.drag_region("sheet-top", cx)
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(HEADER_HEIGHT)
            .px_3()
            .child(div().flex_1())
            .child(title)
            .child(
                h_flex().flex_1().justify_end().child(
                    icon_button("room-info", IconName::PanelRight, palette)
                        .rounded_full()
                        .bg(if info_open { selected } else { control })
                        .tooltip(hint_for("Room info", ToggleInfo))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_info(cx))),
                ),
            )
    }

    fn render_composer(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let can_send = !self.composer.read(cx).value().trim().is_empty() || !self.staged.is_empty();
        let shell = cx.weak_entity();
        let Palette { ink, control, .. } = *palette;
        let (send_icon, send_hint) = match self.compose {
            Compose::Edit(..) => (IconName::Check, "Save"),
            _ => (IconName::ArrowUp, "Send"),
        };

        let popover = self.render_composer_popover(palette, cx);
        let frame = div().relative().px_4().pb_4().pt_1().children(popover);
        frame.child(
            v_flex()
                .rounded(px(22.))
                .bg(palette.card)
                .border_1()
                .border_color(palette.surface_border)
                .shadow(vec![
                    BoxShadow::new(px(0.), px(4.), black().opacity(0.08)).blur_radius(px(16.)),
                ])
                .children(self.render_compose_strip(palette, cx))
                .children(self.render_staged(palette, cx))
                .child(
                    h_flex()
                        .items_end()
                        .gap_1()
                        .p_1p5()
                        .child(
                            icon_button("attach", IconName::Plus, palette)
                                .rounded_full()
                                .bg(control)
                                .tooltip(hint("Attach a file"))
                                .on_click(cx.listener(|this, _, _, cx| this.attach(cx))),
                        )
                        .child(
                            self.suggest_keys(div().flex_1().min_w_0(), cx).child(
                                Textarea::new(&self.composer)
                                    .appearance(false)
                                    .token(mention_token(palette))
                                    .on_paste(move |item, _, cx| {
                                        shell
                                            .update(cx, |this, cx| this.paste(item, cx))
                                            .unwrap_or(false)
                                    }),
                            ),
                        )
                        .child(
                            icon_button("emoji", IconName::FaceSlightlySmiling, palette)
                                .rounded_full()
                                .tooltip(hint("Emoji"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_emoji(EmojiTarget::Composer, window, cx)
                                })),
                        )
                        .child(
                            div()
                                .id("send")
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .justify_center()
                                .size(px(28.))
                                .rounded_full()
                                .map(|this| {
                                    if can_send {
                                        this.bg(ink)
                                            .text_color(palette.on_ink)
                                            .hover(|style| style.bg(ink.opacity(0.85)))
                                    } else {
                                        this.bg(control).text_color(palette.text_faint)
                                    }
                                })
                                .tooltip(hint(send_hint))
                                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                                .child(Icon::new(send_icon).size_4()),
                        ),
                ),
        )
    }
}

const SHOWN_MEMBERS: usize = 200;
const INFO_WIDTH: Pixels = px(264.);

fn room_info(
    room: &Room,
    members: &[Member],
    media: &Media,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let hidden = members.len().saturating_sub(SHOWN_MEMBERS);
    let Palette {
        card,
        surface_border,
        separator,
        text_muted,
        text_faint,
        ..
    } = *palette;
    let group = move || {
        v_flex()
            .rounded(px(12.))
            .bg(card)
            .border_1()
            .border_color(surface_border)
    };
    let label = move |text: String| {
        div()
            .pt_5()
            .pb_1p5()
            .pl_3()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text_faint)
            .child(text)
    };
    let shown = members.len().min(SHOWN_MEMBERS);

    v_flex()
        .id("room-info-panel")
        .w(INFO_WIDTH)
        .flex_shrink_0()
        .overflow_y_scroll()
        .bg(palette.panel)
        .border_l_1()
        .border_color(separator)
        .px_3()
        .pb_4()
        .child(
            v_flex()
                .items_center()
                .gap_1p5()
                .pt_4()
                .pb_1()
                .child(media.avatar(room.avatar.as_ref(), &room.name, px(56.), room.direct))
                .child(
                    div()
                        .pt_1()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(room.name.clone()),
                )
                .child(
                    div()
                        .px_2()
                        .text_center()
                        .text_color(text_muted)
                        .child(room.subtitle.clone()),
                ),
        )
        .child(label("Security".to_owned()))
        .child(
            group().child(
                h_flex()
                    .h(px(40.))
                    .px_3()
                    .gap_2()
                    .child(Icon::new(IconName::Lock).size_3p5().text_color(text_muted))
                    .child(div().flex_1().child("Encryption"))
                    .child(div().text_color(text_muted).child(if room.encrypted {
                        "End-to-end"
                    } else {
                        "Off"
                    })),
            ),
        )
        .child(label(if members.is_empty() {
            "Members".to_owned()
        } else {
            format!("Members · {}", members.len())
        }))
        .when(shown > 0, |this| {
            this.child(
                group().children(members.iter().take(SHOWN_MEMBERS).enumerate().map(
                    |(index, member)| {
                        h_flex()
                            .gap_2p5()
                            .h(px(46.))
                            .px_3()
                            .when(index > 0, |this| this.border_t_1().border_color(separator))
                            .child(media.avatar(
                                member.avatar.as_ref(),
                                &member.name,
                                px(24.),
                                true,
                            ))
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(div().truncate().child(member.name.clone()))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(text_faint)
                                            .child(member.user_id.clone()),
                                    ),
                            )
                    },
                )),
            )
        })
        .when(hidden > 0, |this| {
            this.child(
                div()
                    .pt_2()
                    .pl_3()
                    .text_color(text_faint)
                    .child(format!("and {hidden} more")),
            )
        })
}

fn empty_state(palette: &Palette) -> impl IntoElement + use<> {
    let shortcut = if cfg!(target_os = "macos") {
        "⌘K"
    } else {
        "Ctrl K"
    };
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .pb(HEADER_HEIGHT)
        .child(
            div()
                .text_size(px(28.))
                .font_weight(FontWeight::BOLD)
                .child("No conversation open"),
        )
        .child(
            div()
                .text_size(px(15.))
                .text_color(palette.text_muted)
                .child(format!(
                    "Press {shortcut} to find a conversation or start a new one."
                )),
        )
}

fn placeholder(text: &'static str, palette: &Palette) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .text_color(palette.text_faint)
        .child(text)
}

fn render_row(
    row: &Row,
    palette: &Palette,
    loading_older: bool,
    shell: &WeakEntity<AppShell>,
    media: &Media,
    reacting: Option<&SharedString>,
) -> AnyElement {
    match row {
        Row::LoadOlder => {
            let shell = shell.clone();
            let hover = palette.hover;
            h_flex()
                .justify_center()
                .py_2()
                .child(
                    div()
                        .id("load-older")
                        .px_3()
                        .py_1()
                        .rounded(px(10.))
                        .text_size(px(12.))
                        .text_color(palette.text_muted)
                        .hover(|style| style.bg(hover))
                        .on_click(move |_, _, cx: &mut App| {
                            let _ = shell.update(cx, |this, cx| this.load_older(cx));
                        })
                        .child(if loading_older {
                            "Loading…"
                        } else {
                            "Load earlier messages"
                        }),
                )
                .into_any_element()
        }
        Row::Day { label, .. } => h_flex()
            .gap_3()
            .px_5()
            .pt_4()
            .pb_1()
            .child(div().flex_1().h_px().bg(palette.separator))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_faint)
                    .child(label.clone()),
            )
            .child(div().flex_1().h_px().bg(palette.separator))
            .into_any_element(),
        Row::Unread => unread_divider(palette).into_any_element(),
        Row::Message {
            key,
            message,
            leads_group,
            ..
        } => {
            let row = render_message(key, message, *leads_group, palette, media, shell);
            if !is_actionable(message) {
                return row.into_any_element();
            }
            let reacting = reacting == Some(key);
            let row = row.child(action_bar(
                key,
                message,
                *leads_group,
                reacting,
                palette,
                shell,
            ));
            message_menu(row, key, message, shell).into_any_element()
        }
    }
}

fn render_message(
    key: &SharedString,
    message: &Message,
    leads_group: bool,
    palette: &Palette,
    media: &Media,
    shell: &WeakEntity<AppShell>,
) -> Stateful<Div> {
    let hover = palette.hover;
    let preview = message.preview.as_ref().and_then(|preview| {
        let captioned = preview.captioned;
        Some((media.preview(preview, palette)?, captioned))
    });
    let body = div()
        .min_w_0()
        .line_height(px(20.))
        .when(message.notice, |this| {
            this.italic().text_color(palette.text_muted)
        })
        .when(message.pending, |this| this.opacity(0.55))
        .map(|this| {
            if message.redacted {
                this.child(deleted(palette))
            } else if let Some((preview, captioned)) = preview {
                this.flex()
                    .flex_col()
                    .items_start()
                    .child(
                        div()
                            .id("preview")
                            .cursor_pointer()
                            .on_click(act(shell, key, MessageAction::View))
                            .child(preview),
                    )
                    .when(captioned, |this| this.child(message.body.clone()))
            } else if message.file {
                this.flex().child(file_chip(key, message, palette, shell))
            } else if let Some(html) = &message.html {
                this.child(rich_text(html))
                    .when(message.edited, |this| this.child(edited_mark(palette)))
            } else if message.edited {
                this.flex()
                    .flex_wrap()
                    .items_baseline()
                    .gap_x_1p5()
                    .child(div().min_w_0().child(message.body.clone()))
                    .child(edited_mark(palette))
            } else {
                this.child(message.body.clone())
            }
        });
    let body = v_flex()
        .min_w_0()
        .children(message.reply.as_ref().map(|reply| quote(reply, palette)))
        .child(body)
        .when(!message.reactions.is_empty(), |this| {
            this.child(reactions(key, message, palette, shell))
        })
        .when(!message.readers.is_empty(), |this| {
            this.child(receipts(&message.readers, media, palette))
        });

    message_row(key)
        .flex()
        .items_start()
        .gap_3()
        .px_5()
        .hover(|style| style.bg(hover))
        .when(message.highlight, |this| this.child(mention(palette)))
        .map(|this| {
            if leads_group {
                this.pt_2()
                    .pb_0p5()
                    .child(div().pt_0p5().child(media.avatar(
                        message.sender_avatar.as_ref(),
                        &message.sender,
                        px(30.),
                        true,
                    )))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .items_baseline()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(message.sender.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(palette.text_faint)
                                            .child(message.time.clone()),
                                    ),
                            )
                            .child(body),
                    )
            } else {
                this.py_0p5()
                    .child(div().w(px(30.)).flex_shrink_0())
                    .child(div().flex_1().min_w_0().child(body))
            }
        })
}
