use gpui_kit::assets::IconName;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::message_scroller::MessageScroller;
use gpui_kit::component::{Icon, TitleBar, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, BoxShadow, Context, FontWeight, StyleRefinement, WeakEntity, Window, black,
    div, prelude::*, px, transparent_black,
};

use super::shell::AppShell;
use super::widgets::{avatar, icon_button};
use crate::model::{Member, Message, Room, Row};
use crate::theme::{CARD_INSET, CARD_RADIUS, HEADER_HEIGHT, Palette};

impl AppShell {
    pub(super) fn render_conversation(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);

        let card = v_flex()
            .flex_1()
            .min_w_0()
            .my(CARD_INSET)
            .mr(CARD_INSET)
            .rounded(CARD_RADIUS)
            .bg(palette.surface)
            .border_1()
            .border_color(palette.surface_border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(2.), black().opacity(0.12)).blur_radius(px(12.)),
            ])
            .overflow_hidden();

        let Some(room) = self.room().cloned() else {
            return card
                .child(header(&palette))
                .child(placeholder("Select a conversation", &palette));
        };

        let rows = self.rows.clone();
        let shell = cx.weak_entity();
        let loading_older = self.loading_older;
        let timeline = if rows.is_empty() {
            placeholder("No messages yet", &palette).into_any_element()
        } else {
            MessageScroller::new("timeline", self.scroller.clone(), move |index, _, cx| {
                let palette = Palette::of(cx);
                match rows.get(index) {
                    Some(row) => render_row(row, &palette, loading_older, &shell),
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
        let selected = palette.selected;
        card.child(
            header(&palette).child(room_title(&room, &palette)).child(
                div().pr_3().child(
                    icon_button("room-info", IconName::PanelRight, &palette)
                        .when(info_open, |this| this.bg(selected))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_info(cx))),
                ),
            ),
        )
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(timeline)
                        .child(self.render_composer(&palette, cx)),
                )
                .when(info_open, |this| {
                    this.child(room_info(&room, &self.members, &palette))
                }),
        )
    }

    fn render_composer(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let can_send = !self.composer.read(cx).value().trim().is_empty();
        let accent = palette.accent;

        div().px_4().pb_4().pt_1().child(
            h_flex()
                .items_end()
                .gap_1()
                .p_1p5()
                .rounded(px(14.))
                .bg(palette.field)
                .border_1()
                .border_color(palette.surface_border)
                .child(
                    icon_button("attach", IconName::Plus, palette)
                        .on_click(cx.listener(|this, _, _, cx| this.attach(cx))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Textarea::new(&self.composer).appearance(false)),
                )
                .child(
                    div()
                        .id("send")
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .size(px(28.))
                        .rounded(px(14.))
                        .map(|this| {
                            if can_send {
                                this.bg(accent)
                                    .text_color(palette.on_accent)
                                    .hover(|style| style.bg(accent.opacity(0.88)))
                            } else {
                                this.bg(palette.selected).text_color(palette.text_faint)
                            }
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                        .child(Icon::new(IconName::ArrowUp).size_4()),
                ),
        )
    }
}

fn header(palette: &Palette) -> TitleBar {
    TitleBar::new()
        .h(HEADER_HEIGHT)
        .pl_4()
        .bg(transparent_black())
        .border_color(palette.separator)
        .rounded_t(CARD_RADIUS)
}

fn room_title(room: &Room, palette: &Palette) -> impl IntoElement + use<> {
    h_flex()
        .gap_2p5()
        .min_w_0()
        .child(avatar(&room.name, px(26.), room.direct))
        .child(
            v_flex()
                .min_w_0()
                .child(
                    h_flex()
                        .gap_1p5()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(room.name.clone()),
                        )
                        .when(room.encrypted, |this| {
                            this.child(
                                Icon::new(IconName::Lock)
                                    .size_3()
                                    .text_color(palette.text_faint),
                            )
                        }),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(palette.text_muted)
                        .child(room.subtitle.clone()),
                ),
        )
}

const SHOWN_MEMBERS: usize = 200;

fn room_info(room: &Room, members: &[Member], palette: &Palette) -> impl IntoElement + use<> {
    let hidden = members.len().saturating_sub(SHOWN_MEMBERS);
    let label = |text: String| {
        div()
            .pt_4()
            .pb_1()
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.text_faint)
            .child(text)
    };

    v_flex()
        .id("room-info-panel")
        .w(px(248.))
        .flex_shrink_0()
        .overflow_y_scroll()
        .border_l_1()
        .border_color(palette.separator)
        .px_4()
        .py_5()
        .child(
            v_flex()
                .items_center()
                .gap_2()
                .child(avatar(&room.name, px(56.), room.direct))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(room.name.clone()),
                )
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(room.subtitle.clone()),
                ),
        )
        .child(label("Security".to_owned()))
        .child(
            h_flex()
                .gap_2()
                .text_color(palette.text_muted)
                .child(Icon::new(IconName::Lock).size_3p5())
                .child(if room.encrypted {
                    "End-to-end encrypted"
                } else {
                    "Not encrypted"
                }),
        )
        .child(label(if members.is_empty() {
            "Members".to_owned()
        } else {
            format!("Members · {}", members.len())
        }))
        .children(members.iter().take(SHOWN_MEMBERS).map(|member| {
            h_flex()
                .gap_2()
                .py_1()
                .child(avatar(&member.name, px(22.), true))
                .child(
                    v_flex()
                        .min_w_0()
                        .child(div().truncate().child(member.name.clone()))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(palette.text_faint)
                                .child(member.user_id.clone()),
                        ),
                )
        }))
        .when(hidden > 0, |this| {
            this.child(
                div()
                    .pt_1()
                    .text_color(palette.text_faint)
                    .child(format!("and {hidden} more")),
            )
        })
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
        Row::Message {
            message,
            leads_group,
            ..
        } => render_message(message, *leads_group, palette).into_any_element(),
    }
}

fn render_message(
    message: &Message,
    leads_group: bool,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let hover = palette.field;
    let body = div()
        .min_w_0()
        .line_height(px(20.))
        .when(message.notice, |this| {
            this.italic().text_color(palette.text_muted)
        })
        .when(message.pending, |this| this.opacity(0.55))
        .map(|this| {
            if message.file {
                this.flex().child(
                    h_flex()
                        .my_0p5()
                        .gap_1p5()
                        .px_2()
                        .py_1()
                        .rounded(px(8.))
                        .bg(palette.field)
                        .border_1()
                        .border_color(palette.separator)
                        .child(
                            Icon::new(IconName::Paperclip)
                                .size_3p5()
                                .text_color(palette.text_muted),
                        )
                        .child(div().min_w_0().truncate().child(message.body.clone())),
                )
            } else {
                this.child(message.body.clone())
            }
        });

    h_flex()
        .items_start()
        .gap_3()
        .px_5()
        .hover(|style| style.bg(hover))
        .map(|this| {
            if leads_group {
                this.pt_2()
                    .pb_0p5()
                    .child(div().pt_0p5().child(avatar(&message.sender, px(30.), true)))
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
