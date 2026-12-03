use std::time::Duration;

use gpui_kit::component::h_flex;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Animation, AnimationExt as _, Context, Div, FontWeight, SharedString, div, prelude::*, px,
};

use super::media::Media;
use super::shell::AppShell;
use crate::matrix::Command;
use crate::model::{Member, Row};
use crate::theme::Palette;

const SHOWN_READERS: usize = 3;
const NAMED_READERS: usize = 12;
const TYPING_FADE: Duration = Duration::from_millis(160);

#[derive(Default)]
pub(super) struct Typing {
    label: SharedString,
    shown: bool,
}

impl AppShell {
    pub(super) fn show_typing(&mut self, names: &[SharedString]) {
        // The last label stays while the line fades out.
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
        if matches!(event, InputEvent::Change) && self.selected.is_some() {
            let typing = !self.composer.read(cx).value().trim().is_empty();
            self.matrix.send(Command::Typing(typing));
        }
    }

    pub(super) fn close_typing(&mut self) {
        self.matrix.send(Command::Typing(false));
        self.typing = Typing::default();
    }

    /// Floats over the foot of the timeline, so it takes no room of its own.
    pub(super) fn render_typing(&self, palette: &Palette) -> Option<impl IntoElement + use<>> {
        if self.typing.label.is_empty() {
            return None;
        }
        let shown = self.typing.shown;
        let line = div()
            .absolute()
            .left(px(14.))
            .bottom(px(-2.))
            .px_1p5()
            .rounded(px(6.))
            .bg(palette.surface)
            .text_size(px(11.))
            .line_height(px(14.))
            .text_color(palette.text_muted)
            .child(self.typing.label.clone())
            .with_animation(
                if shown { "typing-in" } else { "typing-out" },
                Animation::new(TYPING_FADE),
                move |this, delta| this.opacity(if shown { delta } else { 1. - delta }),
            );
        Some(div().relative().flex_shrink_0().h_0().child(line))
    }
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
    h_flex()
        .gap_2()
        .px_5()
        .pt_3()
        .pb_1()
        .child(div().flex_1().h_px().bg(accent.opacity(0.55)))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(accent)
                .child("New messages"),
        )
}

// An underlay, so the row keeps its own hover colour.
pub(super) fn mention(palette: &Palette) -> Div {
    let accent = palette.accent;
    div()
        .absolute()
        .inset_0()
        .bg(accent.opacity(0.09))
        .child(div().h_full().w(px(3.)).bg(accent))
}

pub(super) fn receipts(readers: &[Member], media: &Media, palette: &Palette) -> Div {
    let more = readers.len().saturating_sub(SHOWN_READERS);
    let names = reader_names(readers);
    h_flex().justify_end().pt_0p5().child(
        h_flex()
            .id("readers")
            .gap_0p5()
            .tooltip(move |window, cx| Tooltip::new(names.clone()).build(window, cx))
            .children(
                readers.iter().take(SHOWN_READERS).map(|reader| {
                    media.avatar(reader.avatar.as_ref(), &reader.name, px(14.), true)
                }),
            )
            .when(more > 0, |this| {
                this.child(
                    div()
                        .pl_0p5()
                        .text_size(px(10.))
                        .text_color(palette.text_faint)
                        .child(format!("+{more}")),
                )
            }),
    )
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
