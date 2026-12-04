use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    App, Corners, Div, Global, Hsla, Pixels, RenderImage, SharedString, TextRun, Window, canvas,
    div, prelude::*, px, rgb,
};
use image::{Frame, RgbaImage};

const RATE: f32 = 60.;
// The sprite is wider than the glyph so a turned or swollen face stays inside it.
const SPAN: f32 = 2.4;
pub(super) const LINE: f32 = 1.2;
pub(super) const TILT: f32 = 14.;
const MAX_BYTES: usize = 24 << 20;
const EASE_OUT: [f32; 4] = [0., 0., 0.58, 1.];
const EASE_IN_OUT: [f32; 4] = [0.42, 0., 0.58, 1.];
const BITS: [(f32, u32); 6] = [
    (15., 0xf5a524),
    (75., 0xe5484d),
    (135., 0x2f6bff),
    (195., 0x12a150),
    (255., 0xa855f7),
    (315., 0xf5a524),
];
const BITS_SPAN: f32 = 0.56;
const BITS_EASE: [f32; 4] = [0.2, 0.8, 0.3, 1.];
const PUFF_SPAN: f32 = 0.52;

// Shifts are in ems, turns in degrees clockwise.
#[derive(Clone, Copy)]
struct Pose {
    shift: (f32, f32),
    turn: f32,
    scale: (f32, f32),
    glow: f32,
}

const REST: Pose = Pose {
    shift: (0., 0.),
    turn: 0.,
    scale: (1., 1.),
    glow: 1.,
};

const fn turned(turn: f32) -> Pose {
    Pose { turn, ..REST }
}

const fn scaled(x: f32, y: f32) -> Pose {
    Pose {
        scale: (x, y),
        ..REST
    }
}

const fn moved(x: f32, y: f32) -> Pose {
    Pose {
        shift: (x, y),
        ..REST
    }
}

struct Script {
    span: f32,
    ease: [f32; 4],
    pivot: (f32, f32),
    keys: &'static [(f32, Pose)],
}

#[derive(Clone, Copy, PartialEq)]
enum Gesture {
    Nod,
    Beat,
    Laugh,
    Wow,
    Droop,
    Bow,
    Party,
    Launch,
    Flicker,
    Glance,
    Tick,
}

impl Gesture {
    fn of(emoji: &str) -> Self {
        match emoji {
            "❤️" | "❤" | "🧡" | "💛" | "💚" | "💙" | "💜" => Self::Beat,
            "😂" => Self::Laugh,
            "😮" => Self::Wow,
            "😢" => Self::Droop,
            "🙏" => Self::Bow,
            "🎉" => Self::Party,
            "🚀" => Self::Launch,
            "🔥" => Self::Flicker,
            "👀" => Self::Glance,
            "✅" => Self::Tick,
            _ => Self::Nod,
        }
    }

    fn script(self) -> Script {
        let (span, ease, pivot, keys): (_, _, _, &'static [(f32, Pose)]) = match self {
            Self::Nod => (
                0.52,
                [0.3, 1.4, 0.4, 1.],
                (0.5, 0.9),
                const {
                    &[
                        (0., REST),
                        (
                            0.35,
                            Pose {
                                shift: (-0.028, -0.096),
                                ..turned(-16.)
                            },
                        ),
                        (1., REST),
                    ]
                },
            ),
            Self::Beat => (
                0.62,
                EASE_IN_OUT,
                (0.5, 0.5),
                const {
                    &[
                        (0., REST),
                        (0.15, scaled(1.26, 1.26)),
                        (0.3, REST),
                        (0.45, scaled(1.18, 1.18)),
                        (0.6, REST),
                        (1., REST),
                    ]
                },
            ),
            Self::Laugh => (
                0.56,
                EASE_IN_OUT,
                (0.5, 0.5),
                const {
                    &[
                        (0., REST),
                        (0.2, turned(-10.)),
                        (0.4, turned(9.)),
                        (0.6, turned(-7.)),
                        (0.8, turned(4.)),
                        (1., REST),
                    ]
                },
            ),
            Self::Wow => (
                0.52,
                [0.3, 1.5, 0.4, 1.],
                (0.5, 1.),
                const { &[(0., REST), (0.35, scaled(0.92, 1.22)), (1., REST)] },
            ),
            Self::Droop => (
                0.7,
                EASE_IN_OUT,
                (0.5, 1.),
                const {
                    &[
                        (0., REST),
                        (
                            0.4,
                            Pose {
                                shift: (0., 0.1),
                                turn: -8.,
                                scale: (0.96, 0.96),
                                glow: 1.,
                            },
                        ),
                        (1., REST),
                    ]
                },
            ),
            Self::Bow => (
                0.62,
                EASE_IN_OUT,
                (0.5, 1.),
                const {
                    &[
                        (0., REST),
                        (
                            0.4,
                            Pose {
                                scale: (1., 0.9),
                                ..moved(0., 0.1)
                            },
                        ),
                        (
                            0.6,
                            Pose {
                                scale: (1., 0.95),
                                ..moved(0., 0.05)
                            },
                        ),
                        (1., REST),
                    ]
                },
            ),
            Self::Party => (
                0.42,
                [0.3, 1.6, 0.4, 1.],
                (0.5, 0.5),
                const {
                    &[
                        (
                            0.,
                            Pose {
                                scale: (0.7, 0.7),
                                ..turned(-12.)
                            },
                        ),
                        (
                            0.5,
                            Pose {
                                scale: (1.18, 1.18),
                                ..turned(6.)
                            },
                        ),
                        (1., REST),
                    ]
                },
            ),
            Self::Launch => (
                0.64,
                [0.3, 1.2, 0.4, 1.],
                (0.5, 0.5),
                const {
                    &[
                        (0., REST),
                        (
                            0.3,
                            Pose {
                                turn: -12.,
                                ..moved(0.1, -0.35)
                            },
                        ),
                        (
                            0.6,
                            Pose {
                                turn: 4.,
                                ..moved(-0.05, 0.05)
                            },
                        ),
                        (1., REST),
                    ]
                },
            ),
            Self::Flicker => (
                0.62,
                EASE_OUT,
                (0.5, 0.5),
                const {
                    &[
                        (0., REST),
                        (
                            0.15,
                            Pose {
                                glow: 1.35,
                                ..scaled(1.18, 1.1)
                            },
                        ),
                        (0.3, scaled(0.94, 1.08)),
                        (
                            0.48,
                            Pose {
                                glow: 1.25,
                                ..scaled(1.1, 0.96)
                            },
                        ),
                        (
                            0.66,
                            Pose {
                                glow: 1.16,
                                ..scaled(0.98, 1.04)
                            },
                        ),
                        (1., REST),
                    ]
                },
            ),
            Self::Glance => (
                0.7,
                EASE_IN_OUT,
                (0.5, 0.5),
                const {
                    &[
                        (0., REST),
                        (0.25, moved(-0.125, 0.)),
                        (0.6, moved(0.125, 0.)),
                        (1., REST),
                    ]
                },
            ),
            Self::Tick => (
                0.46,
                [0.3, 1.6, 0.4, 1.],
                (0.5, 0.5),
                const {
                    &[
                        (
                            0.,
                            Pose {
                                scale: (0.6, 0.6),
                                ..turned(-14.)
                            },
                        ),
                        (
                            0.55,
                            Pose {
                                scale: (1.2, 1.2),
                                ..turned(4.)
                            },
                        ),
                        (1., REST),
                    ]
                },
            ),
        };
        Script {
            span,
            ease,
            pivot,
            keys,
        }
    }

    fn lasts(self) -> f32 {
        match self {
            Self::Party => BITS_SPAN,
            other => other.script().span,
        }
    }
}

pub(super) fn span(emoji: &str) -> Duration {
    Duration::from_secs_f32(Gesture::of(emoji).lasts())
}

fn curve([x1, y1, x2, y2]: [f32; 4], x: f32) -> f32 {
    let at = |a: f32, b: f32, t: f32| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..24 {
        let mid = (low + high) / 2.;
        if at(x1, x2, mid) < x {
            low = mid;
        } else {
            high = mid;
        }
    }
    at(y1, y2, (low + high) / 2.)
}

impl Script {
    fn pose(&self, time: f32) -> Pose {
        let next = self
            .keys
            .iter()
            .position(|(at, _)| *at >= time)
            .unwrap_or(self.keys.len() - 1)
            .max(1);
        let ((start, from), (end, to)) = (self.keys[next - 1], self.keys[next]);
        let level = curve(self.ease, ((time - start) / (end - start)).clamp(0., 1.));
        let mix = |from: f32, to: f32| from + (to - from) * level;
        Pose {
            shift: (mix(from.shift.0, to.shift.0), mix(from.shift.1, to.shift.1)),
            turn: mix(from.turn, to.turn),
            scale: (mix(from.scale.0, to.scale.0), mix(from.scale.1, to.scale.1)),
            glow: mix(from.glow, to.glow),
        }
    }
}

// Drawn by the platform's text engine: rasterising the font ourselves misses how it sizes emoji.
struct Sheet {
    side: usize,
    pixels: Vec<[f32; 4]>,
}

struct Cut {
    family: SharedString,
    font: f32,
    dense: f32,
    width: f32,
    ascent: f32,
    descent: f32,
}

impl Sheet {
    fn at(&self, x: isize, y: isize) -> [f32; 4] {
        let side = self.side as isize;
        if x < 0 || y < 0 || x >= side || y >= side {
            return [0.; 4];
        }
        self.pixels[(y * side + x) as usize]
    }

    fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let (left, top) = (x.floor(), y.floor());
        let (across, down) = (x - left, y - top);
        let (left, top) = (left as isize, top as isize);
        let mut mixed = [0.; 4];
        for (dx, dy, share) in [
            (0, 0, (1. - across) * (1. - down)),
            (1, 0, across * (1. - down)),
            (0, 1, (1. - across) * down),
            (1, 1, across * down),
        ] {
            let pixel = self.at(left + dx, top + dy);
            for (sum, channel) in mixed.iter_mut().zip(pixel) {
                *sum += channel * share;
            }
        }
        mixed
    }

    fn posed(&self, cut: &Cut, pivot: (f32, f32), pose: Pose) -> Frame {
        let side = self.side as u32;
        let em = cut.font * cut.dense;
        let middle = side as f32 / 2.;
        let pivot = (
            middle + (pivot.0 - 0.5) * cut.width * cut.dense,
            middle + (pivot.1 - 0.5) * em,
        );
        let (sin, cos) = pose.turn.to_radians().sin_cos();
        let mut frame = RgbaImage::new(side, side);
        for (x, y, pixel) in frame.enumerate_pixels_mut() {
            let x = x as f32 + 0.5 - pivot.0 - pose.shift.0 * em;
            let y = y as f32 + 0.5 - pivot.1 - pose.shift.1 * em;
            let [red, green, blue, alpha] = self.sample(
                pivot.0 + (x * cos + y * sin) / pose.scale.0 - 0.5,
                pivot.1 + (y * cos - x * sin) / pose.scale.1 - 0.5,
            );
            if alpha <= 0. {
                continue;
            }
            let lit = |channel: f32| (channel / alpha * pose.glow * 255.).round().min(255.) as u8;
            pixel.0 = [
                lit(blue),
                lit(green),
                lit(red),
                (alpha * 255.).round() as u8,
            ];
        }
        Frame::new(frame)
    }
}

#[cfg(target_os = "macos")]
fn sheet(emoji: &str, cut: &Cut) -> Option<Sheet> {
    use core_foundation::attributed_string::CFMutableAttributedString;
    use core_foundation::base::{CFRange, TCFType};
    use core_foundation::string::CFString;
    use core_graphics::base::kCGImageAlphaPremultipliedLast;
    use core_graphics::color_space::CGColorSpace;
    use core_graphics::context::CGContext;
    use core_text::font::{kCTFontSystemFontType, new_from_name, new_ui_font_for_language};
    use core_text::line::CTLine;
    use core_text::string_attributes::kCTFontAttributeName;

    let size = f64::from(cut.font);
    let font = if cut.family == ".SystemUIFont" {
        new_ui_font_for_language(kCTFontSystemFontType, size, None)
    } else {
        new_from_name(&cut.family, size).ok()?
    };
    let mut string = CFMutableAttributedString::new();
    string.replace_str(&CFString::new(emoji), CFRange::init(0, 0));
    let range = CFRange::init(0, string.char_len());
    unsafe { string.set_attribute(range, kCTFontAttributeName, &font) };
    let line = CTLine::new_with_attributed_string(string.as_concrete_TypeRef());

    let side = (cut.font * SPAN * cut.dense).ceil() as usize;
    let mut bytes = vec![0u8; side * side * 4];
    let context = CGContext::create_bitmap_context(
        Some(bytes.as_mut_ptr().cast()),
        side,
        side,
        8,
        side * 4,
        &CGColorSpace::create_device_rgb(),
        kCGImageAlphaPremultipliedLast,
    );
    let dense = f64::from(cut.dense);
    let span = side as f64 / dense;
    context.scale(dense, dense);
    // The line box sits in the middle, its baseline where the text layout puts it.
    context.set_text_position(
        (span - f64::from(cut.width)) / 2.,
        (span - f64::from(cut.ascent - cut.descent)) / 2.,
    );
    line.draw(&context);
    drop(context);

    let pixels: Vec<[f32; 4]> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel.map(|channel| f32::from(channel) / 255.))
        .collect();
    pixels
        .iter()
        .any(|pixel| pixel[3] > 0.)
        .then_some(Sheet { side, pixels })
}

#[cfg(not(target_os = "macos"))]
fn sheet(_: &str, _: &Cut) -> Option<Sheet> {
    None
}

fn build(emoji: &str, tilt: bool, cut: &Cut) -> Option<RenderImage> {
    let sheet = sheet(emoji, cut)?;
    let frames: Vec<Frame> = if tilt {
        (0..=TILT as usize)
            .map(|step| sheet.posed(cut, (0.5, 0.5), turned(-(step as f32))))
            .collect()
    } else {
        let script = Gesture::of(emoji).script();
        let last = (script.span * RATE).ceil();
        (0..=last as usize)
            .map(|step| sheet.posed(cut, script.pivot, script.pose(step as f32 / last)))
            .collect()
    };
    Some(RenderImage::new(frames))
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    emoji: SharedString,
    tilt: bool,
    font: u32,
    em: u32,
}

struct Reel {
    image: Option<Arc<RenderImage>>,
    used: u64,
}

#[derive(Default)]
struct Reels {
    held: HashMap<Key, Reel>,
    clock: u64,
}

impl Global for Reels {}

fn weight(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .filter_map(|frame| image.as_bytes(frame))
        .map(<[u8]>::len)
        .sum()
}

// `font` is the text size whose look the reel keeps, `shown` the largest size it is drawn at.
fn reel(
    emoji: &SharedString,
    tilt: bool,
    (font, shown): (f32, f32),
    window: &Window,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    if cx.reduce_motion() || emojis::get(emoji).is_none() {
        return None;
    }
    let key = Key {
        emoji: emoji.clone(),
        tilt,
        font: font.round() as u32,
        em: (shown * window.scale_factor()).round() as u32,
    };
    let reels = cx.default_global::<Reels>();
    reels.clock += 1;
    let used = reels.clock;
    if let Some(reel) = reels.held.get_mut(&key) {
        reel.used = used;
        return reel.image.clone();
    }
    reels.held.insert(key.clone(), Reel { image: None, used });
    let style = window.text_style();
    let run = TextRun {
        len: emoji.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(emoji.clone(), px(font), &[run], None);
    let cut = Cut {
        family: style.font_family,
        font,
        dense: key.em as f32 / font,
        width: line.width.into(),
        ascent: line.ascent.into(),
        descent: line.descent.into(),
    };
    let built = cx.background_spawn({
        let key = key.clone();
        async move { build(&key.emoji, key.tilt, &cut) }
    });
    cx.spawn(async move |cx| {
        let image = built.await.map(Arc::new);
        cx.update(|cx| store(key, image, cx));
    })
    .detach();
    None
}

fn store(key: Key, image: Option<Arc<RenderImage>>, cx: &mut App) {
    let reels = cx.default_global::<Reels>();
    if let Some(reel) = reels.held.get_mut(&key) {
        reel.image = image;
    }
    let mut dropped = Vec::new();
    loop {
        let held = |reel: &Reel| reel.image.as_deref().map_or(0, weight);
        if reels.held.values().map(held).sum::<usize>() <= MAX_BYTES {
            break;
        }
        let oldest = reels
            .held
            .iter()
            .filter(|(other, reel)| **other != key && reel.image.is_some())
            .min_by_key(|(_, reel)| reel.used)
            .map(|(key, _)| key.clone());
        let Some(reel) = oldest.and_then(|key| reels.held.remove(&key)) else {
            break;
        };
        dropped.extend(reel.image);
    }
    for image in dropped {
        cx.drop_image(image, None);
    }
    cx.refresh_windows();
}

fn sprite(image: Arc<RenderImage>, frame: usize, size: Pixels) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let _ =
                        window.paint_image(bounds, bounds, Corners::default(), image, frame, false);
                },
            )
            .flex_shrink_0()
            .size(size * SPAN),
        )
}

fn label(emoji: &SharedString, size: Pixels) -> Div {
    div()
        .text_size(size)
        .line_height(size * LINE)
        .child(emoji.clone())
}

fn bits(since: f32, size: Pixels) -> impl Iterator<Item = Div> {
    let level = curve(BITS_EASE, (since / BITS_SPAN).min(1.));
    let side = size * (0.15 * (1. - 0.4 * level));
    BITS.into_iter().map(move |(turn, tint)| {
        let (sin, cos) = turn.to_radians().sin_cos();
        let reach = size * (0.8 * level);
        div()
            .absolute()
            .left_1_2()
            .top_1_2()
            .ml(reach * sin - side / 2.)
            .mt(-(reach * cos) - side / 2.)
            .size(side)
            .rounded(size * 0.05)
            .bg(rgb(tint))
            .opacity(1. - level)
    })
}

fn puff(since: f32, size: Pixels, tint: Hsla) -> Div {
    let time = (since / PUFF_SPAN).min(1.);
    let level = curve(EASE_OUT, time);
    let side = size * (0.35 * (0.4 + 1.2 * level));
    let shown = if time < 0.25 {
        curve(EASE_OUT, time / 0.25)
    } else {
        1. - curve(EASE_OUT, (time - 0.25) / 0.75)
    };
    div()
        .absolute()
        .left(size * (0.375 - 0.25 * level) - side / 2.)
        .top(size * (0.875 + 0.3 * level) - side / 2.)
        .size(side)
        .rounded_full()
        .bg(tint.opacity(0.2))
        .opacity(shown)
}

#[derive(Clone)]
pub(super) struct Face {
    reel: Arc<RenderImage>,
    gesture: Gesture,
    font: f32,
    since: Option<f32>,
}

impl Face {
    pub(super) fn playing(&self) -> bool {
        self.since.is_some()
    }
}

pub(super) fn face(
    emoji: &SharedString,
    since: Option<Duration>,
    (font, shown): (f32, f32),
    window: &Window,
    cx: &mut App,
) -> Option<Face> {
    let reel = reel(emoji, false, (font, shown), window, cx)?;
    let gesture = Gesture::of(emoji);
    let since = since
        .map(|since| since.as_secs_f32())
        .filter(|since| *since < gesture.lasts());
    Some(Face {
        reel,
        gesture,
        font,
        since,
    })
}

pub(super) fn tilt(
    emoji: &SharedString,
    (font, shown): (f32, f32),
    window: &Window,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    reel(emoji, true, (font, shown), window, cx)
}

// A face at rest and at its own size draws as text, so it keeps the system's look.
pub(super) fn face_of(emoji: &SharedString, face: Option<&Face>, size: Pixels, tint: Hsla) -> Div {
    let held = div().relative().flex_shrink_0();
    let Some(face) = face.filter(|face| face.playing() || size != px(face.font)) else {
        return held.child(label(emoji, size));
    };
    let last = face.reel.frame_count() - 1;
    let since = face.since.unwrap_or(f32::MAX);
    let frame = ((since * RATE).round() as usize).min(last);
    held.child(label(emoji, size).opacity(0.))
        .child(sprite(face.reel.clone(), frame, size))
        .when(face.gesture == Gesture::Party && face.playing(), |this| {
            this.children(bits(since, size))
        })
        .when(face.gesture == Gesture::Launch && face.playing(), |this| {
            this.child(puff(since, size, tint))
        })
}

pub(super) fn tilted(
    emoji: &SharedString,
    reel: Option<&Arc<RenderImage>>,
    turn: f32,
    size: Pixels,
) -> Div {
    let held = div().relative().flex_shrink_0();
    match reel {
        Some(reel) => held.child(label(emoji, size).opacity(0.)).child(sprite(
            reel.clone(),
            turn.round().clamp(0., TILT) as usize,
            size,
        )),
        None => held.child(label(emoji, size)),
    }
}
