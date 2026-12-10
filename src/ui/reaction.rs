use std::array;
use std::cell::Cell;
use std::f32::consts::PI;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    AnimationExt as _, App, Bounds, BoxShadow, Context, Div, ElementId, FontWeight, Hsla, Pixels,
    Point, RenderImage, Rgba, SharedString, SpringAnimation, SpringConfig, WeakEntity, Window,
    black, div, ease_out_quint, point, prelude::*, px, sampled_easing, size, transparent_black,
};

use super::gesture::{self, Face, LINE};
use super::message::{MessageAction, act, is_actionable, more_reactions};
use super::motion::{BOUNCE, roll};
use super::shell::AppShell;
use super::widgets::{hint, icon_button, name_list};
use crate::model::Message;
use crate::theme::Palette;

pub(super) const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🎉"];

const MORPH: SpringConfig = SpringConfig::new(280., 22., 1.);
const CLOSE: Duration = Duration::from_millis(240);
const LEAD: Duration = Duration::from_millis(70);
const STAGGER: Duration = Duration::from_millis(34);
const ENTER: Duration = Duration::from_millis(260);
const HANG: Duration = Duration::from_millis(340);
const DROP: Duration = Duration::from_millis(300);
const POP: Duration = Duration::from_millis(260);
const PATIENCE: Duration = Duration::from_millis(2500);
const FADE: Duration = Duration::from_millis(200);

const CELL: Pixels = px(32.);
const CELL_HEIGHT: Pixels = px(30.);
const PAD: Pixels = px(5.);
const MORE: Pixels = px(26.);
const PILL_WIDTH: Pixels = px(230.);
const PILL_HEIGHT: Pixels = px(40.);
const FLOAT_INSET: Pixels = px(6.);
const GLYPH: f32 = 20.;
const GROWN: f32 = 1.36;
const LIFTED: f32 = 25.;
const APEX: Pixels = px(38.);
const FLYER: Pixels = px(44.);
const CHIP_HEIGHT: Pixels = px(28.);
const CHIP_BORDER: Pixels = px(1.5);
const CHIP_PAD: Pixels = px(6.);
const CHIP_SLOT: Pixels = px(20.);
const CHIP_GLYPH: f32 = 15.;

#[derive(Clone, Copy, Default)]
struct Spots {
    origin: Option<Point<Pixels>>,
    bubble: Option<Bounds<Pixels>>,
    chip: Option<Bounds<Pixels>>,
}

struct Flight {
    emoji: SharedString,
    slot: Option<usize>,
    at: Instant,
    seen: Option<Instant>,
}

pub(in crate::ui) struct Reacting {
    key: SharedString,
    open: bool,
    from: f32,
    turned: Option<Instant>,
    hovered: Option<(usize, Instant)>,
    flight: Option<Flight>,
    spots: Rc<Cell<Spots>>,
}

impl Reacting {
    fn level(&self, now: Instant) -> (f32, bool) {
        let rest = if self.open { 1. } else { 0. };
        let Some(turned) = self.turned else {
            return (rest, false);
        };
        let since = now.saturating_duration_since(turned).as_secs_f32();
        if self.open {
            let (span, spring) = sampled_easing(MORPH, 0.002);
            let time = since / span.as_secs_f32();
            (
                self.from + (1. - self.from) * spring(time.min(1.)),
                time < 1.,
            )
        } else {
            let time = since / CLOSE.as_secs_f32();
            (self.from * (1. - ease_out_quint()(time.min(1.))), time < 1.)
        }
    }

    fn turn(&mut self, now: Instant) {
        self.from = self.level(now).0;
        self.open = false;
        self.hovered = None;
        self.turned = self.turned.map(|_| now);
    }
}

#[derive(Clone)]
struct Flying {
    emoji: SharedString,
    slot: Option<usize>,
    lift: f32,
    fall: f32,
    shown: f32,
    tilt: Option<Arc<RenderImage>>,
    cheer: Option<Face>,
}

impl Flying {
    fn landed(&self) -> bool {
        self.fall >= 1.
    }

    // Without a gesture to play in the chip, the flyer stays for a landing pop.
    fn aloft(&self) -> bool {
        !self.landed()
            || self.cheer.is_none() && self.fall < 1. + POP.as_secs_f32() / DROP.as_secs_f32()
    }
}

#[derive(Clone)]
pub(in crate::ui) struct ReactionFrame {
    pub key: SharedString,
    pub level: f32,
    open: bool,
    since: Duration,
    hovered: Option<usize>,
    faces: [Option<Face>; QUICK_REACTIONS.len()],
    flight: Option<Flying>,
    spots: Rc<Cell<Spots>>,
}

impl AppShell {
    pub(super) fn open_reactions(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        // The press that closed the pill is the same one that reaches its button.
        let closing = self
            .reacting
            .as_ref()
            .is_some_and(|held| held.key == *key && !held.open && held.flight.is_none());
        if closing {
            return;
        }
        self.reacting = Some(Reacting {
            key: key.clone(),
            open: true,
            from: 0.,
            turned: (!cx.reduce_motion()).then(Instant::now),
            hovered: None,
            flight: None,
            spots: Rc::default(),
        });
        cx.notify();
    }

    pub(super) fn close_reactions(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(held) = self.reacting.as_mut().filter(|held| held.open) else {
            return false;
        };
        held.turn(Instant::now());
        cx.notify();
        true
    }

    pub(super) fn launch_reaction(
        &mut self,
        key: &SharedString,
        emoji: SharedString,
        slot: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if cx.reduce_motion() {
            self.close_reactions(cx);
            return;
        }
        let now = Instant::now();
        let flight = Flight {
            emoji,
            slot,
            at: now,
            seen: None,
        };
        self.fly(key, flight, now, cx);
    }

    pub(super) fn cheer_reaction(
        &mut self,
        key: &SharedString,
        emoji: SharedString,
        cx: &mut Context<Self>,
    ) {
        if cx.reduce_motion() {
            return;
        }
        let now = Instant::now();
        let flight = Flight {
            emoji,
            slot: None,
            at: now,
            seen: now.checked_sub(DROP),
        };
        self.fly(key, flight, now, cx);
    }

    fn fly(&mut self, key: &SharedString, flight: Flight, now: Instant, cx: &mut Context<Self>) {
        match self.reacting.as_mut().filter(|held| held.key == *key) {
            Some(held) => {
                if held.open {
                    held.turn(now);
                }
                held.spots.set(Spots {
                    chip: None,
                    ..held.spots.get()
                });
                held.flight = Some(flight);
            }
            None => {
                self.reacting = Some(Reacting {
                    key: key.clone(),
                    open: false,
                    from: 0.,
                    turned: None,
                    hovered: None,
                    flight: Some(flight),
                    spots: Rc::default(),
                });
            }
        }
        cx.notify();
    }

    fn hover_reaction(&mut self, index: usize, hovered: bool, cx: &mut Context<Self>) {
        let Some(held) = self.reacting.as_mut() else {
            return;
        };
        if hovered {
            held.hovered = Some((index, Instant::now()));
        } else if held.hovered.is_some_and(|(at, _)| at == index) {
            held.hovered = None;
        }
        cx.notify();
    }

    pub(super) fn reaction_frame(
        &mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<ReactionFrame> {
        let held = self.reacting.as_mut()?;
        let now = Instant::now();
        let (level, moving) = held.level(now);
        let chip = held.spots.get().chip.is_some();
        let flight = held.flight.as_mut().and_then(|flight| {
            if flight.seen.is_none() && chip {
                flight.seen = Some(now.max(flight.at + HANG));
            }
            let since = now.saturating_duration_since(flight.at);
            let (span, spring) = sampled_easing(BOUNCE, 0.002);
            let lift = spring((since.as_secs_f32() / span.as_secs_f32()).min(1.));
            let (fall, shown) = match flight.seen {
                Some(seen) => (
                    now.saturating_duration_since(seen).as_secs_f32() / DROP.as_secs_f32(),
                    1.,
                ),
                None => (
                    0.,
                    PATIENCE.saturating_sub(since).as_secs_f32() / FADE.as_secs_f32(),
                ),
            };
            let cheered = flight
                .seen
                .and_then(|seen| now.checked_duration_since(seen + DROP));
            let done = cheered.is_some_and(|since| since >= gesture::span(&flight.emoji));
            (!done && shown > 0.).then(|| Flying {
                emoji: flight.emoji.clone(),
                slot: flight.slot,
                lift,
                fall,
                shown: shown.min(1.),
                tilt: gesture::tilt(&flight.emoji, (CHIP_GLYPH, LIFTED), window, cx),
                cheer: gesture::face(&flight.emoji, cheered, (CHIP_GLYPH, CHIP_GLYPH), window, cx),
            })
        });
        if flight.is_none() {
            held.flight = None;
        }
        if !held.open && !moving && flight.is_none() {
            self.reacting = None;
            return None;
        }
        let faces = array::from_fn(|index| {
            if !held.open && level <= 0. {
                return None;
            }
            let since = held
                .hovered
                .filter(|(at, _)| *at == index)
                .map(|(_, since)| now.saturating_duration_since(since));
            let emoji = SharedString::new_static(QUICK_REACTIONS[index]);
            gesture::face(&emoji, since, (GLYPH, GLYPH * GROWN), window, cx)
        });
        let playing = faces.iter().flatten().any(Face::playing);
        if moving || flight.is_some() || playing {
            window.request_animation_frame();
        }
        Some(ReactionFrame {
            key: held.key.clone(),
            level,
            open: held.open,
            since: held.turned.map_or(Duration::MAX, |turned| {
                now.saturating_duration_since(turned)
            }),
            hovered: held.hovered.map(|(index, _)| index),
            faces,
            flight,
            spots: held.spots.clone(),
        })
    }
}

fn morphs(message: &Message) -> bool {
    message.preview.is_none() && !message.file
}

fn blend(from: Hsla, to: Hsla, level: f32) -> Hsla {
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let mix = |from: f32, to: f32| from + (to - from) * level;
    Rgba {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(from.a, to.a),
    }
    .into()
}

impl ReactionFrame {
    fn entered(&self, order: usize) -> f32 {
        if !self.open {
            return self.level.clamp(0., 1.).powi(2);
        }
        let since = self.since.saturating_sub(LEAD + STAGGER * order as u32);
        ease_out_quint()((since.as_secs_f32() / ENTER.as_secs_f32()).min(1.))
    }

    pub(super) fn picker(
        &self,
        content: Div,
        key: &SharedString,
        message: &Message,
        palette: &Palette,
        shell: &WeakEntity<AppShell>,
    ) -> Div {
        let spots = self.spots.clone();
        let wrapper = div()
            .relative()
            .min_w_0()
            .on_children_prepainted(move |bounds, _, _| {
                spots.set(Spots {
                    bubble: bounds.first().copied(),
                    ..spots.get()
                });
            });
        let level = self.level;
        let Some(bubble) = self.spots.get().bubble.filter(|_| level > 0.) else {
            return wrapper.child(content);
        };

        let morph = morphs(message);
        let inset = if morph { px(0.) } else { FLOAT_INSET };
        let shown = level.clamp(0., 1.);
        let (from, tint, cover, content) = if morph {
            let start = if message.own && !message.highlight {
                palette.ink
            } else {
                palette.bubble
            };
            (
                bubble.size,
                blend(start, palette.bubble, shown),
                (level * 6.).clamp(0., 1.),
                content.opacity(1. - ((level - 0.17) * 4.).clamp(0., 1.)),
            )
        } else {
            (
                size(PILL_HEIGHT, PILL_HEIGHT),
                palette.layer,
                shown,
                content,
            )
        };

        let cells = QUICK_REACTIONS.iter().enumerate().map(|(index, emoji)| {
            let grow = match self.hovered {
                Some(hovered) if hovered == index => GROWN,
                Some(hovered) if hovered.abs_diff(index) == 1 => 1.12,
                _ => 1.,
            };
            let glyph = px(GLYPH * grow);
            let taken = self
                .flight
                .as_ref()
                .is_some_and(|flight| flight.slot == Some(index));
            let entered = self.entered(index);
            let hovering = shell.clone();
            let face = self.faces[index].clone();
            let tint = palette.text;
            div()
                .id(("quick-reaction", index))
                .relative()
                .top(px(6.) * (1. - entered))
                .opacity(if taken { 0. } else { entered })
                .flex()
                .flex_shrink_0()
                .items_end()
                .justify_center()
                .w(CELL)
                .h(CELL_HEIGHT)
                .pb(px(3.))
                .cursor_pointer()
                .when_some(emojis::get(emoji), |this, found| {
                    this.tooltip(hint(found.name()))
                })
                .on_hover(move |hovered, _, cx| {
                    let _ = hovering.update(cx, |this, cx| {
                        this.hover_reaction(index, *hovered, cx);
                    });
                })
                .on_click(act(
                    shell,
                    key,
                    MessageAction::Launch((*emoji).into(), Some(index)),
                ))
                .child(div().with_spring(
                    ("quick-glyph", index),
                    SpringAnimation::new(BOUNCE).to(glyph),
                    move |this, glyph| {
                        let emoji = SharedString::new_static(emoji);
                        this.child(gesture::face_of(&emoji, face.as_ref(), glyph, tint))
                    },
                ))
        });

        let closing = shell.clone();
        let pill = h_flex()
            .absolute()
            .bottom(inset)
            .map(|this| {
                if message.own {
                    this.right(inset)
                } else {
                    this.left(inset)
                }
            })
            .w(from.width + (PILL_WIDTH - from.width) * level)
            .h(from.height + (PILL_HEIGHT - from.height) * level)
            .items_end()
            .px(PAD)
            .pb(PAD)
            .rounded(PILL_HEIGHT / 2.)
            .bg(tint)
            .opacity(cover)
            .occlude()
            .when(!morph, |this| {
                this.border_1()
                    .border_color(palette.surface_border)
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(2.), black().opacity(0.12)).blur_radius(px(8.)),
                    ])
            })
            .when(!self.open || level < 0.98, |this| this.overflow_hidden())
            .when(self.open, |this| {
                this.on_mouse_down_out(move |_, _, cx| {
                    let _ = closing.update(cx, |this, cx| this.close_reactions(cx));
                })
            })
            .children(cells)
            .child(
                icon_button("more-reactions", IconName::Ellipsis, palette)
                    .size(MORE)
                    .mb(px(2.))
                    .rounded_full()
                    .opacity(self.entered(QUICK_REACTIONS.len()))
                    .tooltip(hint("More"))
                    .on_click(more_reactions(shell, key)),
            );
        wrapper.child(content).child(pill)
    }

    pub(super) fn stage(&self, column: Div, message: &Message) -> Div {
        let held = self.spots.clone();
        let spots = held.get();
        let stage = div()
            .relative()
            .w_full()
            .on_children_prepainted(move |bounds, _, _| {
                held.set(Spots {
                    origin: bounds.first().map(|bounds| bounds.origin),
                    ..held.get()
                });
            })
            .child(column);
        let aloft = self.flight.as_ref().filter(|flight| flight.aloft());
        let (Some(flight), Some(origin), Some(bubble)) = (aloft, spots.origin, spots.bubble) else {
            return stage;
        };

        let own = message.own;
        let inset = if morphs(message) { px(0.) } else { FLOAT_INSET };
        let rest = bubble.bottom() - inset - PILL_HEIGHT / 2.;
        let apex = rest - APEX;
        let (x, from, shown) = match flight.slot {
            Some(slot) => {
                let left = if own {
                    bubble.right() - inset - PILL_WIDTH
                } else {
                    bubble.left() + inset
                };
                (left + PAD + CELL * (slot as f32 + 0.5), rest, flight.shown)
            }
            None => {
                let x = if own {
                    bubble.right() - px(24.)
                } else {
                    bubble.left() + px(24.)
                };
                (x, apex + px(10.), flight.shown * (flight.lift * 3.).min(1.))
            }
        };
        let mut at = point(x, from + (apex - from) * flight.lift);
        let mut glyph = GLYPH + (LIFTED - GLYPH) * flight.lift.min(1.);
        if let Some(chip) = spots.chip {
            let fall = flight.fall.clamp(0., 1.);
            let aim = point(
                chip.left() + CHIP_BORDER + CHIP_PAD + CHIP_SLOT / 2.,
                chip.center().y,
            );
            at.x += (aim.x - at.x) * (1. - (1. - fall).powi(2));
            at.y += (aim.y - at.y) * fall.powi(2);
            glyph += (CHIP_GLYPH - glyph) * fall;
            let pop = ((flight.fall - 1.) * DROP.as_secs_f32() / POP.as_secs_f32()).clamp(0., 1.);
            glyph *= 1. + 0.4 * (pop * PI).sin() * (1. - pop);
        }
        stage.child(
            div()
                .absolute()
                .left(at.x - origin.x - FLYER / 2.)
                .top(at.y - origin.y - FLYER / 2.)
                .size(FLYER)
                .flex()
                .items_center()
                .justify_center()
                .opacity(shown)
                .child(gesture::tilted(
                    &flight.emoji,
                    flight.tilt.as_ref(),
                    gesture::TILT * flight.lift.clamp(0., 1.) * (1. - flight.fall.clamp(0., 1.)),
                    px(glyph),
                )),
        )
    }
}

pub(super) fn reactions(
    key: &SharedString,
    message: &Message,
    frame: Option<&ReactionFrame>,
    palette: &Palette,
    shell: &WeakEntity<AppShell>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let Palette {
        ink,
        bubble,
        selected,
        text,
        text_muted,
        ..
    } = *palette;
    let flight = frame.and_then(|frame| Some((frame.flight.as_ref()?, &frame.spots)));
    let aimed = flight.and_then(|(flight, _)| {
        message
            .reactions
            .iter()
            .position(|reaction| reaction.key == flight.emoji)
    });
    let landed = flight.is_none_or(|(flight, _)| flight.landed());
    let aloft = flight.is_some_and(|(flight, _)| flight.aloft());
    let cheer = flight.and_then(|(flight, _)| flight.cheer.as_ref());

    let row = h_flex()
        .flex_wrap()
        .gap(px(5.))
        .pt(px(5.))
        .when(message.own, |this| this.justify_end());
    let row = match (aimed, flight) {
        (Some(index), Some((_, spots))) => {
            let spots = spots.clone();
            row.on_children_prepainted(move |bounds, _, _| {
                spots.set(Spots {
                    chip: bounds.get(index).copied(),
                    ..spots.get()
                });
            })
        }
        _ => row,
    };

    let chips: Vec<_> = message
        .reactions
        .iter()
        .enumerate()
        .map(|(index, reaction)| {
            let aimed = aimed == Some(index);
            let count = if aimed && !landed {
                reaction.senders.len().saturating_sub(1)
            } else {
                reaction.senders.len()
            };
            let face = if emojis::get(&reaction.key).is_some() {
                gesture::face_of(&reaction.key, cheer.filter(|_| aimed), px(CHIP_GLYPH), text)
            } else {
                div()
                    .truncate()
                    .text_size(px(12.5))
                    .line_height(px(CHIP_GLYPH * LINE))
                    .child(reaction.key.clone())
            };
            let counter = ElementId::Name(format!("{key} {}", reaction.key).into());
            let names = SharedString::from(name_list(reaction.senders.iter()));
            h_flex()
                .id(("reaction", index))
                .flex_shrink_0()
                .gap(px(4.))
                .h(CHIP_HEIGHT)
                .pl(CHIP_PAD)
                .pr(px(10.))
                .rounded_full()
                .border(CHIP_BORDER)
                .bg(bubble)
                .border_color(if reaction.own {
                    ink
                } else {
                    transparent_black()
                })
                .hover(|style| style.bg(selected))
                .tooltip(move |window, cx| Tooltip::new(names.clone()).build(window, cx))
                .on_click(act(shell, key, MessageAction::React(reaction.key.clone())))
                .child(
                    h_flex()
                        .justify_center()
                        .min_w(CHIP_SLOT)
                        .max_w(px(140.))
                        .when(aimed && aloft, |this| this.opacity(0.))
                        .child(face),
                )
                .child(
                    roll(counter, count.to_string(), px(18.), window, cx)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if reaction.own { ink } else { text_muted }),
                )
        })
        .collect();

    row.children(chips).when(is_actionable(message), |this| {
        this.child(
            div()
                .id("add-reaction")
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .size(CHIP_HEIGHT)
                .rounded_full()
                .bg(bubble)
                .text_color(text_muted)
                .hover(|style| style.bg(selected).text_color(text))
                .tooltip(hint("React"))
                .on_click(act(shell, key, MessageAction::PickReaction))
                .child(Icon::new(IconName::FaceSlightlySmilingPlus).size_3p5()),
        )
    })
}
