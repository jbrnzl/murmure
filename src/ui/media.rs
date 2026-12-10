use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    App, Context, Div, Hsla, ObjectFit, Pixels, RenderImage, Rgba, SharedString, StyledImage as _,
    Window, div, img, prelude::*, px,
};

use super::decode::{self, Fit, weight};
use super::shell::AppShell;
use super::widgets::{avatar_radius, monogram};
use crate::matrix::{Command, Matrix, MediaKind, MediaRequest};
use crate::model::{ImagePreview, Message, Video};
use crate::theme::Palette;

const MAX_BYTES: usize = 64 << 20;
const MAX_ENTRIES: usize = 4096;
const MAX_IMAGE_BYTES: usize = 16 << 20;
const AVATAR_FIT: Fit = Fit {
    side: 256,
    bytes: MAX_IMAGE_BYTES,
};
// Above the 720 by 640 asked from the server, which answers with the next size it keeps.
const PREVIEW_FIT: Fit = Fit {
    side: 960,
    bytes: MAX_IMAGE_BYTES,
};
const RETRY_AFTER: Duration = Duration::from_secs(60);
const TONE_SAMPLES: usize = 256;

const PREVIEW_MAX_WIDTH: f32 = 360.;
const PREVIEW_MAX_HEIGHT: f32 = 320.;
pub(super) const PREVIEW_MAX_SIDE: f32 = PREVIEW_MAX_WIDTH.max(PREVIEW_MAX_HEIGHT);
const PREVIEW_MIN_SIDE: f32 = 40.;
const PREVIEW_RADIUS: Pixels = px(12.);

type Key = (SharedString, MediaKind);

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
        self.portrait(uri, name, size, avatar_radius(size, round))
    }

    pub(super) fn portrait(
        &self,
        uri: Option<&SharedString>,
        name: &str,
        size: Pixels,
        radius: Pixels,
    ) -> Div {
        let Some(image) = self.picture(uri) else {
            return monogram(name, size, radius);
        };
        div().flex_shrink_0().size(size).child(
            img(image)
                .size(size)
                .rounded(radius)
                .object_fit(ObjectFit::Cover),
        )
    }

    fn picture(&self, uri: Option<&SharedString>) -> Option<Arc<RenderImage>> {
        let uri = uri?;
        match self.lookup((uri.clone(), MediaKind::Avatar), || {
            MediaRequest::avatar(uri)
        }) {
            Lookup::Ready(image) => Some(image),
            Lookup::Loading | Lookup::Failed => None,
        }
    }

    /// The picture's average colour, `None` while there is no picture to show.
    pub(super) fn tone(&self, uri: Option<&SharedString>) -> Option<Hsla> {
        let image = self.picture(uri)?;
        let (pixels, _) = image.as_bytes(0)?.as_chunks::<4>();
        let stride = (pixels.len() / TONE_SAMPLES).max(1);
        let (mut sum, mut count) = ([0f32; 3], 0f32);
        for pixel in pixels.iter().step_by(stride).filter(|pixel| pixel[3] > 127) {
            for (total, value) in sum.iter_mut().zip(pixel) {
                *total += f32::from(*value);
            }
            count += 1.;
        }
        if count == 0. {
            return None;
        }
        let [blue, green, red] = sum.map(|total| total / count / 255.);
        let mut tone = Hsla::from(Rgba {
            r: red,
            g: green,
            b: blue,
            a: 1.,
        });
        tone.s = tone.s.max(0.45);
        tone.l = tone.l.clamp(0.5, 0.68);
        Some(tone)
    }

    fn lookup_preview(&self, preview: &ImagePreview) -> Lookup {
        let key = (preview.media.uri.clone(), MediaKind::Preview);
        self.lookup(key, || preview.media.clone())
    }

    pub(super) fn preview_image(&self, preview: &ImagePreview) -> Option<Arc<RenderImage>> {
        match self.lookup_preview(preview) {
            Lookup::Ready(image) => Some(image),
            Lookup::Loading | Lookup::Failed => None,
        }
    }

    /// `None` when the image cannot be shown, so the caller falls back to the file chip.
    pub(super) fn preview(&self, preview: &ImagePreview, palette: &Palette) -> Option<Div> {
        let image = match self.lookup_preview(preview) {
            Lookup::Ready(image) => Some(image),
            Lookup::Loading => None,
            Lookup::Failed => return None,
        };
        let natural = preview.size.or_else(|| {
            let size = image.as_ref()?.size(0);
            Some((size.width.0 as u32, size.height.0 as u32))
        });
        let (width, height) = preview_size(natural);
        Some(picture(image, width, height, palette).my_1())
    }

    pub(super) fn poster(&self, video: &Video) -> Option<Arc<RenderImage>> {
        let poster = video.poster.as_ref()?;
        match self.lookup((poster.uri.clone(), MediaKind::Preview), || poster.clone()) {
            Lookup::Ready(image) => Some(image),
            Lookup::Loading | Lookup::Failed => None,
        }
    }

    pub(super) fn tile(&self, preview: &ImagePreview, side: Pixels, palette: &Palette) -> Div {
        picture(self.preview_image(preview), side, side, palette)
    }
}

pub(super) fn picture(
    image: Option<Arc<RenderImage>>,
    width: Pixels,
    height: Pixels,
    palette: &Palette,
) -> Div {
    div()
        .relative()
        .flex_shrink_0()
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
        )
}

pub(super) fn release(image: Option<Arc<RenderImage>>, cx: &mut Context<AppShell>) {
    if let Some(image) = image {
        // The window being updated is out of reach of `drop_image` until this update ends.
        cx.defer(move |cx| cx.drop_image(image, None));
    }
}

pub(super) fn preview_size(natural: Option<(u32, u32)>) -> (Pixels, Pixels) {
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

impl AppShell {
    pub(super) fn media_loaded(
        &mut self,
        uri: SharedString,
        kind: MediaKind,
        bytes: Option<Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fit = match kind {
            MediaKind::Avatar => AVATAR_FIT,
            MediaKind::Preview => PREVIEW_FIT,
            MediaKind::Full => super::viewer::FIT,
            MediaKind::Video => return self.video_loaded(uri, bytes, window, cx),
        };
        let Some(bytes) = bytes else {
            self.media_decoded(uri, kind, None, window, cx);
            return;
        };
        let decoded = cx.background_spawn(decode::render(bytes, fit, cx.svg_renderer()));
        cx.spawn_in(window, async move |this, cx| {
            let image = decoded.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.media_decoded(uri, kind, image, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn media_decoded(
        &mut self,
        uri: SharedString,
        kind: MediaKind,
        image: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if kind == MediaKind::Full {
            self.viewer_loaded(&uri, image, cx);
            return;
        }
        self.media.store((uri.clone(), kind), image, window, cx);
        if kind == MediaKind::Avatar {
            return;
        }
        // A preview changes height when its size was unknown or it falls back to the file chip.
        self.remeasure(cx, |_, message| {
            let preview = message.preview.as_ref().map(|preview| &preview.media);
            let poster = message
                .video
                .as_ref()
                .and_then(|video| video.poster.as_ref());
            preview.or(poster).is_some_and(|media| media.uri == uri)
        });
    }

    pub(super) fn remeasure(
        &mut self,
        cx: &mut Context<Self>,
        changed: impl Fn(&SharedString, &Message) -> bool,
    ) {
        let rows: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.messages().any(|(key, message)| changed(key, message)))
            .map(|(index, _)| index)
            .collect();
        self.scroller.update(cx, |state, cx| {
            for index in rows {
                state.remeasure_items(index..index + 1, cx);
            }
        });
    }
}
