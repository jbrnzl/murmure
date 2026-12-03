use std::rc::Rc;
use std::time::Duration;

use emojis::{Emoji, Group, UnicodeVersion};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, BoxShadow, Context, Entity, EventEmitter,
    FontWeight, Pixels, ScrollStrategy, SharedString, Subscription, UniformListScrollHandle,
    WeakEntity, Window, black, div, ease_out_quint, prelude::*, px, uniform_list,
};

use super::widgets::hint;
use crate::theme::Palette;

const COLUMNS: usize = 8;
const CELL: Pixels = px(34.);
const ROW_HEIGHT: Pixels = px(32.);
const PADDING: Pixels = px(8.);
// Newer emoji are missing from the system font of the systems this runs on.
const NEWEST: UnicodeVersion = UnicodeVersion::new(16, 0);

const GROUPS: [(Group, &str, &str); 9] = [
    (Group::SmileysAndEmotion, "😀", "Smileys"),
    (Group::PeopleAndBody, "👋", "People"),
    (Group::AnimalsAndNature, "🌿", "Nature"),
    (Group::FoodAndDrink, "🍎", "Food"),
    (Group::TravelAndPlaces, "🚗", "Travel"),
    (Group::Activities, "⚽", "Activities"),
    (Group::Objects, "💡", "Objects"),
    (Group::Symbols, "🔣", "Symbols"),
    (Group::Flags, "🏁", "Flags"),
];

fn is_supported(emoji: &Emoji) -> bool {
    emoji.unicode_version() <= NEWEST
}

pub(super) fn search(query: &str, limit: usize) -> Vec<&'static Emoji> {
    let query = query.trim().to_lowercase().replace('_', " ");
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<_> = emojis::iter()
        .filter(|emoji| is_supported(emoji))
        .filter_map(|emoji| {
            let codes = || emoji.shortcodes().map(|code| code.replace('_', " "));
            let name = emoji.name();
            let rank = if codes().any(|code| code.starts_with(&query)) {
                0
            } else if name.split(' ').any(|word| word.starts_with(&query)) {
                1
            } else if name.contains(&query) || codes().any(|code| code.contains(&query)) {
                2
            } else {
                return None;
            };
            Some((rank, emoji))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .take(limit)
        .map(|(_, emoji)| emoji)
        .collect()
}

pub(super) struct EmojiPicked(pub &'static Emoji);

enum PickerRow {
    Header(&'static str),
    Emoji(Vec<&'static Emoji>),
}

enum TabIcon {
    Recent,
    Glyph(&'static str),
}

struct Tab {
    icon: TabIcon,
    label: &'static str,
    row: usize,
}

pub(super) struct EmojiPicker {
    search: Entity<InputState>,
    recent: Vec<&'static Emoji>,
    scroll: UniformListScrollHandle,
    _search_events: Subscription,
}

impl EventEmitter<EmojiPicked> for EmojiPicker {}

impl EmojiPicker {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        let search_events = cx.subscribe(
            &search,
            |this, search, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    let query = search.read(cx).value();
                    if let Some(emoji) = self::search(&query, 1).first() {
                        this.pick(emoji, cx);
                    }
                }
                _ => {}
            },
        );
        Self {
            search,
            recent: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            _search_events: search_events,
        }
    }

    pub(super) fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub(super) fn remember(&mut self, emoji: &'static Emoji) {
        self.recent.retain(|recent| *recent != emoji);
        self.recent.insert(0, emoji);
        self.recent.truncate(COLUMNS);
    }

    fn pick(&mut self, emoji: &'static Emoji, cx: &mut Context<Self>) {
        self.remember(emoji);
        cx.emit(EmojiPicked(emoji));
    }

    fn jump(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.scroll.scroll_to_item(row, ScrollStrategy::Top);
        cx.notify();
    }

    fn top_row(&self) -> usize {
        let state = self.scroll.0.borrow();
        match &state.deferred_scroll_to_item {
            Some(jump) => jump.item_index,
            None => (-state.base_handle.offset().y / ROW_HEIGHT) as usize,
        }
    }

    fn rows(&self, query: &str) -> (Vec<PickerRow>, Vec<Tab>) {
        let mut rows = Vec::new();
        let mut tabs = Vec::new();
        let push = |rows: &mut Vec<PickerRow>, emoji: &[&'static Emoji]| {
            rows.extend(
                emoji
                    .chunks(COLUMNS)
                    .map(|chunk| PickerRow::Emoji(chunk.to_vec())),
            );
        };

        if !query.trim().is_empty() {
            push(&mut rows, &search(query, usize::MAX));
            return (rows, tabs);
        }
        if !self.recent.is_empty() {
            tabs.push(Tab {
                icon: TabIcon::Recent,
                label: "Recent",
                row: rows.len(),
            });
            rows.push(PickerRow::Header("Recent"));
            push(&mut rows, &self.recent);
        }
        for (group, glyph, label) in GROUPS {
            tabs.push(Tab {
                icon: TabIcon::Glyph(glyph),
                label,
                row: rows.len(),
            });
            rows.push(PickerRow::Header(label));
            let emoji: Vec<_> = group.emojis().filter(|emoji| is_supported(emoji)).collect();
            push(&mut rows, &emoji);
        }
        (rows, tabs)
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::of(cx);
        let Palette {
            control,
            hover,
            selected,
            text_muted,
            text_faint,
            ..
        } = palette;
        let query = self.search.read(cx).value();
        let (rows, tabs) = self.rows(&query);
        let top = self.top_row();
        let active = if self.scroll.is_scrolled_to_end() == Some(true) {
            tabs.len().saturating_sub(1)
        } else {
            tabs.iter().rposition(|tab| tab.row <= top).unwrap_or(0)
        };

        let tab_bar = h_flex().px(PADDING).pb_1().justify_between().children(
            tabs.into_iter().enumerate().map(|(index, tab)| {
                let row = tab.row;
                div()
                    .id(("emoji-tab", index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded(px(7.))
                    .text_size(px(14.))
                    .text_color(text_muted)
                    .map(|this| {
                        if index == active {
                            this.bg(selected)
                        } else {
                            this.opacity(0.6).hover(|style| style.bg(hover).opacity(1.))
                        }
                    })
                    .tooltip(hint(tab.label))
                    .on_click(cx.listener(move |this, _, window, cx| this.jump(row, window, cx)))
                    .child(match tab.icon {
                        TabIcon::Recent => Icon::new(IconName::Clock).size_3p5().into_any_element(),
                        TabIcon::Glyph(glyph) => glyph.into_any_element(),
                    })
            }),
        );

        let list = if rows.is_empty() {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(text_faint)
                .child("No emoji found")
                .into_any_element()
        } else {
            let rows = Rc::new(rows);
            let picker = cx.weak_entity();
            uniform_list("emoji-rows", rows.len(), move |range, _, _| {
                range
                    .map(|index| picker_row(index, &rows[index], &picker, &palette))
                    .collect()
            })
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        };

        v_flex()
            .id("emoji-picker")
            .occlude()
            .w(CELL * COLUMNS as f32 + PADDING * 2.)
            .h(px(366.))
            .rounded(px(16.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.surface_border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(12.), black().opacity(0.2)).blur_radius(px(36.)),
            ])
            .overflow_hidden()
            .child(
                div().p(PADDING).child(
                    h_flex().rounded(px(8.)).bg(control).child(
                        Input::new(&self.search).appearance(false).prefix(
                            Icon::new(IconName::Search)
                                .size_3p5()
                                .text_color(text_muted),
                        ),
                    ),
                ),
            )
            .child(tab_bar)
            .child(list)
            .with_animation(
                "emoji-picker-in",
                Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                |this, delta| this.opacity(delta),
            )
    }
}

fn picker_row(
    index: usize,
    row: &PickerRow,
    picker: &WeakEntity<EmojiPicker>,
    palette: &Palette,
) -> AnyElement {
    let hover = palette.hover;
    let line = h_flex().h(ROW_HEIGHT).px(PADDING);
    match row {
        PickerRow::Header(label) => line
            .items_end()
            .pb_1()
            .pl(PADDING + px(4.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.text_faint)
            .child(*label)
            .into_any_element(),
        PickerRow::Emoji(emoji) => line
            .children(emoji.iter().enumerate().map(|(column, emoji)| {
                let (emoji, picker) = (*emoji, picker.clone());
                div()
                    .id(("emoji", index * COLUMNS + column))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(CELL)
                    .h(ROW_HEIGHT)
                    .rounded(px(8.))
                    .text_size(px(20.))
                    .hover(|style| style.bg(hover))
                    .tooltip(hint(emoji.name()))
                    .on_click(move |_, _, cx: &mut App| {
                        let _ = picker.update(cx, |this, cx| this.pick(emoji, cx));
                    })
                    .child(SharedString::new_static(emoji.as_str()))
            }))
            .into_any_element(),
    }
}
