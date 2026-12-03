use std::collections::HashMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenu, ContextMenuExt, PopupMenuItem};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::{Context, Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px};

use super::shell::AppShell;
use super::widgets::{avatar, sidebar_row};
use crate::matrix::Command;
use crate::model::Invitation;
use crate::theme::{HEADER_HEIGHT, Palette};

#[derive(Default)]
pub(super) struct Invites {
    pub(super) list: Vec<Invitation>,
    answering: HashMap<SharedString, bool>,
}

impl AppShell {
    pub(super) fn invitation(&self) -> Option<&Invitation> {
        let selected = self.selected.as_ref()?;
        self.invites
            .list
            .iter()
            .find(|invitation| &invitation.id == selected)
    }

    pub(super) fn set_invitations(&mut self, invitations: Vec<Invitation>, cx: &mut Context<Self>) {
        let was_selected = self.invitation().is_some();
        self.invites
            .answering
            .retain(|id, _| invitations.iter().any(|invitation| &invitation.id == id));
        self.invites.list = invitations;
        if !was_selected || self.invitation().is_some() {
            return;
        }
        // The selected invitation was answered, here or on another device.
        match self.selected.clone().filter(|_| self.room().is_some()) {
            Some(room_id) => {
                self.matrix.send(Command::OpenRoom(room_id));
                if self.info_open {
                    self.matrix.send(Command::LoadMembers);
                }
            }
            None => self.close_timeline(cx),
        }
    }

    pub(super) fn invite_failed(&mut self, room_id: &SharedString) {
        self.invites.answering.remove(room_id);
    }

    pub(super) fn select_invitation(&mut self, room_id: SharedString, cx: &mut Context<Self>) {
        if self.selected.as_ref() == Some(&room_id) {
            return;
        }
        self.close_timeline(cx);
        self.selected = Some(room_id);
        cx.notify();
    }

    fn answer_invitation(&mut self, room_id: SharedString, accept: bool, cx: &mut Context<Self>) {
        if self.invites.answering.contains_key(&room_id) {
            return;
        }
        if accept {
            self.select_invitation(room_id.clone(), cx);
        }
        self.invites.answering.insert(room_id.clone(), accept);
        self.matrix.send(Command::AnswerInvite { room_id, accept });
        cx.notify();
    }

    pub(super) fn render_invitations(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.invites.list.is_empty() {
            return None;
        }
        let rows: Vec<_> = self
            .invites
            .list
            .iter()
            .map(|invitation| self.render_invitation_row(invitation, palette, cx))
            .collect();

        Some(
            v_flex()
                .pt_2()
                .gap_1p5()
                .child(
                    div()
                        .px_2()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.text_muted)
                        .child("Invitations"),
                )
                .children(rows),
        )
    }

    fn render_invitation_row(
        &self,
        invitation: &Invitation,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.selected.as_ref() == Some(&invitation.id);
        let answering = self.invites.answering.contains_key(&invitation.id);
        let room_id = invitation.id.clone();
        let id = SharedString::from(format!("invitation-{}", invitation.id));

        let row = sidebar_row(ElementId::from(id), selected, palette)
            .when(answering, |this| this.opacity(0.5))
            .on_click(
                cx.listener(move |this, _, _, cx| this.select_invitation(room_id.clone(), cx)),
            )
            .child(avatar(&invitation.name, px(18.), invitation.direct))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(selected, |this| this.font_weight(FontWeight::MEDIUM))
                    .when(!selected, |this| {
                        this.text_color(palette.text.opacity(0.88))
                    })
                    .child(invitation.name.clone()),
            );
        self.invitation_menu(row, invitation, cx)
    }

    fn invitation_menu(
        &self,
        element: Stateful<Div>,
        invitation: &Invitation,
        cx: &mut Context<Self>,
    ) -> ContextMenu<Stateful<Div>> {
        let shell = cx.weak_entity();
        let room_id = invitation.id.clone();
        let answering = self.invites.answering.contains_key(&invitation.id);
        element.context_menu(move |menu, _, _| {
            let item = |label: &'static str, icon: IconName, accept: bool| {
                let (shell, room_id) = (shell.clone(), room_id.clone());
                PopupMenuItem::new(label)
                    .icon(icon)
                    .disabled(answering)
                    .on_click(move |_, _, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            this.answer_invitation(room_id.clone(), accept, cx)
                        });
                    })
            };
            menu.item(item("Accept", IconName::Check, true)).item(item(
                "Decline",
                IconName::X,
                false,
            ))
        })
    }

    pub(super) fn render_invitation(
        &self,
        invitation: &Invitation,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let answering = self.invites.answering.get(&invitation.id).copied();
        let kind = if invitation.direct {
            "Direct chat"
        } else if invitation.space {
            "Space"
        } else {
            "Room"
        };
        let button = |id: &'static str, label: &'static str, accept: bool| {
            let room_id = invitation.id.clone();
            Button::new(id)
                .label(label)
                .rounded(px(16.))
                .flex_1()
                .loading(answering == Some(accept))
                .disabled(answering.is_some())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.answer_invitation(room_id.clone(), accept, cx)
                }))
        };
        let actions = h_flex()
            .gap_2()
            .pt_5()
            .child(button("invitation-decline", "Decline", false).outline())
            .child(button("invitation-accept", "Accept", true).primary());

        let summary = v_flex()
            .items_center()
            .child(avatar(&invitation.name, px(64.), invitation.direct))
            .child(
                div()
                    .max_w_full()
                    .pt_4()
                    .truncate()
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(invitation.name.clone()),
            )
            .child(
                div()
                    .mt_2()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .bg(palette.control)
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(format!("{kind} invitation")),
            )
            .when(!invitation.topic.is_empty(), |this| {
                this.child(
                    div()
                        .pt_3()
                        .text_center()
                        .line_clamp(4)
                        .text_color(palette.text_muted)
                        .child(invitation.topic.clone()),
                )
            });

        let inviter = v_flex()
            .child(
                div()
                    .pt_5()
                    .pb_1p5()
                    .pl_3()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_faint)
                    .child("Invited by"),
            )
            .child(
                h_flex()
                    .gap_2p5()
                    .h(px(46.))
                    .px_3()
                    .rounded(px(12.))
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.surface_border)
                    .child(avatar(&invitation.inviter_name, px(24.), true))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(div().truncate().child(invitation.inviter_name.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(palette.text_faint)
                                    .child(invitation.inviter_id.clone()),
                            ),
                    ),
            );

        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .pb(HEADER_HEIGHT)
            .child(
                v_flex()
                    .w(px(340.))
                    .child(summary)
                    .when(!invitation.inviter_id.is_empty(), |this| {
                        this.child(inviter)
                    })
                    .child(actions),
            )
    }
}
