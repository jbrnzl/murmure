use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    ClipboardEntry, ClipboardItem, Context, Image, ImageFormat, MouseButton, ObjectFit,
    RenderImage, SharedString, StyledImage as _, SvgRenderer, black, div, img, prelude::*, px,
    white,
};
use mime_guess::mime;

use super::decode::{self, Fit};
use super::files::size_label;
use super::media::release;
use super::message::Compose;
use super::shell::AppShell;
use crate::matrix::Upload;
use crate::theme::Palette;

const THUMBNAIL_FIT: Fit = Fit {
    side: 128,
    bytes: 1 << 20,
};
const MAX_THUMBNAIL_SOURCE: u64 = 32 << 20;

enum Source {
    File(PathBuf),
    Data(Vec<u8>),
}

pub(super) struct Staged {
    name: SharedString,
    size: u64,
    source: Source,
    thumbnail: Option<Arc<RenderImage>>,
}

impl Staged {
    async fn from_path(path: PathBuf, renderer: SvgRenderer) -> Option<Self> {
        let size = std::fs::metadata(&path)
            .ok()
            .filter(|file| file.is_file())?
            .len();
        let name = path.file_name()?.to_string_lossy().into_owned();
        let image = mime_guess::from_path(&path)
            .first()
            .is_some_and(|mime| mime.type_() == mime::IMAGE);
        let bytes = (image && size <= MAX_THUMBNAIL_SOURCE)
            .then(|| std::fs::read(&path).ok())
            .flatten();
        let thumbnail = match bytes {
            Some(bytes) => decode::render(bytes, THUMBNAIL_FIT, renderer).await,
            None => None,
        };
        Some(Self {
            name: name.into(),
            size,
            source: Source::File(path),
            thumbnail,
        })
    }

    async fn from_image(image: Image, renderer: SvgRenderer) -> Option<Self> {
        let (extension, bytes) = match image.format {
            ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Gif
            | ImageFormat::Webp
            | ImageFormat::Svg => (image.format.extension(), image.bytes),
            // Other clipboard formats are not shown by most Matrix clients.
            _ => ("png", png(&image.bytes)?),
        };
        let thumbnail = decode::render(bytes.clone(), THUMBNAIL_FIT, renderer).await;
        Some(Self {
            name: format!("image.{extension}").into(),
            size: bytes.len() as u64,
            source: Source::Data(bytes),
            thumbnail,
        })
    }
}

fn png(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    image::load_from_memory(bytes)
        .ok()?
        .write_to(Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

pub(super) fn discard(staged: Vec<Staged>, cx: &mut Context<AppShell>) {
    for staged in staged {
        release(staged.thumbnail, cx);
    }
}

pub(super) fn summary(staged: &[Staged]) -> Option<SharedString> {
    match staged {
        [] => None,
        [one] => Some(one.name.clone()),
        many => Some(format!("{} files", many.len()).into()),
    }
}

impl AppShell {
    pub(super) fn paste(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let mut taken = false;
        for entry in &item.entries {
            match entry {
                ClipboardEntry::Image(image) => {
                    self.stage_image(image.clone(), cx);
                    taken = true;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    self.stage_paths(paths.paths().to_vec(), cx);
                    taken = true;
                }
                ClipboardEntry::String(_) => {}
            }
        }
        taken
    }

    pub(super) fn stage_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let renderer = cx.svg_renderer();
        self.stage(cx, async move {
            let mut staged = Vec::with_capacity(paths.len());
            for path in paths {
                staged.extend(Staged::from_path(path, renderer.clone()).await);
            }
            staged
        });
    }

    fn stage_image(&mut self, image: Image, cx: &mut Context<Self>) {
        let renderer = cx.svg_renderer();
        self.stage(cx, async move {
            Staged::from_image(image, renderer)
                .await
                .into_iter()
                .collect()
        });
    }

    fn stage(
        &mut self,
        cx: &mut Context<Self>,
        read: impl Future<Output = Vec<Staged>> + Send + 'static,
    ) {
        let Some(room_id) = self.selected.clone() else {
            return;
        };
        let read = cx.background_spawn(read);
        cx.spawn(async move |this, cx| {
            let staged = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.selected.as_ref() != Some(&room_id) {
                    return;
                }
                if staged.is_empty() {
                    this.show_toast("This cannot be sent", true, cx);
                }
                this.staged.extend(staged);
                cx.notify();
            });
        })
        .detach();
    }

    fn unstage(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.staged.len() {
            release(self.staged.remove(index).thumbnail, cx);
            cx.notify();
        }
    }

    // An edit is saved alone: what is staged waits for the next message.
    pub(super) fn take_uploads(&mut self, cx: &mut Context<Self>) -> Vec<Upload> {
        if matches!(self.compose, Compose::Edit(..)) {
            return Vec::new();
        }
        std::mem::take(&mut self.staged)
            .into_iter()
            .map(|staged| {
                release(staged.thumbnail, cx);
                match staged.source {
                    Source::File(path) => Upload::File(path),
                    Source::Data(bytes) => Upload::Data {
                        name: staged.name.to_string(),
                        bytes,
                    },
                }
            })
            .collect()
    }

    pub(super) fn render_staged(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.staged.is_empty() {
            return None;
        }
        let Palette {
            control,
            separator,
            text_muted,
            text_faint,
            ..
        } = *palette;
        let remove = |index: usize, cx: &mut Context<Self>| {
            div()
                .id(("unstage", index))
                .absolute()
                .top(px(-5.))
                .right(px(-5.))
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .rounded_full()
                .bg(black().opacity(0.62))
                .text_color(white())
                .hover(|style| style.bg(black().opacity(0.8)))
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _, _, cx| this.unstage(index, cx)))
                .child(Icon::new(IconName::X).size(px(10.)))
        };
        let items: Vec<_> = self
            .staged
            .iter()
            .enumerate()
            .map(|(index, staged)| {
                let item = div().relative().flex_shrink_0().h(px(48.));
                let item = match &staged.thumbnail {
                    Some(thumbnail) => item.w(px(48.)).child(
                        img(thumbnail.clone())
                            .size_full()
                            .rounded(px(8.))
                            .object_fit(ObjectFit::Cover),
                    ),
                    None => item.child(
                        h_flex()
                            .h_full()
                            .max_w(px(220.))
                            .gap_2()
                            .px_2p5()
                            .rounded(px(8.))
                            .bg(control)
                            .child(
                                Icon::new(IconName::Paperclip)
                                    .size_3p5()
                                    .text_color(text_muted),
                            )
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(div().truncate().child(staged.name.clone()))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(text_faint)
                                            .child(size_label(staged.size)),
                                    ),
                            ),
                    ),
                };
                item.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(separator),
                )
                .child(remove(index, cx))
            })
            .collect();
        Some(
            h_flex()
                .id("staged")
                .overflow_x_scroll()
                .gap_2p5()
                .px_3()
                .pt_3()
                .pb_1()
                .children(items),
        )
    }
}
