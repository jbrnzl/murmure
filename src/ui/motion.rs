use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, App, ElementId, Pixels, SharedString, SpringConfig, Stateful,
    Window, div, ease_out_quint, prelude::*, px, sampled_easing,
};

pub const SNAP: SpringConfig = SpringConfig::new(260., 26., 1.);
pub const BOUNCE: SpringConfig = SpringConfig::new(300., 17., 1.);
pub const DRIFT: SpringConfig = SpringConfig::new(150., 20., 1.);

const RISE: Duration = Duration::from_millis(420);
const STAGGER: Duration = Duration::from_millis(28);
const STAGGERED: usize = 12;
const RISE_FROM: f32 = 10.;
const LAND_FROM: f32 = 26.;
const ROLL_IN: Duration = Duration::from_millis(380);
const ROLL_OUT: Duration = Duration::from_millis(200);
const ROLL_SHIFT: f32 = 0.8;

pub fn rise(id: impl Into<ElementId>, order: usize, content: impl IntoElement) -> impl IntoElement {
    let delay = STAGGER * order.min(STAGGERED) as u32;
    let total = RISE + delay;
    let lead = delay.as_secs_f32() / total.as_secs_f32();
    let ease = ease_out_quint();
    div()
        .relative()
        .flex_shrink_0()
        .child(content)
        .with_animation(id, Animation::new(total), move |this, time| {
            let level = ease(((time - lead) / (1. - lead)).clamp(0., 1.));
            this.opacity(level).top(px(RISE_FROM * (1. - level)))
        })
}

pub fn land(id: impl Into<ElementId>, content: impl IntoElement) -> impl IntoElement {
    let (duration, spring) = sampled_easing(BOUNCE, 0.002);
    div()
        .relative()
        .flex_shrink_0()
        .child(content)
        .with_animation(id, Animation::new(duration), move |this, time| {
            let level = spring(time);
            this.opacity((time * 6.).min(1.))
                .top(px(LAND_FROM * (1. - level)))
        })
}

struct Rolled {
    shown: SharedString,
    left: Option<SharedString>,
    turn: usize,
}

pub fn roll(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    line: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<gpui_kit::Div> {
    let id = id.into();
    let text = text.into();
    let state = window.use_keyed_state(id.clone(), cx, |_, _| Rolled {
        shown: text.clone(),
        left: None,
        turn: 0,
    });
    let (left, turn) = state.update(cx, |state, _| {
        if state.shown != text {
            state.left = Some(std::mem::replace(&mut state.shown, text.clone()));
            state.turn += 1;
        }
        (state.left.clone(), state.turn)
    });
    let slot = div()
        .id(id)
        .relative()
        .min_w_0()
        .h(line)
        .line_height(line)
        .overflow_hidden();
    let Some(left) = left else {
        return slot.child(div().truncate().child(text));
    };
    let ease = ease_out_quint();
    slot.child(
        div()
            .absolute()
            .left_0()
            .whitespace_nowrap()
            .child(left)
            .with_animation(
                ("roll-out", turn),
                Animation::new(ROLL_OUT),
                move |this, time| this.top(line * (-ROLL_SHIFT * time)).opacity(1. - time),
            ),
    )
    .child(div().relative().truncate().child(text).with_animation(
        ("roll-in", turn),
        Animation::new(ROLL_IN).with_easing(ease),
        move |this, level| this.top(line * (ROLL_SHIFT * (1. - level))).opacity(level),
    ))
}
