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
use crate::model::{Message, Room, Row};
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

        card.child(
            header(&palette).child(room_title(&room, &palette)).child(
                h_flex()
                    .gap_0p5()
                    .pr_3()
                    .child(icon_button("room-search", IconName::Search, &palette))
                    .child(icon_button("room-info", IconName::PanelRight, &palette)),
            ),
        )
        .child(timeline)
        .child(self.render_composer(&palette, cx))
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
                .child(icon_button("attach", IconName::Plus, palette))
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
        .child(message.body.clone());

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
