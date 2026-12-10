use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Context, Div, FontWeight, ListOffset, SharedString, Stateful, WeakEntity, Window, div,
    prelude::*, px,
};

use super::message::{MessageAction, act};
use super::shell::AppShell;
use crate::matrix::{Command, MessageId};
use crate::model::{Message, Row};
use crate::theme::Palette;

pub(super) struct ThreadView {
    pub(super) root: SharedString,
    pub(super) behind: Rc<Vec<Row>>,
    top: ListOffset,
    at_end: bool,
}

impl AppShell {
    pub(super) fn open_thread(
        &mut self,
        id: MessageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let MessageId::EventId(event_id) = &id else {
            return;
        };
        if self.thread.is_some() {
            return;
        }
        self.stash_draft(cx);
        self.close_search(cx);
        self.stop_video(cx);
        let (top, at_end) = {
            let scroller = self.scroller.read(cx);
            (scroller.logical_scroll_top(), scroller.is_following_tail())
        };
        self.thread = Some(ThreadView {
            root: event_id.to_string().into(),
            behind: std::mem::replace(&mut self.rows, Rc::new(Vec::new())),
            top,
            at_end,
        });
        self.timeline_loaded = false;
        self.loading_older = false;
        self.arrived = None;
        self.drop_compose(cx);
        self.scroller.update(cx, |state, cx| state.reset(0, cx));
        self.matrix.send(Command::OpenThread(id));
        self.restore_draft(cx);
        self.composer
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(super) fn close_thread(&mut self, cx: &mut Context<Self>) {
        if self.thread.is_none() {
            return;
        }
        self.stash_draft(cx);
        self.close_search(cx);
        self.stop_video(cx);
        let Some(thread) = self.thread.take() else {
            return;
        };
        self.matrix.send(Command::CloseThread);
        self.rows = thread.behind;
        self.timeline_loaded = true;
        self.loading_older = false;
        self.drop_compose(cx);
        let count = self.rows.len();
        self.scroller.update(cx, |state, cx| {
            state.reset(count, cx);
            if !thread.at_end {
                state.scroll_to_offset(thread.top, cx);
            }
        });
        self.restore_draft(cx);
        cx.notify();
    }

    pub(super) fn draft_key(&self) -> Option<SharedString> {
        let room_id = self.selected.as_ref()?;
        Some(match &self.thread {
            Some(thread) => format!("{room_id}/{}", thread.root).into(),
            None => room_id.clone(),
        })
    }
}

pub(super) fn thread_chip(
    key: &SharedString,
    message: &Message,
    palette: &Palette,
    shell: &WeakEntity<AppShell>,
) -> Option<Stateful<Div>> {
    let thread = message.thread.as_ref()?;
    let hover = palette.hover;
    let count = match thread.replies {
        1 => "1 reply".to_owned(),
        count => format!("{count} replies"),
    };
    Some(
        h_flex()
            .id("thread")
            .gap_1p5()
            .max_w(px(420.))
            .h(px(26.))
            .mt(px(3.))
            .px_2()
            .rounded_full()
            .text_size(px(12.))
            .cursor_pointer()
            .hover(|style| style.bg(hover))
            .on_click(act(shell, key, MessageAction::Thread))
            .child(
                Icon::new(IconName::MessagesSquare)
                    .size_3p5()
                    .text_color(palette.text_muted),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(count),
            )
            .when_some(thread.latest.as_ref(), |this, latest| {
                this.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(palette.text_muted)
                        .child(format!("{}: {}", latest.sender, latest.excerpt)),
                )
            }),
    )
}
