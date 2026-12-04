use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenu, ContextMenuExt, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, InteractiveElementExt as _, h_flex, v_flex};
use gpui_kit::{
    Anchor, Animation, AnimationExt as _, AnyElement, Context, Div, ElementId, Empty, FontWeight,
    SharedString, Stateful, Window, div, ease_out_quint, prelude::*, px,
};

use super::shell::{AppShell, NewConversation, OpenSettings, RoomAction, ToggleSidebar};
use super::widgets::{hint_for, icon_button, list_row, list_row_text, raised, shortcut};
use crate::model::{Room, Space, Trust};
use crate::theme::{HEADER_HEIGHT, Palette, SIDEBAR_DEFAULT_WIDTH};

pub(super) struct ResizeSidebar;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Filter {
    #[default]
    All,
    Unread,
    People,
    Rooms,
}

impl Filter {
    const EVERY: [Filter; 4] = [Filter::All, Filter::Unread, Filter::People, Filter::Rooms];

    fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Unread => "Unread",
            Filter::People => "People",
            Filter::Rooms => "Rooms",
        }
    }

    fn shows(self, direct: bool, unread: bool) -> bool {
        match self {
            Filter::All => true,
            Filter::Unread => unread,
            Filter::People => direct,
            Filter::Rooms => !direct,
        }
    }
}

fn is_unread(room: &Room) -> bool {
    room.unread > 0 || room.highlight
}

impl AppShell {
    pub(super) fn render_sidebar(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = Palette::of(cx);
        let width = px(self.prefs.sidebar_width);
        let filter = self.filter;
        let invitations: Vec<_> = self
            .invites
            .list
            .iter()
            .filter(|invitation| filter.shows(invitation.direct, true))
            .map(|invitation| self.render_invitation_row(invitation, &palette, cx))
            .collect();
        let rooms: Vec<_> = self
            .rooms
            .iter()
            .filter(|room| {
                // The open conversation stays listed once it is read.
                let unread = is_unread(room) || self.selected.as_ref() == Some(&room.id);
                self.in_space(room) && filter.shows(room.direct, unread)
            })
            .map(|room| self.render_room(room, &palette, cx))
            .collect();
        let empty = (invitations.is_empty() && rooms.is_empty()).then(|| match filter {
            Filter::Unread => "Nothing unread.",
            _ if self.space().is_some() => "No conversation in this space.",
            _ => "No conversation yet.",
        });

        let sidebar = v_flex()
            .w(width)
            .h_full()
            .flex_shrink_0()
            .child(
                self.drag_region("sidebar-top", cx)
                    .flex_shrink_0()
                    .h(HEADER_HEIGHT),
            )
            .child(self.render_search(&palette, cx))
            .child(self.render_filters(&palette, cx))
            .child(
                v_flex()
                    .id("room-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .gap_0p5()
                    .when(self.trust == Trust::Unverified, |this| {
                        this.child(
                            h_flex()
                                .id("verify-session")
                                .flex_shrink_0()
                                .gap_2()
                                .h(px(36.))
                                .px_2p5()
                                .mb_1()
                                .rounded(px(12.))
                                .bg(palette.control)
                                .hover(|style| style.bg(palette.selected))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.open_verify(window, cx)),
                                )
                                .child(
                                    Icon::new(IconName::ShieldAlert)
                                        .size_3p5()
                                        .text_color(palette.danger),
                                )
                                .child("Verify this session"),
                        )
                    })
                    .children(self.render_notifications_hint(&palette, cx))
                    .children(invitations)
                    .children(rooms)
                    .when_some(empty, |this, empty| {
                        this.child(
                            div()
                                .px_2()
                                .pt_3()
                                .text_color(palette.text_faint)
                                .child(empty),
                        )
                    }),
            )
            .child(self.render_footer(&palette, cx));

        if !self.sidebar_toggled {
            return sidebar.into_any_element();
        }
        div()
            .id("sidebar-slot")
            .flex()
            .flex_shrink_0()
            .justify_end()
            .overflow_hidden()
            .child(sidebar)
            .with_animation(
                "sidebar-in",
                Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                move |this, delta| this.w(width * delta).opacity(delta),
            )
            .into_any_element()
    }

    pub(super) fn render_sidebar_handle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .left(self.sidebar_width() - px(4.))
            .w(px(8.))
            .occlude()
            .cursor_col_resize()
            .on_drag(ResizeSidebar, |_, _, _, cx| cx.new(|_| Empty))
            .on_double_click(
                cx.listener(|this, _, _, cx| this.resize_sidebar(SIDEBAR_DEFAULT_WIDTH, cx)),
            )
    }

    pub(super) fn render_sidebar_toggle(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let label = if self.prefs.sidebar_hidden {
            "Show sidebar"
        } else {
            "Hide sidebar"
        };
        icon_button("toggle-sidebar", IconName::PanelLeft, palette)
            .absolute()
            .top(px(10.))
            // Sits after the window buttons, which macOS draws on the left.
            .left(px(if cfg!(target_os = "macos") { 78. } else { 10. }))
            .tooltip(hint_for(label, ToggleSidebar))
            .on_click(
                cx.listener(|this, _, window, cx| this.toggle_sidebar(&ToggleSidebar, window, cx)),
            )
    }

    fn room_menu(
        &self,
        element: Stateful<Div>,
        room: &Room,
        cx: &mut Context<Self>,
    ) -> ContextMenu<Stateful<Div>> {
        let shell = cx.weak_entity();
        let room_id = room.id.clone();
        let favourite = room.favourite;
        let muted = room.muted;
        let unread = is_unread(room);
        element.context_menu(move |menu, _, _| {
            let item = |label: &'static str, icon: IconName, action: RoomAction| {
                let (shell, room_id) = (shell.clone(), room_id.clone());
                PopupMenuItem::new(label)
                    .icon(icon)
                    .on_click(move |_, window, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            this.run_room_action(&room_id, action, window, cx)
                        });
                    })
            };
            menu.when(unread, |menu| {
                menu.item(item(
                    "Mark as read",
                    IconName::CheckCheck,
                    RoomAction::MarkRead,
                ))
            })
            .item(if favourite {
                item(
                    "Remove from favourites",
                    IconName::StarOff,
                    RoomAction::SetFavourite(false),
                )
            } else {
                item(
                    "Add to favourites",
                    IconName::Star,
                    RoomAction::SetFavourite(true),
                )
            })
            .item(if muted {
                item("Unmute", IconName::Bell, RoomAction::SetMuted(false))
            } else {
                item("Mute", IconName::BellOff, RoomAction::SetMuted(true))
            })
            .item(item("Copy link", IconName::Link, RoomAction::CopyLink))
            .separator()
            .item(item("Leave conversation…", IconName::LogOut, RoomAction::Leave).danger())
        })
    }

    fn render_search(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Palette {
            control, selected, ..
        } = *palette;
        h_flex()
            .flex_shrink_0()
            .gap_1p5()
            .px_2()
            .child(
                h_flex()
                    .id("search")
                    .flex_1()
                    .h(px(32.))
                    .px_2p5()
                    .gap_2()
                    .rounded(px(10.))
                    .bg(control)
                    .hover(|style| style.bg(selected))
                    .text_color(palette.text_muted)
                    .on_click(cx.listener(|this, _, window, cx| this.open_layer("", window, cx)))
                    .child(Icon::new(IconName::Search).size_3p5())
                    .child(div().flex_1().text_size(px(13.5)).child("Search"))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(palette.text_faint)
                            .child(shortcut("K")),
                    ),
            )
            .child(
                icon_button("new-chat", IconName::SquarePen, palette)
                    .size(px(32.))
                    .rounded(px(10.))
                    .bg(control)
                    .tooltip(hint_for("New conversation", NewConversation))
                    .on_click(cx.listener(|this, _, window, cx| this.open_layer("@", window, cx))),
            )
    }

    fn render_filters(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Palette {
            control, selected, ..
        } = *palette;
        let unread = self.invites.list.len()
            + self
                .rooms
                .iter()
                .filter(|room| self.in_space(room) && is_unread(room))
                .count();
        h_flex()
            .flex_shrink_0()
            .gap(px(5.))
            .px_2()
            .pt_2()
            .pb_1p5()
            .children(Filter::EVERY.into_iter().map(|filter| {
                let active = self.filter == filter;
                h_flex()
                    .id(filter.label())
                    .flex_shrink_0()
                    .gap(px(5.))
                    .h(px(26.))
                    .px(px(11.))
                    .rounded_full()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .map(|this| {
                        if active {
                            this.bg(palette.ink).text_color(palette.on_ink)
                        } else {
                            this.bg(control).hover(|style| style.bg(selected))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.filter = filter;
                        cx.notify();
                    }))
                    .child(filter.label())
                    .when(filter == Filter::Unread && unread > 0, |this| {
                        this.child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(!active, |this| this.text_color(palette.accent))
                                .child(unread.to_string()),
                        )
                    })
            }))
    }

    fn render_room(
        &self,
        room: &Room,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.selected.as_ref() == Some(&room.id);
        let unread = is_unread(room);
        let room_id = room.id.clone();
        let line = || div().flex_1().min_w_0().truncate();
        let preview = match self.draft_preview(&room.id) {
            Some(draft) => h_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .flex_shrink_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.draft)
                        .child("Draft:"),
                )
                .child(line().text_color(palette.text_muted).child(draft)),
            None if room.preview.is_empty() => line()
                .text_color(palette.text_faint)
                .child(room.subtitle.clone()),
            None => line()
                .text_color(if unread {
                    palette.text
                } else {
                    palette.text_muted
                })
                .child(room.preview.clone()),
        };
        let detail = div()
            .child(preview)
            .when(unread, |this| {
                let count = room.unread.max(1);
                let quiet = room.muted && !room.highlight;
                this.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(5.))
                        .rounded_full()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .map(|this| {
                            if quiet {
                                this.bg(palette.selected).text_color(palette.text_muted)
                            } else {
                                this.bg(palette.accent).text_color(palette.on_accent)
                            }
                        })
                        .child(if room.highlight {
                            format!("@ {count}")
                        } else {
                            count.to_string()
                        }),
                )
            })
            .when(room.muted, |this| {
                this.child(
                    Icon::new(IconName::BellOff)
                        .flex_shrink_0()
                        .size(px(11.))
                        .text_color(palette.text_faint),
                )
            })
            .when(room.favourite, |this| {
                this.child(
                    Icon::new(IconName::Pin)
                        .flex_shrink_0()
                        .size(px(11.))
                        .text_color(palette.text_faint),
                )
            });

        let row = list_row(ElementId::from(room.id.clone()), selected, palette)
            .on_click(cx.listener(move |this, _, _, cx| this.select_room(room_id.clone(), cx)))
            .child(
                self.media
                    .avatar(room.avatar.as_ref(), &room.name, px(36.), room.direct),
            )
            .child(list_row_text(
                room.name.clone(),
                room.time.clone(),
                unread || selected,
                detail,
                palette,
            ));
        self.room_menu(row, room, cx)
    }

    fn render_footer(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .flex_shrink_0()
            .gap_1p5()
            .px_2()
            .pt_1()
            .pb_2p5()
            .child(self.render_account(palette, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .when(!self.spaces.is_empty(), |this| {
                        this.child(self.render_spaces(palette, cx))
                    }),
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
        let picture = self
            .account
            .as_ref()
            .and_then(|account| account.avatar.as_ref());
        let shell = cx.weak_entity();

        Button::new("account")
            .ghost()
            .rounded(px(16.))
            .h(px(32.))
            .pl(px(5.))
            .pr_2p5()
            .bg(palette.hover)
            .child(
                h_flex()
                    .gap_2()
                    .child(self.media.avatar(picture, &name, px(22.), true))
                    .child(
                        div()
                            .max_w(px(120.))
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name),
                    )
                    .child(
                        Icon::new(IconName::ChevronsUpDown)
                            .size_3()
                            .text_color(palette.text_faint),
                    ),
            )
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                let (shell, settings) = (shell.clone(), shell.clone());
                menu.label(user_id.clone())
                    .separator()
                    .item(
                        PopupMenuItem::new("Settings…")
                            .icon(IconName::Settings)
                            .on_click(move |_, window, cx| {
                                let _ = settings.update(cx, |this, cx| {
                                    this.open_settings(&OpenSettings, window, cx)
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Sign out…")
                            .icon(IconName::LogOut)
                            .danger()
                            .on_click(move |_, window, cx| {
                                let _ =
                                    shell.update(cx, |this, cx| this.confirm_sign_out(window, cx));
                            }),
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
            .max_w_full()
            .overflow_x_scroll()
            .gap_0p5()
            .h(px(32.))
            .px(px(3.))
            .rounded_full()
            .bg(palette.hover)
            .child(self.space_button(None, palette, cx))
            .children(spaces)
    }

    fn space_button(
        &self,
        space: Option<&Space>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = space.map(|space| space.id.clone());
        let active = self.active_space == id;
        let name: SharedString =
            space.map_or("All conversations".into(), |space| space.name.clone());
        let button = div()
            .id(ElementId::from(id.clone().unwrap_or("all-spaces".into())))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .size(px(26.))
            .rounded_full();
        let button = raised(button, active, palette)
            .when(!active, |this| {
                this.opacity(0.55).hover(|style| style.opacity(1.))
            })
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.select_space(id.clone(), cx)));

        match space {
            Some(space) => {
                button.child(
                    self.media
                        .avatar(space.avatar.as_ref(), &space.name, px(20.), true),
                )
            }
            None => button.child(Icon::new(IconName::House).size_3p5()),
        }
    }
}
