use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Context, Div, ElementId, FontWeight, SharedString, Stateful, Window, div, prelude::*, px,
};

use super::shell::AppShell;
use super::widgets::{avatar, icon_button, raised, sidebar_row, tint};
use crate::model::{Room, Section, Space};
use crate::theme::{HEADER_HEIGHT, Palette, SIDEBAR_WIDTH};

impl AppShell {
    pub(super) fn render_sidebar(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);
        let favourites: Vec<_> = self
            .rooms
            .iter()
            .filter(|room| room.section == Section::Favourites)
            .map(|room| self.render_favourite(room, &palette, cx))
            .collect();
        let sections: Vec<_> = Section::LISTED
            .into_iter()
            .filter(|section| {
                self.rooms
                    .iter()
                    .any(|room| room.section == *section && self.in_space(room))
            })
            .map(|section| self.render_section(section, &palette, cx))
            .collect();
        let empty_space = sections.is_empty() && self.space().is_some();

        v_flex()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .flex_shrink_0()
            .child(
                self.drag_region("sidebar-top", cx)
                    .flex_shrink_0()
                    .h(HEADER_HEIGHT),
            )
            .child(self.render_search(&palette, cx))
            .child(
                v_flex()
                    .id("room-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_1p5()
                    .py_2()
                    .gap_1p5()
                    .child(self.render_account(&palette, cx))
                    .when(!favourites.is_empty(), |this| {
                        this.child(
                            div()
                                .grid()
                                .grid_cols(4)
                                .gap_1p5()
                                .px_0p5()
                                .children(favourites),
                        )
                    })
                    .when(empty_space, |this| {
                        this.child(
                            div()
                                .px_2()
                                .pt_2()
                                .text_color(palette.text_faint)
                                .child("No conversation in this space."),
                        )
                    })
                    .children(sections)
                    .child(
                        sidebar_row("new-chat", false, &palette)
                            .text_color(palette.text_muted)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_layer(window, cx)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_center()
                                    .w(px(18.))
                                    .child(Icon::new(IconName::Plus).size_3p5()),
                            )
                            .child("New conversation"),
                    ),
            )
            .when(!self.spaces.is_empty(), |this| {
                this.child(self.render_spaces(&palette, cx))
            })
    }

    fn render_favourite(
        &self,
        room: &Room,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Palette {
            control,
            selected: pressed,
            ..
        } = *palette;
        let selected = self.selected.as_ref() == Some(&room.id);
        let unread = room.unread > 0 || room.highlight;
        let room_id = room.id.clone();
        let name = room.name.clone();
        let tile = div()
            .id(ElementId::from(SharedString::from(format!(
                "favourite-{}",
                room.id
            ))))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .h(px(44.))
            .rounded(px(9.));

        raised(tile, selected, palette)
            .when(!selected, |this| {
                this.bg(control).hover(|style| style.bg(pressed))
            })
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.select_room(room_id.clone(), cx)))
            .child(avatar(&room.name, px(22.), room.direct))
            .when(unread, |this| {
                this.child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .right(px(6.))
                        .size(px(7.))
                        .rounded_full()
                        .bg(palette.accent),
                )
            })
    }

    fn render_spaces(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let spaces: Vec<_> = self
            .spaces
            .iter()
            .map(|space| self.space_button(Some(space), palette, cx))
            .collect();
        h_flex()
            .id("spaces")
            .flex_shrink_0()
            .overflow_x_scroll()
            .gap_1()
            .px_2p5()
            .pt_1()
            .pb_2()
            .child(self.space_button(None, palette, cx))
            .children(spaces)
    }

    fn space_button(
        &self,
        space: Option<&Space>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hover = palette.hover;
        let id = space.map(|space| space.id.clone());
        let active = self.active_space == id;
        let name: SharedString =
            space.map_or("All conversations".into(), |space| space.name.clone());
        let button = div()
            .id(ElementId::from(id.clone().unwrap_or("all-spaces".into())))
            .relative()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .w(px(30.))
            .h(px(28.))
            .rounded(px(8.));
        let button = raised(button, active, palette)
            .when(!active, |this| this.hover(|style| style.bg(hover)))
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.select_space(id.clone(), cx)));

        match space {
            Some(space) => button
                .when(active, |this| {
                    this.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(7.))
                            .bg(tint(&space.name).opacity(0.3)),
                    )
                })
                .child(avatar(&space.name, px(18.), false).opacity(if active { 1. } else { 0.5 })),
            None => button
                .text_color(if active {
                    palette.text
                } else {
                    palette.text_muted
                })
                .child(Icon::new(IconName::House).size_4()),
        }
    }

    fn render_search(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Palette {
            control, selected, ..
        } = *palette;
        div().px_1p5().child(
            h_flex()
                .id("search")
                .h(px(30.))
                .px_2()
                .gap_2()
                .rounded(px(8.))
                .bg(control)
                .hover(|style| style.bg(selected))
                .text_color(palette.text_muted)
                .on_click(cx.listener(|this, _, window, cx| this.open_layer(window, cx)))
                .child(Icon::new(IconName::Search).size_3p5())
                .child(div().flex_1().child("Search"))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(palette.text_faint)
                        .child(if cfg!(target_os = "macos") {
                            "⌘K"
                        } else {
                            "Ctrl K"
                        }),
                ),
        )
    }

    fn render_account(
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
            .h(px(30.))
            .pl_2()
            .child(avatar(&name, px(18.), true))
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(palette.text_faint)
                    .child(user_id),
            )
            .child(
                icon_button("sign-out", IconName::LogOut, palette)
                    .on_click(cx.listener(|this, _, window, cx| this.confirm_sign_out(window, cx))),
            )
    }

    fn render_section(
        &self,
        section: Section,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rooms: Vec<_> = self
            .rooms
            .iter()
            .filter(|room| room.section == section && self.in_space(room))
            .map(|room| self.render_room(room, palette, cx))
            .collect();

        v_flex()
            .pt_2()
            .gap_1p5()
            .child(
                div()
                    .px_2()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text_muted)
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

        sidebar_row(ElementId::from(room.id.clone()), selected, palette)
            .on_click(cx.listener(move |this, _, _, cx| this.select_room(room_id.clone(), cx)))
            .child(avatar(&room.name, px(18.), room.direct))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(selected, |this| this.font_weight(FontWeight::MEDIUM))
                    .when(unread, |this| this.font_weight(FontWeight::SEMIBOLD))
                    .when(!unread && !selected, |this| {
                        this.text_color(palette.text.opacity(0.88))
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
                        .rounded_full()
                        .bg(palette.accent)
                        .text_color(palette.on_accent)
                        .font_weight(FontWeight::SEMIBOLD)
                } else {
                    count.text_color(palette.text_muted)
                })
            })
    }
}
