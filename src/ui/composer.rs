use std::ops::Range;
use std::time::Duration;

use emojis::Emoji;
use gpui_kit::component::input::{
    Enter, Escape, IndentInline, InlineToken, InlineTokenContext, InputContent, MoveDown, MoveUp,
};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    Anchor, Animation, AnimationExt as _, AnyElement, App, BoxShadow, Context, Div, Entity,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, Window, anchored, black, deferred,
    div, ease_out_quint, point, prelude::*, px, relative,
};

use super::emoji::{self, EmojiPicked, EmojiPicker};
use super::message::{Compose, MessageAction};
use super::shell::AppShell;
use super::staged::{self, Staged};
use crate::matrix::{Mention, MessageId, Outgoing};
use crate::model::{Member, Quote, excerpt};
use crate::theme::Palette;

const SUGGESTED: usize = 8;
const TRIGGER_REACH: usize = 48;

#[derive(Clone, Copy, PartialEq)]
enum Trigger {
    Mention,
    Emoji,
}

enum Suggestion {
    Member(Member),
    Emoji(&'static Emoji),
}

pub(super) struct Suggest {
    range: Range<usize>,
    query: String,
    items: Vec<Suggestion>,
    selected: usize,
}

pub(super) struct Draft {
    content: InputContent,
    reply: Option<(MessageId, Quote)>,
    staged: Vec<Staged>,
}

pub(super) enum EmojiTarget {
    Composer,
    Reaction {
        key: SharedString,
        at: Point<Pixels>,
    },
}

fn trigger(head: &str) -> Option<(Trigger, usize)> {
    for (at, c) in head.char_indices().rev().take(TRIGGER_REACH) {
        if c.is_whitespace() {
            return None;
        }
        let kind = match c {
            '@' => Trigger::Mention,
            ':' => Trigger::Emoji,
            _ => continue,
        };
        if head[..at]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace())
        {
            continue;
        }
        let query = &head[at + 1..];
        let named = query.chars().count() >= 2
            && query
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '+' | '-'));
        return (kind == Trigger::Mention || named).then_some((kind, at));
    }
    None
}

impl AppShell {
    pub(super) fn refresh_suggest(&mut self, cx: &App) {
        let state = self.composer.read(cx);
        let cursor = state.cursor();
        let text = state.value();
        let found = text
            .get(..cursor)
            .filter(|_| state.selected_range().is_empty())
            .and_then(trigger)
            .filter(|(_, at)| {
                state.tokens().iter().all(|span| {
                    let token = span.range();
                    token.end <= *at || token.start >= cursor
                })
            });
        let Some((kind, at)) = found else {
            self.suggest_dismissed = None;
            self.suggest = None;
            return;
        };
        if self.suggest_dismissed == Some(at) {
            return;
        }
        self.suggest_dismissed = None;

        let query = text[at + 1..cursor].to_lowercase();
        let items = match kind {
            Trigger::Mention => self.mention_candidates(&query),
            Trigger::Emoji => emoji::search(&query, SUGGESTED)
                .into_iter()
                .map(Suggestion::Emoji)
                .collect(),
        };
        let selected = self
            .suggest
            .as_ref()
            .filter(|suggest| suggest.range.start == at && suggest.query == query)
            .map_or(0, |suggest| suggest.selected)
            .min(items.len().saturating_sub(1));
        self.suggest = (!items.is_empty()).then_some(Suggest {
            range: at..cursor,
            query,
            items,
            selected,
        });
    }

    fn mention_candidates(&self, query: &str) -> Vec<Suggestion> {
        let own = self.account.as_ref().map(|account| &account.user_id);
        let mut ranked: Vec<_> = self
            .members
            .iter()
            .filter(|member| Some(&member.user_id) != own)
            .filter_map(|member| {
                let name = member.name.to_lowercase();
                let id = member.user_id.trim_start_matches('@').to_lowercase();
                let rank = if name.starts_with(query) || id.starts_with(query) {
                    0
                } else if name.split_whitespace().any(|word| word.starts_with(query)) {
                    1
                } else if name.contains(query) || id.contains(query) {
                    2
                } else {
                    return None;
                };
                Some((rank, member))
            })
            .collect();
        ranked.sort_by_key(|(rank, _)| *rank);
        ranked
            .into_iter()
            .take(SUGGESTED)
            .map(|(_, member)| Suggestion::Member(member.clone()))
            .collect()
    }

    fn step_suggestion(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(suggest) = &mut self.suggest else {
            return;
        };
        let count = suggest.items.len();
        let step = if forward { 1 } else { count - 1 };
        suggest.selected = (suggest.selected + step) % count;
        cx.stop_propagation();
        cx.notify();
    }

    fn confirm_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selected) = self.suggest.as_ref().map(|suggest| suggest.selected) {
            cx.stop_propagation();
            self.pick_suggestion(selected, window, cx);
        }
    }

    // The trigger stays dismissed until the caret leaves it: the composer notifies on every blink.
    fn dismiss_suggest(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(suggest) = self.suggest.take() else {
            return false;
        };
        self.suggest_dismissed = Some(suggest.range.start);
        cx.notify();
        true
    }

    fn pick_suggestion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(suggest) = self.suggest.take() else {
            return;
        };
        let Some(item) = suggest.items.get(index) else {
            return;
        };
        let range = suggest.range.clone();
        match item {
            Suggestion::Member(member) => {
                let token = InlineToken::new(member.user_id.clone(), format!("@{}", member.name));
                self.composer.update(cx, |state, cx| {
                    if state
                        .replace_range_with_token(range, token, window, cx)
                        .is_ok()
                    {
                        state.insert(" ", window, cx);
                    }
                    state.focus(window, cx);
                });
            }
            Suggestion::Emoji(emoji) => {
                let emoji = *emoji;
                self.emoji.update(cx, |picker, _| picker.remember(emoji));
                self.composer.update(cx, |state, cx| {
                    state.set_selected_range(range, cx);
                    state.replace(emoji.as_str(), window, cx);
                    state.focus(window, cx);
                });
            }
        }
        cx.notify();
    }

    pub(super) fn suggest_keys(&self, input: Div, cx: &mut Context<Self>) -> Div {
        input
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.step_suggestion(false, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.step_suggestion(true, cx)))
            .capture_action(
                cx.listener(|this, _: &Enter, window, cx| this.confirm_suggestion(window, cx)),
            )
            .capture_action(
                cx.listener(|this, _: &IndentInline, window, cx| {
                    this.confirm_suggestion(window, cx)
                }),
            )
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.dismiss_suggest(cx) {
                    cx.stop_propagation();
                }
            }))
    }

    pub(super) fn outgoing(&self, cx: &App) -> Outgoing {
        let content = self.composer.read(cx).content();
        let text = content.text();
        let body = text.trim();
        let start = text.len() - text.trim_start().len();
        let mentions = content
            .tokens()
            .iter()
            .map(|span| Mention {
                range: span.range().start - start..span.range().end - start,
                user_id: span.token().id().to_string(),
            })
            .collect();
        Outgoing {
            body: body.to_owned(),
            mentions,
        }
    }

    pub(super) fn draft_preview(&self, room_id: &SharedString) -> Option<SharedString> {
        let draft = self.drafts.get(room_id)?;
        let text = excerpt(draft.content.text());
        Some(if !text.is_empty() {
            text
        } else if let Some(files) = staged::summary(&draft.staged) {
            files
        } else {
            "Reply".into()
        })
    }

    // Runs before the conversation closes; an edit in progress is dropped by `drop_compose`.
    pub(super) fn stash_draft(&mut self, cx: &mut Context<Self>) {
        self.suggest = None;
        self.suggest_dismissed = None;
        self.emoji_target = None;
        let Some(room_id) = self.draft_key() else {
            return;
        };
        let staged = std::mem::take(&mut self.staged);
        let (content, reply) = match &self.compose {
            Compose::Edit(..) => (InputContent::new(""), None),
            _ => {
                let content = self.composer.read(cx).content();
                self.fill_composer(InputContent::new(""), cx);
                match std::mem::replace(&mut self.compose, Compose::Message) {
                    Compose::Reply(to, quote) => (content, Some((to, quote))),
                    _ => (content, None),
                }
            }
        };
        if reply.is_some() || !staged.is_empty() || !content.text().trim().is_empty() {
            let draft = Draft {
                content,
                reply,
                staged,
            };
            self.drafts.insert(room_id, draft);
        }
    }

    pub(super) fn restore_draft(&mut self, cx: &mut Context<Self>) {
        let draft = self.draft_key().and_then(|key| self.drafts.remove(&key));
        let Some(draft) = draft else {
            return;
        };
        if let Some((to, quote)) = draft.reply {
            self.compose = Compose::Reply(to, quote);
        }
        self.staged = draft.staged;
        self.fill_composer(draft.content, cx);
    }

    pub(super) fn discard_draft(&mut self, room_id: &SharedString, cx: &mut Context<Self>) {
        let threads = format!("{room_id}/");
        let held = |key: &&SharedString| *key == room_id || key.starts_with(&threads);
        let keys: Vec<_> = self.drafts.keys().filter(held).cloned().collect();
        for key in keys {
            if let Some(draft) = self.drafts.remove(&key) {
                staged::discard(draft.staged, cx);
            }
        }
    }

    pub(super) fn discard_drafts(&mut self, cx: &mut Context<Self>) {
        for (_, draft) in std::mem::take(&mut self.drafts) {
            staged::discard(draft.staged, cx);
        }
    }

    // A room change has no window at hand to fill the composer with.
    fn fill_composer(&self, content: InputContent, cx: &mut Context<Self>) {
        let (window, composer) = (self.window, self.composer.clone());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                composer.update(cx, |state, cx| {
                    let end = content.text().len();
                    state.set_value(content, window, cx);
                    state.set_selected_range(end..end, cx);
                });
            });
        });
    }

    pub(super) fn open_emoji(
        &mut self,
        target: EmojiTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suggest = None;
        self.close_reactions(cx);
        self.emoji_target = Some(target);
        self.emoji.update(cx, |picker, cx| picker.reset(window, cx));
        cx.notify();
    }

    pub(super) fn close_popups(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let picking = self.emoji_target.take().is_some();
        if picking && self.room().is_some() {
            self.composer
                .update(cx, |state, cx| state.focus(window, cx));
        }
        let closed = picking || self.suggest.take().is_some();
        if closed {
            cx.notify();
        }
        closed
    }

    pub(super) fn emoji_picked(
        &mut self,
        _: &Entity<EmojiPicker>,
        event: &EmojiPicked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let emoji = event.0.as_str();
        match self.emoji_target.take() {
            Some(EmojiTarget::Composer) => self.composer.update(cx, |state, cx| {
                state.insert(emoji, window, cx);
                state.focus(window, cx);
            }),
            Some(EmojiTarget::Reaction { key, .. }) => {
                let launch = MessageAction::Launch(emoji.into(), None);
                self.run_message_action(&key, launch, window, cx);
                self.composer
                    .update(cx, |state, cx| state.focus(window, cx));
            }
            None => {}
        }
        cx.notify();
    }

    pub(super) fn render_composer_popover(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(EmojiTarget::Composer) = self.emoji_target {
            let picker = div()
                .absolute()
                .bottom(relative(1.))
                .right_4()
                .pb_1()
                .child(self.emoji.clone());
            return Some(deferred(picker).with_priority(1).into_any_element());
        }

        let suggest = self.suggest.as_ref()?;
        let Palette {
            hover,
            selected,
            text_muted,
            text_faint,
            ..
        } = *palette;
        let rows = suggest.items.iter().enumerate().map(|(index, item)| {
            let (lead, title, detail) = match item {
                Suggestion::Member(member) => (
                    self.media
                        .avatar(member.avatar.as_ref(), &member.name, px(22.), true),
                    member.name.clone(),
                    member.user_id.clone(),
                ),
                Suggestion::Emoji(emoji) => {
                    let emoji: &'static Emoji = emoji;
                    (
                        div()
                            .flex()
                            .flex_shrink_0()
                            .justify_center()
                            .w(px(22.))
                            .text_size(px(17.))
                            .child(SharedString::new_static(emoji.as_str())),
                        format!(":{}:", emoji.shortcode().unwrap_or_default()).into(),
                        SharedString::new_static(emoji.name()),
                    )
                }
            };
            h_flex()
                .id(("suggestion", index))
                .gap_2p5()
                .h(px(34.))
                .px_2()
                .rounded(px(8.))
                .map(|this| {
                    if index == suggest.selected {
                        this.bg(selected)
                    } else {
                        this.hover(|style| style.bg(hover))
                    }
                })
                // Keeps the press from taking the focus away from the composer.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(
                    cx.listener(move |this, _, window, cx| this.pick_suggestion(index, window, cx)),
                )
                .child(lead)
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(180.))
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(if index == suggest.selected {
                            text_muted
                        } else {
                            text_faint
                        })
                        .child(detail),
                )
        });

        let list = v_flex()
            .id("suggest")
            .occlude()
            .absolute()
            .bottom(relative(1.))
            .left_4()
            .w(px(340.))
            .p_1()
            .rounded(px(14.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.surface_border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(8.), black().opacity(0.16)).blur_radius(px(24.)),
            ])
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.dismiss_suggest(cx);
            }))
            .children(rows)
            .with_animation(
                "suggest-in",
                Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                |this, delta| this.opacity(delta),
            );
        Some(list.into_any_element())
    }

    pub(super) fn render_picker_backdrop(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let target = self.emoji_target.as_ref()?;
        let backdrop = div()
            .id("picker-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.close_popups(window, cx);
            }));
        Some(match target {
            EmojiTarget::Composer => backdrop,
            EmojiTarget::Reaction { at, .. } => backdrop.child(
                deferred(
                    anchored()
                        .position(*at)
                        .anchor(Anchor::TopRight)
                        .offset(point(px(12.), px(14.)))
                        .child(self.emoji.clone()),
                )
                .with_priority(1),
            ),
        })
    }
}

pub(super) fn mention_token(
    palette: &Palette,
) -> impl Fn(&InlineTokenContext, &mut Window, &mut App) -> Div + 'static {
    let accent = palette.accent;
    move |token, _, _| {
        div()
            .flex()
            .items_center()
            .h(token.line_height())
            .max_w(token.available_width())
            .px_1()
            .rounded(px(5.))
            .bg(accent.opacity(if token.is_selected() { 0.3 } else { 0.14 }))
            .text_color(accent)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(token.token().label().clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_open_after_whitespace_only() {
        assert!(matches!(trigger("@"), Some((Trigger::Mention, 0))));
        assert!(matches!(trigger("hi @bo"), Some((Trigger::Mention, 3))));
        assert!(matches!(trigger("@bob:local"), Some((Trigger::Mention, 0))));
        assert!(matches!(trigger("ok :smi"), Some((Trigger::Emoji, 3))));
        assert!(trigger("mail@bo").is_none());
        assert!(trigger("@bob hi").is_none());
        assert!(trigger("at 10:30").is_none());
        assert!(trigger(":s").is_none());
        assert!(trigger(":-)").is_none());
    }
}
