use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Animation, AnimationExt as _, Context, Entity, Pixels, SharedString, Window, actions, div,
    ease_out_quint, prelude::*, px,
};

use super::shell::AppShell;
use super::widgets::{hint, icon_button};
use crate::model::Row;
use crate::theme::Palette;

actions!(murmure, [FindInConversation]);

const SEEK_BATCHES: u8 = 25;
const BAR_HEIGHT: Pixels = px(46.);

#[derive(Default)]
pub(super) struct Search {
    matches: Vec<SharedString>,
    current: Option<SharedString>,
    seeking: u8,
}

impl AppShell {
    pub(super) fn find_in_conversation(
        &mut self,
        _: &FindInConversation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.room().is_none() {
            return;
        }
        if self.search.is_none() {
            self.search = Some(Search::default());
            self.search_input
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.search_input
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(super) fn close_search(&mut self, cx: &mut Context<Self>) {
        if self.search.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn stop_seeking(&mut self) {
        if let Some(search) = &mut self.search {
            search.seeking = 0;
        }
    }

    pub(super) fn found(&self) -> Option<SharedString> {
        self.search.as_ref()?.current.clone()
    }

    pub(super) fn search_typed(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let matches = self.matches(cx);
                if let Some(search) = &mut self.search {
                    search.current = matches.last().cloned();
                    search.matches = matches;
                    search.seeking = 0;
                    self.show_match(cx);
                }
            }
            InputEvent::PressEnter { shift, .. } => self.step_search(!*shift, cx),
            _ => {}
        }
    }

    fn query(&self, cx: &Context<Self>) -> String {
        self.search_input.read(cx).value().trim().to_lowercase()
    }

    fn matches(&self, cx: &Context<Self>) -> Vec<SharedString> {
        let query = self.query(cx);
        if query.is_empty() {
            return Vec::new();
        }
        self.rows
            .iter()
            .flat_map(Row::messages)
            .filter(|(_, message)| !message.notice && message.body.to_lowercase().contains(&query))
            .map(|(key, _)| key.clone())
            .collect()
    }

    fn has_older(&self) -> bool {
        matches!(self.rows.first(), Some(Row::LoadOlder))
    }

    fn step_search(&mut self, older: bool, cx: &mut Context<Self>) {
        let can_seek = older && self.has_older() && !self.query(cx).is_empty();
        let Some(search) = &mut self.search else {
            return;
        };
        let last = search.matches.len().checked_sub(1);
        let next = match (search.position(), older) {
            (Some(index), true) => index.checked_sub(1),
            (Some(index), false) => last.map(|last| last.min(index + 1)),
            (None, _) => last,
        };
        match next {
            Some(index) => {
                search.current = Some(search.matches[index].clone());
                self.show_match(cx);
            }
            None if can_seek => {
                search.seeking = SEEK_BATCHES;
                self.load_older(cx);
            }
            None => {}
        }
        cx.notify();
    }

    /// Goes on to the match that older messages bring, loading more until one comes.
    pub(super) fn search_rows_changed(&mut self, cx: &mut Context<Self>) {
        if self.search.is_none() {
            return;
        }
        let matches = self.matches(cx);
        let has_older = self.has_older();
        let Some(search) = &mut self.search else {
            return;
        };
        search.matches = matches;
        let position = search.position();
        if search.seeking == 0 {
            if position.is_none() {
                search.current = search.matches.last().cloned();
            }
            return;
        }
        let older = match position {
            Some(index) => index.checked_sub(1),
            None => search.matches.len().checked_sub(1),
        };
        if let Some(index) = older {
            search.current = Some(search.matches[index].clone());
            search.seeking = 0;
            self.show_match(cx);
        } else if has_older && search.seeking > 1 {
            search.seeking -= 1;
            self.load_older(cx);
        } else {
            search.seeking = 0;
        }
    }

    fn show_match(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.found() else {
            return;
        };
        let holds = |row: &Row| row.messages().any(|(key, _)| *key == current);
        if let Some(index) = self.rows.iter().position(holds) {
            self.scroller.update(cx, |state, cx| {
                state.scroll_to_item(index, cx);
            });
        }
        cx.notify();
    }

    pub(super) fn render_find(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let search = self.search.as_ref()?;
        let count = search.matches.len();
        let status = if search.seeking > 0 {
            "Searching earlier…".to_owned()
        } else if self.query(cx).is_empty() {
            String::new()
        } else {
            match search.position() {
                Some(index) => format!("{} of {count}", count - index),
                None => "No match".to_owned(),
            }
        };
        let button = |id: &'static str, icon: IconName, label: &'static str| {
            icon_button(id, icon, palette)
                .size(px(26.))
                .rounded_full()
                .tooltip(hint(label))
        };
        let bar = h_flex()
            .w_full()
            .max_w(px(520.))
            .h(px(36.))
            .gap_0p5()
            .pl_3()
            .pr(px(5.))
            .rounded_full()
            .bg(palette.control)
            .child(
                Icon::new(IconName::Search)
                    .size_3p5()
                    .text_color(palette.text_muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.search_input).appearance(false)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px_1p5()
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .child(status),
            )
            .child(
                button("find-older", IconName::ChevronUp, "Earlier match")
                    .on_click(cx.listener(|this, _, _, cx| this.step_search(true, cx))),
            )
            .child(
                button("find-newer", IconName::ChevronDown, "Later match")
                    .on_click(cx.listener(|this, _, _, cx| this.step_search(false, cx))),
            )
            .child(
                button("find-close", IconName::X, "Close").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.close_search(cx);
                        this.focus_conversation(window, cx);
                    },
                )),
            );
        Some(
            h_flex()
                .id("find")
                .flex_shrink_0()
                .items_start()
                .justify_center()
                .px_4()
                .overflow_hidden()
                .child(bar)
                .with_animation(
                    "find-in",
                    Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                    |this, delta| this.h(BAR_HEIGHT * delta).opacity(delta),
                ),
        )
    }
}

impl Search {
    fn position(&self) -> Option<usize> {
        let current = self.current.as_ref()?;
        self.matches.iter().position(|key| key == current)
    }
}
