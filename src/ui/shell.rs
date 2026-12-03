use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::component::{InteractiveElementExt as _, WindowExt as _};
use gpui_kit::{
    Context, Div, Entity, Focusable as _, ListOffset, MouseButton, MouseMoveEvent,
    PathPromptOptions, SharedString, Stateful, Subscription, Task, Window, WindowControlArea, div,
    prelude::*, px,
};

use crate::flavor;
use crate::matrix::{Command, Event, Matrix};
use crate::model::{Account, Member, Room, Row};
use crate::theme::{self, HEADER_HEIGHT, Palette};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Phase {
    Starting,
    SignedOut,
    SigningIn { browser: bool },
    Ready,
}

pub struct AppShell {
    pub(super) matrix: Matrix,
    pub(super) phase: Phase,
    pub(super) login_error: Option<SharedString>,
    pub(super) account: Option<Account>,
    pub(super) rooms: Vec<Room>,
    pub(super) selected: Option<SharedString>,
    pub(super) rows: Rc<Vec<Row>>,
    pub(super) loading_older: bool,
    timeline_loaded: bool,
    pub(super) filtering: bool,
    pub(super) filter: Entity<InputState>,
    new_chat: Entity<InputState>,
    pub(super) info_open: bool,
    pub(super) members: Vec<Member>,
    pub(super) homeserver: Entity<InputState>,
    pub(super) username: Entity<InputState>,
    pub(super) password: Entity<InputState>,
    pub(super) composer: Entity<TextareaState>,
    pub(super) scroller: Entity<MessageScrollerState>,
    drag_armed: bool,
    _subscriptions: Vec<Subscription>,
    _events: Task<()>,
}

impl AppShell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        theme::sync(window, cx);

        let homeserver = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(flavor::DEFAULT_HOMESERVER)
                .default_value(flavor::DEFAULT_HOMESERVER)
        });
        let username = cx.new(|cx| InputState::new(window, cx).placeholder("Username"));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Password")
                .masked(true)
        });
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder("Write a message…")
        });
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter conversations"));
        let new_chat = cx.new(|cx| InputState::new(window, cx).placeholder("@name:server"));

        let submit_login = |this: &mut Self,
                            _: &_,
                            event: &InputEvent,
                            window: &mut Window,
                            cx: &mut Context<Self>| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.sign_in(window, cx);
            }
        };
        let subscriptions = vec![
            cx.subscribe_in(&username, window, submit_login),
            cx.subscribe_in(&password, window, submit_login),
            cx.subscribe_in(
                &composer,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { shift: false, .. } => this.send(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.observe(&scroller, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |_, window, cx| theme::sync(window, cx)),
        ];

        let (matrix, mut events) = Matrix::start();
        let pump = cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = events.recv().await {
                let handled =
                    this.update_in(cx, |this, window, cx| this.handle_event(event, window, cx));
                if handled.is_err() {
                    break;
                }
            }
        });

        Self {
            matrix,
            phase: Phase::Starting,
            login_error: None,
            account: None,
            rooms: Vec::new(),
            selected: None,
            rows: Rc::new(Vec::new()),
            loading_older: false,
            timeline_loaded: false,
            filtering: false,
            filter,
            new_chat,
            info_open: false,
            members: Vec::new(),
            homeserver,
            username,
            password,
            composer,
            scroller,
            drag_armed: false,
            _subscriptions: subscriptions,
            _events: pump,
        }
    }

    fn handle_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::SignedOut { error } => {
                self.phase = Phase::SignedOut;
                self.login_error = error.map(Into::into);
                self.account = None;
                self.rooms.clear();
                self.close_timeline(cx);
            }
            Event::SigningIn { browser } => {
                self.phase = Phase::SigningIn { browser };
                self.login_error = None;
            }
            Event::OpenUrl(url) => cx.open_url(&url),
            Event::SignedIn(account) => {
                self.phase = Phase::Ready;
                self.account = Some(account);
                self.password
                    .update(cx, |state, cx| state.set_value("", window, cx));
            }
            Event::Rooms(rooms) => self.rooms = rooms,
            Event::Timeline { room_id, rows } => {
                if self.selected.as_ref() == Some(&room_id) {
                    self.apply_rows(rows, cx);
                }
            }
            Event::Members { room_id, members } => {
                if self.selected.as_ref() == Some(&room_id) {
                    self.members = members;
                }
            }
            Event::ChatStarted(room_id) => self.select_room(room_id, cx),
            Event::Error(message) => {
                self.loading_older = false;
                window.push_notification(message, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn room(&self) -> Option<&Room> {
        let selected = self.selected.as_ref()?;
        self.rooms.iter().find(|room| &room.id == selected)
    }

    pub(super) fn sign_in(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let homeserver = self.homeserver.read(cx).value().trim().to_string();
        let username = self.username.read(cx).value().trim().to_string();
        let password = self.password.read(cx).value().to_string();
        if homeserver.is_empty() || username.is_empty() || password.is_empty() {
            self.login_error = Some("Enter your homeserver, username and password.".into());
            cx.notify();
            return;
        }
        self.matrix.send(Command::LoginPassword {
            homeserver,
            username,
            password,
        });
    }

    pub(super) fn sign_in_with_browser(&mut self, cx: &mut Context<Self>) {
        let homeserver = self.homeserver.read(cx).value().trim().to_string();
        if homeserver.is_empty() {
            self.login_error = Some("Enter your homeserver first.".into());
            cx.notify();
            return;
        }
        self.matrix.send(Command::LoginBrowser { homeserver });
    }

    pub(super) fn select_room(&mut self, room_id: SharedString, cx: &mut Context<Self>) {
        if self.selected.as_ref() == Some(&room_id) {
            return;
        }
        self.close_timeline(cx);
        self.selected = Some(room_id.clone());
        self.matrix.send(Command::OpenRoom(room_id));
        if self.info_open {
            self.matrix.send(Command::LoadMembers);
        }
        cx.notify();
    }

    pub(super) fn toggle_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filtering = !self.filtering;
        if self.filtering {
            self.filter.focus_handle(cx).focus(window, cx);
        } else {
            self.filter
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        cx.notify();
    }

    pub(super) fn toggle_info(&mut self, cx: &mut Context<Self>) {
        self.info_open = !self.info_open;
        if self.info_open {
            self.matrix.send(Command::LoadMembers);
        }
        cx.notify();
    }

    pub(super) fn open_new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_chat
            .update(cx, |state, cx| state.set_value("", window, cx));
        let input = self.new_chat.clone();
        let shell = cx.weak_entity();
        let surface = Palette::of(cx).surface;
        let focus_input = Cell::new(true);
        window.open_alert_dialog(cx, move |alert, window, cx| {
            if focus_input.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let shell = shell.clone();
            alert
                .bg(surface)
                .title("New conversation")
                .description("Enter the Matrix ID of the person you want to message.")
                .child(Input::new(&input))
                .confirm()
                .ok_text("Start")
                .on_ok(move |_, _, cx| {
                    shell
                        .update(cx, |this, cx| this.start_chat(cx))
                        .unwrap_or(true)
                })
        });
    }

    fn start_chat(&mut self, cx: &mut Context<Self>) -> bool {
        let user_id = self.new_chat.read(cx).value().trim().to_string();
        if user_id.is_empty() {
            return false;
        }
        self.matrix.send(Command::StartChat(user_id));
        true
    }

    pub(super) fn attach(&mut self, cx: &mut Context<Self>) {
        let Some(room_id) = self.selected.clone() else {
            return;
        };
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Send".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, _| {
                if this.selected.as_ref() == Some(&room_id) {
                    for path in paths {
                        this.matrix.send(Command::SendFile(path));
                    }
                }
            });
        })
        .detach();
    }

    fn close_timeline(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.rows = Rc::new(Vec::new());
        self.timeline_loaded = false;
        self.loading_older = false;
        self.members.clear();
        self.scroller.update(cx, |state, cx| state.reset(0, cx));
    }

    fn apply_rows(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.rows, Rc::new(rows));
        let new = &self.rows;
        self.loading_older = false;

        if !self.timeline_loaded {
            self.timeline_loaded = true;
            let count = new.len();
            self.scroller.update(cx, |state, cx| state.reset(count, cx));
            return;
        }

        let same = |(a, b): &(&Row, &Row)| a.key() == b.key();
        let prefix = old.iter().zip(new.iter()).take_while(same).count();
        let suffix = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(old.len().min(new.len()) - prefix)
            .take_while(same)
            .count();
        let removed = old.len() - prefix - suffix;
        let inserted = new.len() - prefix - suffix;
        let old_head = old.len() - suffix;
        let new_head = new.len() - suffix;
        let loaded_older = suffix > 0
            && new_head > old_head
            && old[..old_head]
                .iter()
                .all(|row| !matches!(row, Row::Message { .. }));

        self.scroller.update(cx, |state, cx| {
            let top = state.logical_scroll_top();
            if removed == 0 && inserted == 0 {
                state.remeasure(cx);
            } else if removed == 0 && prefix == old.len() {
                state.append(inserted, cx);
            } else if removed == 0 && suffix == old.len() {
                state.prepend(inserted, cx);
            } else {
                state.splice(prefix..prefix + removed, inserted, cx);
            }
            // Older messages land between the header rows and the first message on screen.
            if loaded_older && top.item_ix < old_head {
                state.scroll_to_offset(
                    ListOffset {
                        item_ix: top.item_ix + new_head - old_head,
                        offset_in_item: top.offset_in_item,
                    },
                    cx,
                );
            }
        });
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = self.composer.read(cx).value().trim().to_string();
        if body.is_empty() || self.selected.is_none() {
            return;
        }
        self.matrix.send(Command::Send(body));
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.scroller
            .update(cx, |state, cx| state.scroll_to_end(cx));
        cx.notify();
    }

    pub(super) fn load_older(&mut self, cx: &mut Context<Self>) {
        if !self.loading_older {
            self.loading_older = true;
            self.matrix.send(Command::LoadOlder);
            cx.notify();
        }
    }

    pub(super) fn drag_region(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(id)
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, _| this.drag_armed = !window.default_prevented()),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag_armed = false),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.drag_armed = false))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                let armed = std::mem::take(&mut this.drag_armed);
                if armed && event.pressed_button == Some(MouseButton::Left) {
                    window.start_window_move();
                }
            }))
            .on_double_click(|_, window, _| {
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else {
                    window.zoom_window();
                }
            })
    }
}

impl Render for AppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::of(cx);
        let root = div()
            .flex()
            .size_full()
            .bg(palette.wash)
            .text_color(palette.text)
            .text_size(px(13.));

        match self.phase {
            Phase::Starting => {
                root.child(self.drag_region("window-top", cx).w_full().h(HEADER_HEIGHT))
            }
            Phase::SignedOut | Phase::SigningIn { .. } => root.child(self.render_login(window, cx)),
            Phase::Ready => root
                .child(self.render_sidebar(window, cx))
                .child(self.render_conversation(window, cx)),
        }
    }
}
