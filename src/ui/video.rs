use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    AnyElement, Bounds, Context, Div, MouseButton, Pixels, RenderImage, SharedString, Stateful,
    Task, WeakEntity, Window, black, div, prelude::*, px, relative, white,
};

use super::media::{Media, PREVIEW_MAX_SIDE, picture, preview_size, release};
use super::message::{MessageAction, act};
use super::shell::AppShell;
use crate::matrix::Command;
use crate::model::{Message, Video};
use crate::player::{Container, Player};
use crate::theme::Palette;

const GROUP: &str = "video";
const TICK: Duration = Duration::from_millis(8);
const INSET: Pixels = px(8.);
// Below this width the controls keep to the essentials.
const ROOMY: Pixels = px(200.);

pub(super) struct Playback {
    key: SharedString,
    uri: SharedString,
    container: Container,
    player: Option<Player>,
    image: Option<Arc<RenderImage>>,
    muted: bool,
    track: Rc<Cell<Bounds<Pixels>>>,
    _pump: Option<Task<()>>,
}

pub(in crate::ui) struct VideoFrame {
    pub(super) key: SharedString,
    image: Option<Arc<RenderImage>>,
    loading: bool,
    paused: bool,
    muted: bool,
    position: f64,
    duration: Option<f64>,
    track: Rc<Cell<Bounds<Pixels>>>,
}

impl AppShell {
    pub(super) fn video_frame(&self) -> Option<VideoFrame> {
        let playback = self.video.as_ref()?;
        let player = playback.player.as_ref();
        Some(VideoFrame {
            key: playback.key.clone(),
            image: playback.image.clone(),
            loading: player.is_none(),
            paused: player.is_some_and(Player::paused),
            muted: playback.muted,
            position: player.map_or(0., Player::position),
            duration: player.and_then(Player::duration),
            track: playback.track.clone(),
        })
    }

    pub(super) fn toggle_video(
        &mut self,
        key: &SharedString,
        message: &Message,
        cx: &mut Context<Self>,
    ) {
        if let Some(playback) = self.video.as_mut().filter(|held| held.key == *key) {
            if let Some(player) = &mut playback.player {
                player.set_paused(!player.paused());
            }
            return;
        }
        let (Some(video), Some(attachment)) = (&message.video, &message.attachment) else {
            return;
        };
        self.stop_video(cx);
        let media = attachment.media.video();
        self.video = Some(Playback {
            key: key.clone(),
            uri: media.uri.clone(),
            container: video.container,
            player: None,
            image: None,
            muted: false,
            track: Rc::default(),
            _pump: None,
        });
        self.matrix.send(Command::FetchMedia(media));
    }

    pub(super) fn video_loaded(
        &mut self,
        uri: SharedString,
        bytes: Option<Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(playback) = self
            .video
            .as_mut()
            .filter(|held| held.uri == uri && held.player.is_none())
        else {
            return;
        };
        let side = (PREVIEW_MAX_SIDE * window.scale_factor()) as u32;
        let Some(player) = bytes.and_then(|bytes| Player::new(bytes, playback.container, side))
        else {
            self.fail_video(cx);
            return;
        };
        playback.player = Some(player);
        playback._pump = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let playing = this.update_in(cx, |this, window, cx| this.video_tick(window, cx));
                if !playing.unwrap_or(false) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn video_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(playback) = &mut self.video else {
            return false;
        };
        let Some(player) = &mut playback.player else {
            return false;
        };
        if player.failed() {
            self.fail_video(cx);
            return false;
        }
        if player.ended() {
            self.stop_video(cx);
            return false;
        }
        if let Some(image) = player.frame() {
            let key = playback.key.clone();
            match playback.image.replace(image) {
                Some(shown) => cx.drop_image(shown, Some(window)),
                // The first frame gives its size to a video that did not declare one.
                None => self.remeasure(cx, |held, _| *held == key),
            }
            cx.notify();
        }
        true
    }

    pub(super) fn stop_video(&mut self, cx: &mut Context<Self>) {
        if let Some(playback) = self.video.take() {
            release(playback.image, cx);
            cx.notify();
        }
    }

    fn fail_video(&mut self, cx: &mut Context<Self>) {
        self.stop_video(cx);
        self.show_toast("Could not play this video", true, cx);
    }

    fn seek_video(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(playback) = &mut self.video else {
            return;
        };
        let track = playback.track.get();
        let Some(player) = &mut playback.player else {
            return;
        };
        let Some(duration) = player.duration().filter(|_| track.size.width > px(0.)) else {
            return;
        };
        let part = ((x - track.left()) / track.size.width).clamp(0., 1.);
        player.seek(duration * f64::from(part));
        cx.notify();
    }

    fn mute_video(&mut self, cx: &mut Context<Self>) {
        let Some(playback) = &mut self.video else {
            return;
        };
        playback.muted = !playback.muted;
        if let Some(player) = &mut playback.player {
            player.set_muted(playback.muted);
        }
        cx.notify();
    }
}

pub(super) fn video_tile(
    key: &SharedString,
    video: &Video,
    playing: Option<&VideoFrame>,
    media: &Media,
    palette: &Palette,
    shell: &WeakEntity<AppShell>,
) -> Stateful<Div> {
    let image = playing
        .and_then(|playing| playing.image.clone())
        .or_else(|| media.poster(video));
    let natural = video.size.or_else(|| {
        let size = image.as_ref()?.size(0);
        Some((size.width.0 as u32, size.height.0 as u32))
    });
    let (width, height) = preview_size(natural);
    let started = playing.filter(|playing| !playing.loading);
    let centre = match playing {
        Some(playing) if playing.loading => Some(Spinner::new().color(white()).into_any_element()),
        Some(playing) if !playing.paused => None,
        _ => Some(
            Icon::new(IconName::Play)
                .size_5()
                .ml(px(2.))
                .into_any_element(),
        ),
    };
    let length = video.duration.filter(|_| playing.is_none());

    picture(image, width, height, palette)
        .id("video")
        .group(GROUP)
        .cursor_pointer()
        .on_click(act(shell, key, MessageAction::Play))
        .children(centre.map(|centre| disc(centre, width.min(height))))
        .children(length.map(|length| {
            pill()
                .left(INSET)
                .bottom(INSET)
                .h(px(20.))
                .px(px(7.))
                .child(clock(length.as_secs_f64()))
        }))
        .children(started.map(|playing| controls(key, playing, width, shell)))
}

fn pill() -> Div {
    h_flex()
        .absolute()
        .rounded_full()
        .bg(black().opacity(0.5))
        .text_size(px(11.))
        .text_color(white())
}

fn disc(content: AnyElement, room: Pixels) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(44.).min(room))
                .rounded_full()
                .bg(black().opacity(0.5))
                .text_color(white())
                .child(content),
        )
}

fn controls(
    key: &SharedString,
    playing: &VideoFrame,
    width: Pixels,
    shell: &WeakEntity<AppShell>,
) -> Stateful<Div> {
    let played = playing
        .duration
        .map_or(0., |duration| (playing.position / duration).clamp(0., 1.));
    let track = playing.track.clone();
    let (seek, mute) = (shell.clone(), shell.clone());
    let button = |id: &'static str, icon: IconName| {
        div()
            .id(id)
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .size(px(20.))
            .child(Icon::new(icon).size_3p5())
    };
    pill()
        .id("controls")
        .left(INSET)
        .right(INSET)
        .bottom(INSET)
        .h(px(30.))
        .gap_1p5()
        .px(px(7.))
        .when(!playing.paused, |this| {
            this.invisible().group_hover(GROUP, |style| style.visible())
        })
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            button(
                "toggle",
                if playing.paused {
                    IconName::Play
                } else {
                    IconName::Pause
                },
            )
            .on_click(act(shell, key, MessageAction::Play)),
        )
        .child(
            h_flex()
                .flex_1()
                .h_full()
                .on_children_prepainted(move |bounds, _, _| {
                    if let Some(bounds) = bounds.first() {
                        track.set(*bounds);
                    }
                })
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    cx.stop_propagation();
                    let x = event.position.x;
                    let _ = seek.update(cx, |this, cx| this.seek_video(x, cx));
                })
                .child(
                    div()
                        .w_full()
                        .h(px(3.))
                        .rounded_full()
                        .bg(white().opacity(0.3))
                        .child(
                            div()
                                .h_full()
                                .w(relative(played as f32))
                                .rounded_full()
                                .bg(white()),
                        ),
                ),
        )
        .when(width >= ROOMY, |this| {
            this.child(
                div()
                    .flex_shrink_0()
                    .min_w(px(26.))
                    .text_right()
                    .child(clock(playing.position)),
            )
            .child(
                button(
                    "mute",
                    if playing.muted {
                        IconName::VolumeX
                    } else {
                        IconName::Volume2
                    },
                )
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = mute.update(cx, |this, cx| this.mute_video(cx));
                }),
            )
        })
}

fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn writes_times_as_minutes_and_seconds() {
        assert_eq!(clock(7.9), "0:07");
        assert_eq!(clock(125.), "2:05");
    }
}
