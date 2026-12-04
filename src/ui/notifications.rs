use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{Context, SharedString, Window, div, prelude::*, px};

use super::panel::{self, Notice, Opening};
use super::shell::AppShell;
use super::widgets::{hint, icon_button};
use crate::matrix::Command;
use crate::model::Room;
use crate::notify;
use crate::theme::Palette;

fn is_unread(room: &Room) -> bool {
    room.unread > 0 || room.highlight
}

impl AppShell {
    pub(super) fn check_notifications(&mut self, cx: &mut Context<Self>) {
        let Some(allowed) = notify::authorize() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(allowed) = allowed.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.notifications_off = !allowed;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_notifications_hint(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if !self.notifications_off || self.prefs.notifications_hint_hidden {
            return None;
        }
        let selected = palette.selected;
        Some(
            h_flex()
                .id("notifications-hint")
                .flex_shrink_0()
                .gap_2()
                .h(px(36.))
                .pl_2p5()
                .pr_1p5()
                .mb_1()
                .rounded(px(12.))
                .bg(palette.control)
                .hover(move |style| style.bg(selected))
                .on_click(|_, _, cx| cx.open_url(&notify::settings_url()))
                .child(
                    Icon::new(IconName::BellOff)
                        .size_3p5()
                        .text_color(palette.text_muted),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child("Turn on notifications"),
                )
                .child(
                    icon_button("hide-notifications-hint", IconName::X, palette)
                        .size(px(20.))
                        .rounded_full()
                        .tooltip(hint("Hide"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.prefs.notifications_hint_hidden = true;
                            this.save_prefs(cx);
                        })),
                ),
        )
    }

    pub(super) fn open_from_notifications(window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.weak_entity();
        let handle = window.window_handle();
        cx.on_system_notification_response(move |response, cx| {
            let _ = handle.update(cx, |_, window, cx| {
                cx.activate(true);
                window.activate_window();
                let _ = shell.update(cx, |this, cx| {
                    if this.rooms.iter().any(|room| room.id == response.tag) {
                        this.select_room(response.tag.clone(), cx);
                    }
                });
            });
        });
    }

    pub(super) fn show_notification(
        &mut self,
        room_id: SharedString,
        title: String,
        body: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if window.is_window_active() && self.selected.as_ref() == Some(&room_id) {
            return;
        }
        self.notified.insert(room_id.clone());
        let body = if self.prefs.notification_text {
            body
        } else {
            "New message".to_owned()
        };
        let mut notice = Some(Notice {
            room_id,
            title: title.into(),
            body: body.into(),
        });
        if let Some((handle, panel)) = &self.panel {
            let _ = handle.update(cx, |_, window, cx| {
                let notice = notice.take().expect("the notice is shown once");
                panel.update(cx, |panel, cx| panel.show(notice, window, cx));
            });
        }
        // The panel closes its own window, which leaves a stale handle here.
        if let Some(notice) = notice {
            let opening = Opening {
                notice,
                rooms: self.rooms.clone(),
                matrix: self.matrix.clone(),
                media: self.media.clone(),
                shell: cx.weak_entity(),
                main: self.window,
            };
            self.panel = panel::open(opening, cx);
        }
    }

    pub(super) fn dismiss_notification(&mut self, room_id: &SharedString, cx: &mut Context<Self>) {
        if self.notified.remove(room_id) {
            cx.dismiss_system_notification(room_id).detach();
        }
    }

    pub(super) fn clear_notifications(&mut self, cx: &mut Context<Self>) {
        for room_id in std::mem::take(&mut self.notified) {
            cx.dismiss_system_notification(&room_id).detach();
        }
        notify::set_badge(0);
    }

    pub(super) fn unread_changed(
        &mut self,
        previous: &[Room],
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        // A muted conversation counts for the badge only when it mentions the user.
        let counted = |room: &&Room| is_unread(room) && (!room.muted || room.highlight);
        notify::set_badge(self.rooms.iter().filter(counted).count());

        // A notification can come before its unread count: only a count that drops clears it.
        let unread = |rooms: &[Room], id: &SharedString| {
            rooms.iter().any(|room| &room.id == id && is_unread(room))
        };
        let read: Vec<_> = self
            .notified
            .iter()
            .filter(|id| unread(previous, id) && !unread(&self.rooms, id))
            .cloned()
            .collect();
        for room_id in read {
            self.dismiss_notification(&room_id, cx);
        }

        self.read_selected(window);
    }

    pub(super) fn read_selected(&self, window: &Window) {
        if window.is_window_active()
            && let Some(room) = self.room().filter(|room| is_unread(room))
        {
            self.matrix.send(Command::MarkRead(room.id.clone()));
        }
    }
}
