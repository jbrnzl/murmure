use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{Context, Div, FontWeight, SharedString, Stateful, WeakEntity, div, prelude::*, px};

use super::message::{MessageAction, act};
use super::shell::AppShell;
use super::widgets::hint;
use crate::matrix::Command;
use crate::model::{Attachment, Message};
use crate::theme::Palette;

impl AppShell {
    pub(super) fn save_attachment(&mut self, attachment: &Attachment, cx: &mut Context<Self>) {
        let directory = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        // The name comes from the sender: only its last component is suggested.
        let name = Path::new(attachment.name.as_ref())
            .file_name()
            .and_then(|name| name.to_str());
        let path = cx.prompt_for_new_path(&directory, name);
        let media = attachment.media.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let _ = this.update(cx, |this, _| {
                this.matrix.send(Command::SaveMedia { media, path });
            });
        })
        .detach();
    }
}

pub(super) fn file_chip(
    key: &SharedString,
    message: &Message,
    palette: &Palette,
    shell: &WeakEntity<AppShell>,
) -> Stateful<Div> {
    let selected = palette.selected;
    let size = message
        .attachment
        .as_ref()
        .and_then(|attachment| attachment.size)
        .map_or("File".to_owned(), size_label);
    h_flex()
        .id("file")
        .min_w_0()
        .gap_2p5()
        .h(px(50.))
        .pl(px(9.))
        .pr_4()
        .rounded(px(18.))
        .bg(palette.control)
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .size(px(32.))
                .rounded(px(10.))
                .bg(palette.raised)
                .text_color(palette.text_muted)
                .child(Icon::new(IconName::Paperclip).size_4()),
        )
        .child(
            v_flex()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.5))
                        .line_height(px(18.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(message.body.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(14.))
                        .text_color(palette.text_muted)
                        .child(size),
                ),
        )
        .when(message.attachment.is_some(), |this| {
            this.hover(|style| style.bg(selected))
                .tooltip(hint("Save…"))
                .on_click(act(shell, key, MessageAction::Save))
        })
}

pub(super) fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1000.;
    let mut unit = 0;
    while value >= 1000. && unit < UNITS.len() - 1 {
        value /= 1000.;
        unit += 1;
    }
    let digits = if value < 10. { 1 } else { 0 };
    format!("{value:.digits$} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::size_label;

    #[test]
    fn labels_sizes_in_decimal_units() {
        assert_eq!(size_label(78), "78 B");
        assert_eq!(size_label(98_443), "98 KB");
        assert_eq!(size_label(1_250_000), "1.2 MB");
        assert_eq!(size_label(3_000_000_000), "3.0 GB");
    }
}
