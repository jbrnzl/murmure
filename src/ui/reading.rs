use std::time::Duration;

use gpui_kit::component::h_flex;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Animation, AnimationExt as _, Context, Div, FontWeight, Pixels, SharedString, Window, div,
    ease_out_quint, prelude::*, px,
};

use super::media::Media;
use super::shell::AppShell;
use crate::matrix::Command;
use crate::model::{Member, Row};
use crate::theme::Palette;

const SHOWN_READERS: usize = 3;
const NAMED_READERS: usize = 12;
const TYPING_FADE: Duration = Duration::from_millis(180);
const TYPING_PULSE: Duration = Duration::from_millis(1200);
const TYPING_HEIGHT: Pixels = px(28.);

#[derive(Default)]
pub(super) struct Typing {
    label: SharedString,
    shown: bool,
}

impl AppShell {
    pub(super) fn show_typing(&mut self, names: &[SharedString]) {
        // The last label stays while the line closes.
        self.typing.shown = !names.is_empty();
        self.typing.label = match names {
            [] => return,
            [one] => format!("{one} is typing…"),
            [one, two] => format!("{one} and {two} are typing…"),
            _ => "Several people are typing…".to_owned(),
        }
        .into();
    }

    pub(super) fn composer_typed(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change)
            && self.selected.is_some()
            && self.prefs.typing_notices
        {
            let typing = !self.composer.read(cx).value().trim().is_empty();
            self.matrix.send(Command::Typing(typing));
        }
    }

    pub(super) fn close_typing(&mut self) {
        self.matrix.send(Command::Typing(false));
        self.typing = Typing::default();
    }

    /// Puts the divider above the first message that came while the window was inactive.
    pub(super) fn mark_arrivals(&mut self, mut rows: Vec<Row>, window: &Window) -> Vec<Row> {
        if self.arrived.is_none() && self.timeline_loaded && !window.is_window_active() {
            self.arrived = first_arrival(&self.rows, &rows);
        }
        let Some(arrived) = &self.arrived else {
            return rows;
        };
        rows.retain(|row| !matches!(row, Row::Unread));
        let holds = |row: &Row| row.messages().any(|(key, _)| key == arrived);
        let Some(index) = rows.iter().position(holds) else {
            return rows;
        };
        if let Some((leads_group, _)) = rows[index].group_mut() {
            *leads_group = true;
        }
        if let Some((_, ends_group)) = rows[..index].last_mut().and_then(Row::group_mut) {
            *ends_group = true;
        }
        rows.insert(index, Row::Unread);
        rows
    }

    // The divider was seen: the next message that comes while away gets it.
    pub(super) fn window_left(&mut self, window: &Window) {
        if !window.is_window_active() {
            self.arrived = None;
        }
    }

    pub(super) fn render_typing(&self, palette: &Palette) -> Option<impl IntoElement + use<>> {
        if self.typing.label.is_empty() {
            return None;
        }
        let shown = self.typing.shown;
        let dots = (0..3usize).map(|index| {
            div()
                .size(px(5.))
                .rounded_full()
                .bg(palette.text_muted)
                .with_animation(
                    ("typing-dot", index),
                    Animation::new(TYPING_PULSE).repeat(),
                    move |this, delta| {
                        let phase = (delta + 1. - index as f32 * 0.18).fract();
                        let level = (phase * std::f32::consts::TAU).sin().max(0.);
                        this.opacity(0.3 + 0.7 * level)
                    },
                )
        });
        let line = h_flex()
            .gap_2()
            .h(TYPING_HEIGHT)
            .pl_3()
            .child(
                h_flex()
                    .gap(px(3.))
                    .h(px(22.))
                    .px_2()
                    .rounded_full()
                    .bg(palette.control)
                    .children(dots),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(palette.text_muted)
                    .child(self.typing.label.clone()),
            );
        Some(
            div()
                .id("typing")
                .flex_shrink_0()
                .overflow_hidden()
                .child(line)
                .with_animation(
                    if shown { "typing-in" } else { "typing-out" },
                    Animation::new(TYPING_FADE).with_easing(ease_out_quint()),
                    move |this, delta| {
                        let level = if shown { delta } else { 1. - delta };
                        this.h(TYPING_HEIGHT * level).opacity(level)
                    },
                ),
        )
    }
}

fn first_arrival(old: &[Row], new: &[Row]) -> Option<SharedString> {
    let (last, _) = old.iter().rev().find_map(|row| row.messages().last())?;
    new.iter()
        .flat_map(Row::messages)
        .skip_while(|(key, _)| *key != last)
        .skip(1)
        .find(|(_, message)| !message.own)
        .map(|(key, _)| key.clone())
}

/// The divider's row when it is new or sits above another message than before.
pub(super) fn unread_index(old: &[Row], new: &[Row]) -> Option<usize> {
    let position = |rows: &[Row]| rows.iter().position(|row| matches!(row, Row::Unread));
    let index = position(new)?;
    let below = new.get(index + 1).map(Row::key);
    let kept = position(old).is_some_and(|before| old.get(before + 1).map(Row::key) == below);
    (!kept).then_some(index)
}

pub(super) fn unread_divider(palette: &Palette) -> Div {
    let accent = palette.accent;
    let line = move || div().flex_1().h_px().bg(accent.opacity(0.35));
    h_flex()
        .gap_2p5()
        .pt_3()
        .pb_1()
        .child(line())
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(accent)
                .child("New"),
        )
        .child(line())
}

pub(super) fn receipts(readers: &[Member], media: &Media, palette: &Palette) -> impl IntoElement {
    let more = readers.len().saturating_sub(SHOWN_READERS);
    let names = reader_names(readers);
    h_flex()
        .id("readers")
        .gap_0p5()
        .tooltip(move |window, cx| Tooltip::new(names.clone()).build(window, cx))
        .children(
            readers
                .iter()
                .take(SHOWN_READERS)
                .map(|reader| media.avatar(reader.avatar.as_ref(), &reader.name, px(16.), true)),
        )
        .when(more > 0, |this| {
            this.child(
                div()
                    .pl_0p5()
                    .text_size(px(10.))
                    .text_color(palette.text_faint)
                    .child(format!("+{more}")),
            )
        })
}

fn reader_names(readers: &[Member]) -> SharedString {
    let mut names = String::from("Read by ");
    for (index, reader) in readers.iter().take(NAMED_READERS).enumerate() {
        if index > 0 {
            names.push_str(", ");
        }
        names.push_str(&reader.name);
    }
    let more = readers.len().saturating_sub(NAMED_READERS);
    if more > 0 {
        names.push_str(&format!(" and {more} more"));
    }
    names.into()
}
