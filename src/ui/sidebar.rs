use gpui_kit::assets::IconName;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::{Context, ElementId, FontWeight, Window, div, prelude::*, px};

use super::shell::AppShell;
use super::widgets::{avatar, icon_button};
use crate::matrix::Command;
use crate::model::{Room, Section};
use crate::theme::{CARD_INSET, HEADER_HEIGHT, Palette, SIDEBAR_WIDTH};

impl AppShell {
    pub(super) fn render_sidebar(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);
        let query = self.filter.read(cx).value().trim().to_lowercase();
        let matches = |room: &Room| query.is_empty() || room.name.to_lowercase().contains(&query);
        let sections: Vec<_> = Section::ALL
            .into_iter()
            .filter(|section| {
                self.rooms
                    .iter()
                    .any(|room| room.section == *section && matches(room))
            })
            .map(|section| self.render_section(section, &query, &palette, cx))
            .collect();
        let selected = palette.selected;

        v_flex()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .flex_shrink_0()
            .child(
                self.drag_region("sidebar-top", cx)
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_end()
                    .gap_0p5()
                    .h(HEADER_HEIGHT + CARD_INSET)
                    .px_3()
                    .child(
                        icon_button("search", IconName::Search, &palette)
                            .when(self.filtering, |this| this.bg(selected))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.toggle_filter(window, cx)),
                            ),
                    )
                    .child(
                        icon_button("compose", IconName::SquarePen, &palette).on_click(
                            cx.listener(|this, _, window, cx| this.open_new_chat(window, cx)),
                        ),
                    ),
            )
            .child(if self.filtering {
                self.render_filter(&palette).into_any_element()
            } else {
                self.render_account(&palette).into_any_element()
            })
            .child(
                v_flex()
                    .id("room-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .when(sections.is_empty() && !query.is_empty(), |this| {
                        this.child(
                            div()
                                .px_2()
                                .pt_3()
                                .text_color(palette.text_faint)
                                .child("No conversation matches."),
                        )
                    })
                    .children(sections),
            )
            .child(self.render_profile(&palette, cx))
    }

    fn render_filter(&self, palette: &Palette) -> impl IntoElement + use<> {
        div().px_2().pb_1().child(
            h_flex()
                .h(px(36.))
                .pl_2()
                .rounded(px(9.))
                .bg(palette.field)
                .border_1()
                .border_color(palette.separator)
                .child(
                    Icon::new(IconName::Search)
                        .size_3p5()
                        .text_color(palette.text_faint),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.filter).appearance(false)),
                ),
        )
    }

    fn render_account(&self, palette: &Palette) -> impl IntoElement + use<> {
        let homeserver = self
            .account
            .as_ref()
            .map(|account| account.homeserver.clone())
            .unwrap_or_default();

        div().px_2().pb_1().child(
            h_flex()
                .gap_2()
                .h(px(36.))
                .px_2()
                .rounded(px(9.))
                .bg(palette.field)
                .border_1()
                .border_color(palette.separator)
                .child(avatar(&homeserver, px(20.), false))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(homeserver),
                ),
        )
    }

    fn render_section(
        &self,
        section: Section,
        query: &str,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rooms: Vec<_> = self
            .rooms
            .iter()
            .filter(|room| room.section == section)
            .filter(|room| query.is_empty() || room.name.to_lowercase().contains(query))
            .map(|room| self.render_room(room, palette, cx))
            .collect();

        v_flex()
            .pt_3()
            .gap_px()
            .child(
                div()
                    .px_2()
                    .pb_1()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_faint)
                    .child(section.label()),
            )
            .children(rooms)
    }

    fn render_room(
        &self,
        room: &Room,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.selected.as_ref() == Some(&room.id);
        let unread = room.unread > 0 || room.highlight;
        let room_id = room.id.clone();
        let Palette {
            hover,
            selected: selected_bg,
            ..
        } = *palette;

        h_flex()
            .id(ElementId::from(room.id.clone()))
            .gap_2()
            .h(px(32.))
            .px_2()
            .rounded(px(8.))
            .when(selected, |this| this.bg(selected_bg))
            .when(!selected, |this| this.hover(|style| style.bg(hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.select_room(room_id.clone(), cx)))
            .child(avatar(&room.name, px(20.), room.direct))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(unread, |this| this.font_weight(FontWeight::SEMIBOLD))
                    .when(!unread && !selected, |this| {
                        this.text_color(palette.text.opacity(0.86))
                    })
                    .child(room.name.clone()),
            )
            .when(unread, |this| {
                let count = div()
                    .text_size(px(11.))
                    .child(room.unread.max(1).to_string());
                this.child(if room.highlight {
                    count
                        .px_1p5()
                        .rounded(px(8.))
                        .bg(palette.accent)
                        .text_color(palette.on_accent)
                        .font_weight(FontWeight::SEMIBOLD)
                } else {
                    count.text_color(palette.text_muted)
                })
            })
    }

    fn render_profile(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (name, user_id) = self
            .account
            .as_ref()
            .map(|account| (account.display_name.clone(), account.user_id.clone()))
            .unwrap_or_default();

        h_flex()
            .flex_shrink_0()
            .gap_2()
            .h(px(48.))
            .pl_4()
            .pr_3()
            .child(avatar(&name, px(22.), true))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(palette.text_faint)
                            .child(user_id),
                    ),
            )
            .child(
                icon_button("sign-out", IconName::LogOut, palette).on_click(cx.listener(
                    |this, _, window, cx| {
                        let matrix = this.matrix.clone();
                        let surface = Palette::of(cx).surface;
                        window.open_alert_dialog(cx, move |alert, _, _| {
                            let matrix = matrix.clone();
                            alert
                                .bg(surface)
                                .title("Sign out of Murmure?")
                                .description(
                                    "This device's encryption keys are removed. Encrypted \
                                     history that is not backed up will no longer be readable.",
                                )
                                .confirm()
                                .ok_text("Sign out")
                                .ok_variant(ButtonVariant::Danger)
                                .on_ok(move |_, _, _| {
                                    matrix.send(Command::Logout);
                                    true
                                })
                        });
                    },
                )),
            )
    }
}
