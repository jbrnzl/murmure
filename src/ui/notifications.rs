use gpui_kit::{Context, SharedString, SystemNotification, Window};

use super::shell::AppShell;
use crate::matrix::Command;
use crate::model::Room;
use crate::notify;

fn is_unread(room: &Room) -> bool {
    room.unread > 0 || room.highlight
}

impl AppShell {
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
        // Tagged by conversation, so a newer message replaces the banner of the previous one.
        cx.show_system_notification(SystemNotification {
            tag: room_id,
            title: title.into(),
            body: body.into(),
            actions: Vec::new(),
        });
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
        notify::set_badge(self.rooms.iter().filter(|room| is_unread(room)).count());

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
