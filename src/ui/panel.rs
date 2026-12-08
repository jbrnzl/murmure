use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Animation, AnimationExt as _, AnyWindowHandle, App, Bounds, Context, Div, Entity, FocusHandle,
    FontWeight, HoverListenerMode, Hsla, Pixels, ScrollHandle, SharedString, Stateful,
    Subscription, Task, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, div, ease_out_quint, linear_color_stop, linear_gradient, point, prelude::*, px,
    rgb, size, white,
};

use super::media::Media;
use super::message::CancelCompose;
use super::shell::AppShell;
use super::widgets::with_presence;
use crate::matrix::{Command, Matrix, Outgoing};
use crate::model::{Message, Room, Row};
use crate::theme::Palette;

const WIDTH: Pixels = px(340.);
const MARGIN: Pixels = px(10.);
const PEEK_HEIGHT: Pixels = px(128.);
const CHAT_HEIGHT: Pixels = px(304.);
const PEOPLE_HEIGHT: Pixels = px(286.);
const RADIUS: Pixels = px(30.);
const IDLE_TIME: Duration = Duration::from_secs(7);
const GROW: Duration = Duration::from_millis(280);
const SHOWN_MESSAGES: usize = 30;
const PEOPLE: usize = 6;
const QUICK_EMOJI: [&str; 9] = ["🤘", "🌶️", "💜", "✨", "🤪", "🤔", "🙏", "👽", "👍"];

pub struct Notice {
    pub room_id: SharedString,
    pub title: SharedString,
    pub body: SharedString,
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Peek,
    Chat,
    People,
}

impl View {
    fn height(self) -> Pixels {
        match self {
            View::Peek => PEEK_HEIGHT,
            View::Chat => CHAT_HEIGHT,
            View::People => PEOPLE_HEIGHT,
        }
    }
}

pub struct QuickPanel {
    matrix: Matrix,
    media: Media,
    shell: WeakEntity<AppShell>,
    main: AnyWindowHandle,
    view: View,
    grown_from: Pixels,
    changes: usize,
    notice: Notice,
    room_id: Option<SharedString>,
    rooms: Vec<Room>,
    rows: Vec<Row>,
    read: bool,
    input: Entity<InputState>,
    search: Entity<InputState>,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    hovered: bool,
    hiding: Option<Task<()>>,
    resizing: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

pub(super) struct Opening {
    pub notice: Notice,
    pub rooms: Vec<Room>,
    pub matrix: Matrix,
    pub media: Media,
    pub shell: WeakEntity<AppShell>,
    pub main: AnyWindowHandle,
}

pub(super) fn open(
    opening: Opening,
    cx: &mut App,
) -> Option<(AnyWindowHandle, Entity<QuickPanel>)> {
    let display = cx.primary_display()?;
    let screen = display.visible_bounds();
    let origin = point(
        screen.origin.x + screen.size.width - WIDTH - MARGIN,
        screen.origin.y + MARGIN,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            origin,
            size(WIDTH, PEEK_HEIGHT),
        ))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(display.id()),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| QuickPanel::new(opening, window, cx))
    })
    .ok()
}

impl QuickPanel {
    fn new(opening: Opening, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Write a message…"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions =
            vec![
                cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::PressEnter { .. } => this.send(window, cx),
                        InputEvent::Change => {
                            this.mark_read();
                            this.hide_later(window, cx);
                        }
                        _ => {}
                    }
                }),
                cx.subscribe_in(
                    &search,
                    window,
                    |this, _, event: &InputEvent, window, cx| match event {
                        InputEvent::PressEnter { .. } => this.open_found(window, cx),
                        InputEvent::Change => {
                            this.hide_later(window, cx);
                            cx.notify();
                        }
                        _ => {}
                    },
                ),
            ];
        let Opening {
            notice,
            rooms,
            matrix,
            media,
            shell,
            main,
        } = opening;
        let mut this = Self {
            matrix,
            media,
            shell,
            main,
            view: View::Peek,
            grown_from: PEEK_HEIGHT,
            changes: 0,
            notice,
            room_id: None,
            rooms,
            rows: Vec::new(),
            read: false,
            input,
            search,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            hovered: false,
            hiding: None,
            resizing: None,
            _subscriptions: subscriptions,
        };
        this.hide_later(window, cx);
        this
    }

    pub(super) fn show(&mut self, notice: Notice, window: &mut Window, cx: &mut Context<Self>) {
        if self.view == View::Peek {
            self.notice = notice;
        }
        self.hide_later(window, cx);
        cx.notify();
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    pub(super) fn set_rooms(&mut self, rooms: Vec<Room>, cx: &mut Context<Self>) {
        self.rooms = rooms;
        cx.notify();
    }

    pub(super) fn set_rows(
        &mut self,
        room_id: &SharedString,
        rows: Vec<Row>,
        cx: &mut Context<Self>,
    ) {
        if self.room_id.as_ref() != Some(room_id) {
            return;
        }
        self.rows = rows;
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    fn hide_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hiding = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(IDLE_TIME).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let drafting = [&this.input, &this.search]
                    .iter()
                    .any(|field| !field.read(cx).value().is_empty());
                if !this.hovered && !drafting {
                    this.close(window);
                }
            });
        }));
    }

    fn close(&mut self, window: &mut Window) {
        self.matrix.send(Command::ClosePanel);
        window.remove_window();
    }

    fn switch(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.hide_later(window, cx);
        self.resizing = None;
        self.grown_from = self.view.height();
        self.view = view;
        self.changes += 1;
        let height = view.height();
        if height >= self.grown_from {
            window.resize(size(WIDTH, height));
        } else {
            // The window shrinks once the glass has: a smaller window would cut the animation.
            self.resizing = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(GROW).await;
                let _ = this.update_in(cx, |this, window, _| {
                    window.resize(size(WIDTH, this.view.height()));
                });
            }));
        }
        cx.notify();
    }

    fn open_chat(&mut self, room_id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.room_id.as_ref() != Some(&room_id) {
            self.rows.clear();
            self.read = false;
            self.matrix.send(Command::OpenPanel(room_id.clone()));
            self.room_id = Some(room_id);
            self.input
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.switch(View::Chat, window, cx);
        self.input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn open_people(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.switch(View::People, window, cx);
        self.search.update(cx, |state, cx| state.focus(window, cx));
    }

    fn mark_read(&mut self) {
        if !self.read
            && let Some(room_id) = self.room_id.clone()
        {
            self.read = true;
            self.matrix.send(Command::MarkRead(room_id));
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = self.input.read(cx).value().trim().to_owned();
        if body.is_empty() || self.room_id.is_none() {
            return;
        }
        self.mark_read();
        self.matrix.send(Command::PanelSend(Outgoing {
            body,
            mentions: Vec::new(),
        }));
        self.input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.hide_later(window, cx);
    }

    fn open_in_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room_id) = self.room().map(|room| room.id.clone()) else {
            return;
        };
        let shell = self.shell.clone();
        let _ = self.main.update(cx, |_, window, cx| {
            cx.activate(true);
            window.activate_window();
            let _ = shell.update(cx, |shell, cx| shell.select_room(room_id, cx));
        });
        self.close(window);
    }

    fn room(&self) -> Option<&Room> {
        let room_id = match self.view {
            View::Peek => &self.notice.room_id,
            View::Chat | View::People => self.room_id.as_ref()?,
        };
        self.rooms.iter().find(|room| &room.id == room_id)
    }

    fn people(&self, cx: &App) -> Vec<&Room> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let matches = |room: &&Room| query.is_empty() || room.name.to_lowercase().contains(&query);
        let mut rooms: Vec<_> = self.rooms.iter().filter(matches).collect();
        rooms.sort_by_key(|room| !room.favourite);
        rooms.truncate(PEOPLE);
        rooms
    }

    fn open_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(room_id) = self.people(cx).first().map(|room| room.id.clone()) {
            self.open_chat(room_id, window, cx);
        }
    }

    fn header(&self, title: SharedString, cx: &mut Context<Self>) -> Div {
        h_flex()
            .flex_shrink_0()
            .h(px(40.))
            .gap_1()
            .child(
                header_button("panel-back", IconName::ChevronLeft).on_click(cx.listener(
                    |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_people(window, cx);
                    },
                )),
            )
            .child(
                div()
                    .id("panel-title")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(white())
                    .child(title)
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_in_app(window, cx);
                    })),
            )
            .child(self.close_button(cx))
    }

    fn close_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        header_button("panel-close", IconName::X).on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.close(window);
        }))
    }

    fn render_peek(&self, cx: &mut Context<Self>) -> Div {
        let room = self.room();
        let direct = room.is_some_and(|room| room.direct);
        let avatar = room.and_then(|room| room.avatar.as_ref());
        let title = self.notice.title.clone();
        v_flex()
            .size_full()
            .gap_2()
            .px_4()
            .pt_3()
            .child(self.header(title.clone(), cx))
            .child(
                h_flex()
                    .items_end()
                    .gap_2()
                    .child(self.media.avatar(avatar, &title, px(22.), direct))
                    .child(bubble(false).line_clamp(2).child(self.notice.body.clone())),
            )
    }

    fn render_chat(&self, cx: &mut Context<Self>) -> Div {
        let room = self.room();
        let title = room.map(|room| room.name.clone()).unwrap_or_default();
        let messages: Vec<_> = self.rows.iter().flat_map(Row::messages).collect();
        let shown = &messages[messages.len().saturating_sub(SHOWN_MESSAGES)..];
        let last = shown.len().checked_sub(1);
        let lines = shown.iter().enumerate().map(|(index, (_, message))| {
            let next = shown.get(index + 1).map(|(_, next)| *next);
            let ends =
                next.is_none_or(|next| next.own != message.own || next.sender != message.sender);
            self.line(message, ends, last == Some(index))
        });
        let composer = h_flex()
            .flex_shrink_0()
            .gap_2()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h(px(34.))
                    .pl_1()
                    .pr_2()
                    .rounded_full()
                    .bg(white().opacity(0.10))
                    .border_1()
                    .border_color(white().opacity(0.06))
                    .text_color(white())
                    .child(
                        Input::new(&self.input)
                            .appearance(false)
                            .text_color(white()),
                    ),
            )
            .child(
                round_button("panel-send")
                    .size(px(34.))
                    .bg(accent())
                    .text_color(white())
                    .child(Icon::new(IconName::ArrowUp).size_4())
                    .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
            );
        let emoji =
            h_flex()
                .flex_shrink_0()
                .justify_center()
                .gap_1()
                .children(QUICK_EMOJI.iter().map(|emoji| {
                    round_button(emoji)
                        .size(px(28.))
                        .text_size(px(18.))
                        .hover(|style| style.bg(white().opacity(0.10)))
                        .child(*emoji)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.input.update(cx, |state, cx| {
                                let value = format!("{}{emoji}", state.value());
                                state.set_value(value, window, cx);
                                state.focus(window, cx);
                            });
                        }))
                }));
        v_flex()
            .size_full()
            .px_4()
            .pt_3()
            .child(self.header(title, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("panel-messages")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(v_flex().gap_1().py_2().children(lines)),
                    )
                    .child(div().absolute().top_0().left_0().right_0().h(px(18.)).bg(
                        linear_gradient(
                            180.,
                            linear_color_stop(fade(1.), 0.),
                            linear_color_stop(fade(0.), 1.),
                        ),
                    )),
            )
            .child(composer)
            .child(emoji.mt_2())
            .child(self.handle(cx))
    }

    fn line(&self, message: &Message, ends: bool, last: bool) -> Div {
        let text = if message.redacted {
            SharedString::from("Message deleted")
        } else if message.preview.is_some() {
            "Image".into()
        } else {
            message.body.clone()
        };
        let bubble = bubble(message.own).child(text);
        if message.own {
            let status = if message.pending {
                "Sending…"
            } else if message.readers.is_empty() {
                "Sent"
            } else {
                "Read"
            };
            return v_flex().items_end().child(bubble).when(last, |this| {
                this.child(
                    div()
                        .pt_0p5()
                        .pr_1()
                        .text_size(px(9.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(white().opacity(0.45))
                        .child(status),
                )
            });
        }
        let avatar = if ends {
            self.media.avatar(
                message.sender_avatar.as_ref(),
                &message.sender,
                px(22.),
                true,
            )
        } else {
            div().flex_shrink_0().size(px(22.))
        };
        h_flex().items_end().gap_2().child(avatar).child(bubble)
    }

    fn render_people(&self, cx: &mut Context<Self>) -> Div {
        let close = self.close_button(cx).size(px(24.));
        let people = self.people(cx);
        let palette = Palette::of(cx);
        let cells = people.into_iter().map(|room| {
            let room_id = room.id.clone();
            let unread = room.unread > 0 || room.highlight;
            v_flex()
                .id(room.id.clone())
                .relative()
                .w(px(96.))
                .items_center()
                .gap_1()
                .child(with_presence(
                    self.media
                        .avatar(room.avatar.as_ref(), &room.name, px(64.), true),
                    room.presence,
                    px(64.),
                    glass().opacity(1.),
                    &palette,
                ))
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(white().opacity(0.85))
                        .child(room.name.clone()),
                )
                .when(unread, |this| {
                    this.child(
                        h_flex()
                            .absolute()
                            .top(px(-6.))
                            .right(px(2.))
                            .max_w(px(70.))
                            .gap_1()
                            .px_1p5()
                            .h(px(18.))
                            .rounded_full()
                            .bg(Hsla::from(rgb(0x2c2c2e)))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(accent()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(white())
                                    .child(room.preview.clone()),
                            ),
                    )
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_chat(room_id.clone(), window, cx);
                }))
        });
        let search = h_flex()
            .flex_shrink_0()
            .gap_2()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h(px(34.))
                    .pl_1()
                    .pr_2()
                    .rounded_full()
                    .bg(white().opacity(0.10))
                    .border_1()
                    .border_color(white().opacity(0.06))
                    .text_color(white())
                    .child(
                        Input::new(&self.search)
                            .appearance(false)
                            .text_color(white()),
                    ),
            )
            .child(
                div()
                    .id("panel-search")
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .h(px(34.))
                    .px_3p5()
                    .rounded_full()
                    .bg(accent())
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(white())
                    .child("Search")
                    .on_click(cx.listener(|this, _, window, cx| this.open_found(window, cx))),
            );
        v_flex()
            .relative()
            .size_full()
            .px_4()
            .pt_5()
            .child(div().absolute().top(px(6.)).right(px(6.)).child(close))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .flex_wrap()
                    .content_start()
                    .pl(px(6.))
                    .gap_x_1()
                    .gap_y_3()
                    .children(cells),
            )
            .child(search)
            .child(self.handle(cx))
    }

    fn handle(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("panel-handle")
            .flex()
            .flex_shrink_0()
            .w_full()
            .h(px(20.))
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(26.))
                    .h(px(3.))
                    .rounded_full()
                    .bg(white().opacity(0.9)),
            )
            .on_click(cx.listener(|this, _, window, _| this.close(window)))
    }
}

fn glass() -> Hsla {
    Hsla::from(rgb(0x1c1c1e)).opacity(0.94)
}

fn fade(opacity: f32) -> Hsla {
    Hsla::from(rgb(0x1c1c1e)).opacity(opacity)
}

fn accent() -> Hsla {
    rgb(0x0a7bff).into()
}

fn round_button(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded_full()
}

fn header_button(id: &'static str, icon: IconName) -> Stateful<Div> {
    round_button(id)
        .size(px(30.))
        .text_color(white().opacity(0.8))
        .hover(|style| style.bg(white().opacity(0.10)))
        .child(Icon::new(icon).size_4())
}

fn bubble(own: bool) -> Div {
    let fill = if own { accent() } else { white().opacity(0.08) };
    div()
        .max_w(px(220.))
        .px_3()
        .py_1p5()
        .rounded(px(16.))
        .bg(fill)
        .text_size(px(12.5))
        .line_height(px(17.))
        .text_color(white().opacity(0.95))
}

impl Render for QuickPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.view {
            View::Peek => self.render_peek(cx),
            View::Chat => self.render_chat(cx),
            View::People => self.render_people(cx),
        };
        let (from, to) = (self.grown_from, self.view.height());
        let peeking = self.view == View::Peek;
        let glass = div()
            .id("quick-panel")
            .track_focus(&self.focus_handle)
            .w_full()
            .rounded(RADIUS)
            .bg(glass())
            .border_1()
            .border_color(white().opacity(0.08))
            .overflow_hidden()
            .on_action(cx.listener(|this, _: &CancelCompose, window, _| this.close(window)))
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.hovered = *hovered;
                if !hovered {
                    this.hide_later(window, cx);
                } else if this.view == View::Peek {
                    this.open_chat(this.notice.room_id.clone(), window, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.view == View::Peek {
                    this.open_chat(this.notice.room_id.clone(), window, cx);
                } else {
                    this.mark_read();
                }
            }))
            .child(content)
            .with_animation(
                ("panel-grow", self.changes),
                Animation::new(GROW).with_easing(ease_out_quint()),
                move |this, delta| {
                    let opacity = if peeking { delta } else { 1. };
                    this.h(from + (to - from) * delta).opacity(opacity)
                },
            );
        div().size_full().child(glass)
    }
}
