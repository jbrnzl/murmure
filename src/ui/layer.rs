use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::command::{self, CommandGroup, CommandItem};
use gpui_kit::component::{Icon, IndexPath, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Animation, AnimationExt as _, BoxShadow, Context, Focusable as _, MouseButton, SharedString,
    Window, black, div, ease_out_quint, prelude::*, px,
};

use super::media::Media;
use super::search::FindInConversation;
use super::shell::{AppShell, NewConversation, OpenSettings, ToggleLayer};
use super::widgets::with_presence;
use crate::matrix::Command;
use crate::model::{Presence, Trust};
use crate::theme::Palette;

#[derive(Clone)]
pub(super) enum LayerAction {
    OpenRoom(SharedString),
    StartChat(String),
    ToggleInfo,
    Find,
    SetFavourite(bool),
    SetMuted(bool),
    Verify,
    Settings,
    SignOut,
    OpenInvitation(SharedString),
}

enum Lead {
    Avatar {
        direct: bool,
        picture: Option<SharedString>,
        presence: Option<Presence>,
    },
    Icon(IconName),
}

struct LayerRow {
    lead: Lead,
    title: SharedString,
    detail: Option<SharedString>,
    badge: Option<&'static str>,
    action: LayerAction,
}

impl LayerRow {
    fn command(title: &'static str, icon: IconName, action: LayerAction) -> Self {
        Self {
            lead: Lead::Icon(icon),
            title: title.into(),
            detail: None,
            badge: None,
            action,
        }
    }

    fn into_item(self, palette: Palette, media: Media) -> CommandItem {
        let Self {
            lead,
            title,
            detail,
            badge,
            ..
        } = self;
        CommandItem::new().label(title.clone()).child(move |_, _| {
            let lead = match &lead {
                Lead::Avatar {
                    direct,
                    picture,
                    presence,
                } => {
                    let face = media.avatar(picture.as_ref(), &title, px(22.), *direct);
                    with_presence(face, *presence, px(22.), palette.layer, &palette)
                }
                Lead::Icon(icon) => div()
                    .flex()
                    .flex_shrink_0()
                    .justify_center()
                    .w(px(22.))
                    .text_color(palette.text_muted)
                    .child(Icon::new(*icon).size_4()),
            };
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(lead)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(title.clone()))
                        .when_some(detail.clone(), |this, detail| {
                            this.child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(palette.text_muted)
                                    .child(detail),
                            )
                        }),
                )
                .when_some(badge, |this, badge| {
                    this.child(
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(5.))
                            .bg(palette.control)
                            .text_size(px(10.5))
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(palette.text_muted)
                            .child(badge),
                    )
                })
        })
    }
}

impl AppShell {
    pub(super) fn toggle_layer(
        &mut self,
        _: &ToggleLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.layer_open {
            self.close_layer(window, cx);
        } else {
            self.open_layer("", window, cx);
        }
    }

    pub(super) fn new_conversation(
        &mut self,
        _: &NewConversation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_layer("@", window, cx);
    }

    pub(super) fn open_layer(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.account.is_none() {
            return;
        }
        self.close_popups(window, cx);
        self.command.update(cx, |state, cx| {
            state.set_query(query, window, cx);
            state.focus(window, cx);
        });
        self.layer_open = true;
        cx.notify();
    }

    pub(super) fn close_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.layer_open = false;
        self.focus_conversation(window, cx);
        cx.notify();
    }

    pub(super) fn focus_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.room().is_some() {
            self.composer.focus_handle(cx).focus(window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
    }

    fn run_layer_action(&mut self, index: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self
            .layer_actions
            .get(index.section)
            .and_then(|rows| rows.get(index.row))
            .cloned()
        else {
            return;
        };
        match action {
            LayerAction::OpenRoom(room_id) => self.select_room(room_id, cx),
            LayerAction::StartChat(user_id) => self.matrix.send(Command::StartChat(user_id)),
            LayerAction::ToggleInfo => self.toggle_info(cx),
            LayerAction::Find => {
                self.close_layer(window, cx);
                self.find_in_conversation(&FindInConversation, window, cx);
                return;
            }
            LayerAction::SetFavourite(favourite) => {
                if let Some(room_id) = self.selected.clone() {
                    self.matrix
                        .send(Command::SetFavourite { room_id, favourite });
                }
            }
            LayerAction::SetMuted(muted) => {
                if let Some(room_id) = self.selected.clone() {
                    self.matrix.send(Command::SetMuted { room_id, muted });
                }
            }
            LayerAction::Verify => {
                self.open_verify(window, cx);
                return;
            }
            LayerAction::Settings => {
                self.open_settings(&OpenSettings, window, cx);
                return;
            }
            LayerAction::SignOut => {
                self.layer_open = false;
                self.confirm_sign_out(window, cx);
                cx.notify();
                return;
            }
            LayerAction::OpenInvitation(room_id) => self.select_invitation(room_id, cx),
        }
        self.close_layer(window, cx);
    }

    fn layer_sections(&self, query: &str) -> Vec<(&'static str, Vec<LayerRow>)> {
        let query = query.trim();
        let needle = query.to_lowercase();
        let mut sections = Vec::new();

        if query.len() > 1 && query.starts_with('@') {
            sections.push((
                "New conversation",
                vec![LayerRow {
                    lead: Lead::Icon(IconName::SquarePen),
                    title: format!("Message {query}").into(),
                    detail: Some("Start an encrypted conversation".into()),
                    badge: Some("New"),
                    action: LayerAction::StartChat(query.to_owned()),
                }],
            ));
        }

        let rooms: Vec<_> = self
            .rooms
            .iter()
            .filter(|room| needle.is_empty() || room.name.to_lowercase().contains(&needle))
            .map(|room| LayerRow {
                lead: Lead::Avatar {
                    direct: room.direct,
                    picture: room.avatar.clone(),
                    presence: room.presence,
                },
                title: room.name.clone(),
                detail: (!room.subtitle.is_empty()).then(|| room.subtitle.clone()),
                badge: None,
                action: LayerAction::OpenRoom(room.id.clone()),
            })
            .collect();
        let mut conversations = self.invitation_rows(&needle);
        conversations.extend(rooms);
        if !conversations.is_empty() {
            sections.push(("Conversations", conversations));
        }

        if !needle.is_empty() {
            let info = if self.info_open {
                "Hide room info"
            } else {
                "Show room info"
            };
            let favourite = self.room().map(|room| room.favourite);
            let muted = self.room().map(|room| room.muted);
            let commands: Vec<_> = [
                self.room().is_some().then(|| {
                    LayerRow::command(info, IconName::PanelRight, LayerAction::ToggleInfo)
                }),
                self.room().is_some().then(|| {
                    LayerRow::command(
                        "Search in this conversation",
                        IconName::Search,
                        LayerAction::Find,
                    )
                }),
                favourite.map(|favourite| {
                    if favourite {
                        LayerRow::command(
                            "Remove from favourites",
                            IconName::StarOff,
                            LayerAction::SetFavourite(false),
                        )
                    } else {
                        LayerRow::command(
                            "Add to favourites",
                            IconName::Star,
                            LayerAction::SetFavourite(true),
                        )
                    }
                }),
                muted.map(|muted| {
                    if muted {
                        LayerRow::command("Unmute", IconName::Bell, LayerAction::SetMuted(false))
                    } else {
                        LayerRow::command("Mute", IconName::BellOff, LayerAction::SetMuted(true))
                    }
                }),
                (self.trust == Trust::Unverified).then(|| {
                    LayerRow::command(
                        "Verify this session",
                        IconName::ShieldAlert,
                        LayerAction::Verify,
                    )
                }),
                Some(LayerRow::command(
                    "Settings",
                    IconName::Settings,
                    LayerAction::Settings,
                )),
                Some(LayerRow::command(
                    "Sign out",
                    IconName::LogOut,
                    LayerAction::SignOut,
                )),
            ]
            .into_iter()
            .flatten()
            .filter(|row| row.title.to_lowercase().contains(&needle))
            .collect();
            if !commands.is_empty() {
                sections.push(("Commands", commands));
            }
        }

        sections
    }

    fn invitation_rows(&self, needle: &str) -> Vec<LayerRow> {
        self.invites
            .list
            .iter()
            .filter(|invitation| {
                needle.is_empty() || invitation.name.to_lowercase().contains(needle)
            })
            .map(|invitation| LayerRow {
                lead: Lead::Avatar {
                    direct: invitation.direct,
                    picture: None,
                    presence: None,
                },
                title: invitation.name.clone(),
                detail: if invitation.inviter_id.is_empty() {
                    None
                } else if invitation.direct {
                    Some(invitation.inviter_id.clone())
                } else {
                    Some(format!("Invited by {}", invitation.inviter_name).into())
                },
                badge: Some("Invite"),
                action: LayerAction::OpenInvitation(invitation.id.clone()),
            })
            .collect()
    }

    pub(super) fn render_layer(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);
        let query = self.command.read(cx).query(cx);
        let sections = self.layer_sections(&query);
        self.layer_actions = sections
            .iter()
            .map(|(_, rows)| rows.iter().map(|row| row.action.clone()).collect())
            .collect();

        let shell = cx.weak_entity();
        let mut list = command::Command::new(&self.command)
            .filterable(false)
            .large()
            .placeholder("Find a conversation, or type @name:server to start one")
            .max_h(px(420.))
            .rounded(px(22.))
            .bg(palette.layer)
            .border_color(palette.surface_border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(18.), black().opacity(0.22)).blur_radius(px(48.)),
            ])
            .on_query({
                let shell = shell.clone();
                move |_, _, cx| {
                    let _ = shell.update(cx, |_, cx| cx.notify());
                }
            })
            .on_confirm({
                let shell = shell.clone();
                move |index, window, cx| {
                    let _ = shell.update(cx, |this, cx| this.run_layer_action(index, window, cx));
                }
            })
            .on_cancel(move |window, cx| {
                let _ = shell.update(cx, |this, cx| this.close_layer(window, cx));
            })
            .empty(move |_, _, _| {
                div()
                    .px_4()
                    .py_6()
                    .text_center()
                    .text_color(palette.text_muted)
                    .child("No match. Type a Matrix ID like @name:server to start a conversation.")
            })
            .footer(move |_, _, _| {
                h_flex()
                    .gap_4()
                    .px_4()
                    .py_2p5()
                    .border_t_1()
                    .border_color(palette.separator)
                    .text_size(px(11.5))
                    .text_color(palette.text_faint)
                    .child("↑↓ choose")
                    .child("↩ open")
                    .child("esc close")
            });
        for (heading, rows) in sections {
            list = list.group(
                CommandGroup::new().label(heading).items(
                    rows.into_iter()
                        .map(|row| row.into_item(palette, self.media.clone())),
                ),
            );
        }

        div()
            .id("layer-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(84.))
            .pl(self.sidebar_width())
            .bg(palette.backdrop)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_layer(window, cx)),
            )
            .child(
                div()
                    .id("layer")
                    .w_full()
                    .max_w(px(620.))
                    .mx_4()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(list)
                    .with_animation(
                        "layer-in",
                        Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                        |this, delta| this.opacity(delta).mt(px(-10. * (1. - delta))),
                    ),
            )
    }
}
