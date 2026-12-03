use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    App, Context, Div, Image, ImageFormat, ObjectFit, Pixels, RenderImage, SharedString,
    StyledImage as _, Window, div, img, prelude::*, px,
};

use super::shell::AppShell;
use super::widgets::{avatar, avatar_radius};
use crate::matrix::{Command, Matrix, MediaRequest};
use crate::model::{ImagePreview, Row};
use crate::theme::Palette;

const MAX_BYTES: usize = 64 << 20;
const MAX_ENTRIES: usize = 4096;
const MAX_IMAGE_BYTES: usize = 16 << 20;
const RETRY_AFTER: Duration = Duration::from_secs(60);

const PREVIEW_MAX_WIDTH: f32 = 360.;
const PREVIEW_MAX_HEIGHT: f32 = 320.;
const PREVIEW_MIN_SIDE: f32 = 40.;
const PREVIEW_RADIUS: Pixels = px(12.);

type Key = (SharedString, bool);

enum State {
    Loading { retry: bool },
    Ready(Arc<RenderImage>),
    Failed(Instant),
}

struct Entry {
    state: State,
    used: u64,
}

struct Cache {
    matrix: Matrix,
    entries: HashMap<Key, Entry>,
    bytes: usize,
    clock: u64,
}

enum Lookup {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

// Memory only: the SDK store is the one place media may persist.
#[derive(Clone)]
pub(super) struct Media(Rc<RefCell<Cache>>);

impl Media {
    pub(super) fn new(matrix: Matrix) -> Self {
        Self(Rc::new(RefCell::new(Cache {
            matrix,
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
        })))
    }

    fn lookup(&self, key: Key, request: impl FnOnce() -> MediaRequest) -> Lookup {
        let mut cache = self.0.borrow_mut();
        cache.clock += 1;
        let used = cache.clock;
        let mut retry = false;
        if let Some(entry) = cache.entries.get_mut(&key) {
            entry.used = used;
            match &entry.state {
                State::Ready(image) => return Lookup::Ready(image.clone()),
                State::Loading { retry: false } => return Lookup::Loading,
                State::Loading { retry: true } => return Lookup::Failed,
                State::Failed(at) if at.elapsed() < RETRY_AFTER => return Lookup::Failed,
                State::Failed(_) => retry = true,
            }
        }
        let state = State::Loading { retry };
        cache.entries.insert(key, Entry { state, used });
        cache.matrix.send(Command::FetchMedia(request()));
        if retry {
            Lookup::Failed
        } else {
            Lookup::Loading
        }
    }

    fn store(&self, key: Key, image: Option<Arc<RenderImage>>, window: &mut Window, cx: &mut App) {
        let mut cache = self.0.borrow_mut();
        // A reply to a request made before signing out finds no entry.
        let Some(entry) = cache.entries.get_mut(&key) else {
            return;
        };
        if !matches!(entry.state, State::Loading { .. }) {
            return;
        }
        let added = image.as_deref().map_or(0, weight);
        entry.state = match image {
            Some(image) => State::Ready(image),
            None => State::Failed(Instant::now()),
        };
        cache.bytes += added;

        let mut evicted = Vec::new();
        while cache.bytes > MAX_BYTES || cache.entries.len() > MAX_ENTRIES {
            let oldest = cache
                .entries
                .iter()
                .filter(|(other, entry)| {
                    **other != key && !matches!(entry.state, State::Loading { .. })
                })
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone());
            let Some(entry) = oldest.and_then(|key| cache.entries.remove(&key)) else {
                break;
            };
            if let State::Ready(image) = entry.state {
                cache.bytes -= weight(&image);
                evicted.push(image);
            }
        }
        drop(cache);
        for image in evicted {
            cx.drop_image(image, Some(window));
        }
    }

    pub(super) fn clear(&self, window: &mut Window, cx: &mut App) {
        let entries = {
            let mut cache = self.0.borrow_mut();
            cache.bytes = 0;
            std::mem::take(&mut cache.entries)
        };
        for entry in entries.into_values() {
            if let State::Ready(image) = entry.state {
                cx.drop_image(image, Some(window));
            }
        }
    }

    pub(super) fn avatar(
        &self,
        uri: Option<&SharedString>,
        name: &str,
        size: Pixels,
        round: bool,
    ) -> Div {
        let image = uri.and_then(|uri| {
            match self.lookup((uri.clone(), true), || MediaRequest::avatar(uri)) {
                Lookup::Ready(image) => Some(image),
                Lookup::Loading | Lookup::Failed => None,
            }
        });
        let Some(image) = image else {
            return avatar(name, size, round);
        };
        div().flex_shrink_0().size(size).child(
            img(image)
                .size(size)
                .rounded(avatar_radius(size, round))
                .object_fit(ObjectFit::Cover),
        )
    }

    /// `None` when the image cannot be shown, so the caller falls back to the file chip.
    pub(super) fn preview(&self, preview: &ImagePreview, palette: &Palette) -> Option<Div> {
        let key = (preview.media.uri.clone(), false);
        let image = match self.lookup(key, || preview.media.clone()) {
            Lookup::Ready(image) => Some(image),
            Lookup::Loading => None,
            Lookup::Failed => return None,
        };
        let natural = preview.size.or_else(|| {
            let size = image.as_ref()?.size(0);
            Some((size.width.0 as u32, size.height.0 as u32))
        });
        let (width, height) = preview_size(natural);
        Some(
            div()
                .relative()
                .flex_shrink_0()
                .my_1()
                .w(width)
                .h(height)
                .rounded(PREVIEW_RADIUS)
                .bg(palette.control)
                .when_some(image, |this, image| {
                    this.child(
                        img(image)
                            .size_full()
                            .rounded(PREVIEW_RADIUS)
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(PREVIEW_RADIUS)
                        .border_1()
                        .border_color(palette.separator),
                ),
        )
    }
}

fn weight(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .filter_map(|frame| image.as_bytes(frame))
        .map(<[u8]>::len)
        .sum()
}

fn preview_size(natural: Option<(u32, u32)>) -> (Pixels, Pixels) {
    let Some((width, height)) = natural.filter(|(width, height)| *width > 0 && *height > 0) else {
        return (px(240.), px(180.));
    };
    let (width, height) = (width as f32, height as f32);
    let scale = (PREVIEW_MAX_WIDTH / width)
        .min(PREVIEW_MAX_HEIGHT / height)
        .min(1.);
    (
        px((width * scale).clamp(PREVIEW_MIN_SIDE, PREVIEW_MAX_WIDTH)),
        px((height * scale).clamp(PREVIEW_MIN_SIDE, PREVIEW_MAX_HEIGHT)),
    )
}

fn format(bytes: &[u8]) -> Option<ImageFormat> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(ImageFormat::Png),
        [0xff, 0xd8, 0xff, ..] => Some(ImageFormat::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(ImageFormat::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(ImageFormat::Webp),
        [b'B', b'M', ..] => Some(ImageFormat::Bmp),
        _ => None,
    }
}

impl AppShell {
    pub(super) fn media_loaded(
        &mut self,
        uri: SharedString,
        avatar: bool,
        bytes: Option<Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((format, bytes)) = bytes.and_then(|bytes| Some((format(&bytes)?, bytes))) else {
            self.media_decoded(uri, avatar, None, window, cx);
            return;
        };
        let renderer = cx.svg_renderer();
        let decoded = cx.background_spawn(async move {
            Image::from_bytes(format, bytes)
                .to_image_data(renderer)
                .ok()
                .filter(|image| weight(image) <= MAX_IMAGE_BYTES)
        });
        cx.spawn_in(window, async move |this, cx| {
            let image = decoded.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.media_decoded(uri, avatar, image, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn media_decoded(
        &mut self,
        uri: SharedString,
        avatar: bool,
        image: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.media.store((uri.clone(), avatar), image, window, cx);
        if avatar {
            return;
        }
        // A preview changes height when its size was unknown or it falls back to the file chip.
        let rows: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                let Row::Message { message, .. } = row else {
                    return false;
                };
                message
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.media.uri == uri)
            })
            .map(|(index, _)| index)
            .collect();
        self.scroller.update(cx, |state, cx| {
            for index in rows {
                state.remeasure_items(index..index + 1, cx);
            }
        });
    }
}
