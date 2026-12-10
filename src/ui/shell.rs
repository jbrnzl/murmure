use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::command::CommandState;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::component::{InteractiveElementExt as _, WindowExt as _};
use gpui_kit::{
    AnyWindowHandle, Bounds, ClipboardItem, Context, Div, DragMoveEvent, Entity, FocusHandle,
    KeyDownEvent, ListOffset, MouseButton, MouseMoveEvent, PathPromptOptions, Pixels, SharedString,
    Stateful, Subscription, Task, Window, WindowControlArea, actions, div, prelude::*, px,
};

use super::composer::{Draft, EmojiTarget, Suggest};
use super::conversation::SHOWN_MEMBERS;
use super::emoji::EmojiPicker;
use super::invitation::Invites;
use super::layer::LayerAction;
use super::media::Media;
use super::message::Compose;
use super::panel::QuickPanel;
use super::reaction::Reacting;
use super::reading::{Typing, unread_index};
use super::search::Search;
use super::sidebar::{Filter, ResizeSidebar};
use super::staged::Staged;
use super::thread::ThreadView;
use super::toast::Toast;
use super::verify::VerifyUi;
use super::video::Playback;
use super::viewer::Viewer;

use crate::flavor;
use crate::matrix::{Command, Event, Matrix};
use crate::model::{Account, Member, Presence, Room, Row, Space, Trust};
use crate::prefs::Prefs;
use crate::theme::{self, HEADER_HEIGHT, Palette, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH};

actions!(
    murmure,
    [
        ToggleLayer,
        NewConversation,
        ToggleSidebar,
        ToggleInfo,
        OpenSettings
    ]
);

const PREFS_SAVE_DELAY: Duration = Duration::from_millis(400);

#[derive(Clone, Copy)]
pub(super) enum RoomAction {
    SetFavourite(bool),
    SetMuted(bool),
    CopyLink,
    Leave,
    MarkRead,
}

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
    pub(super) presence: HashMap<SharedString, Presence>,
    pub(super) invites: Invites,
    pub(super) spaces: Vec<Space>,
    pub(super) active_space: Option<SharedString>,
    pub(super) filter: Filter,
    pub(super) filter_slots: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    pub(super) list_turn: usize,
    pub(super) stack_turned: Option<Instant>,
    pub(super) pile_left: Rc<Cell<Pixels>>,
    pub(super) header_hover: Option<usize>,
    pub(super) entered: Instant,
    pub(super) landed: Option<(Instant, usize)>,
    pub(super) selected: Option<SharedString>,
    pub(super) thread: Option<ThreadView>,
    pub(super) search: Option<Search>,
    pub(super) search_input: Entity<InputState>,
    pub(super) rows: Rc<Vec<Row>>,
    pub(super) loading_older: bool,
    pub(super) timeline_loaded: bool,
    pub(super) focus_handle: FocusHandle,
    pub(super) command: Entity<CommandState>,
    pub(super) layer_open: bool,
    pub(super) layer_actions: Vec<Vec<LayerAction>>,
    pub(super) settings_open: bool,
    pub(super) info_open: bool,
    pub(super) members: Vec<Member>,
    pub(super) media: Media,
    pub(super) homeserver: Entity<InputState>,
    pub(super) username: Entity<InputState>,
    pub(super) password: Entity<InputState>,
    pub(super) trust: Trust,
    pub(super) verify: Option<VerifyUi>,
    pub(super) recovery_key: Entity<InputState>,
    pub(super) composer: Entity<TextareaState>,
    pub(super) compose: Compose,
    pub(super) reacting: Option<Reacting>,
    pub(super) staged: Vec<Staged>,
    pub(super) viewer: Option<Viewer>,
    pub(super) video: Option<Playback>,
    pub(super) typing: Typing,
    pub(super) suggest: Option<Suggest>,
    pub(super) suggest_dismissed: Option<usize>,
    pub(super) drafts: HashMap<SharedString, Draft>,
    pub(super) arrived: Option<SharedString>,
    pub(super) notifications_off: bool,
    pub(super) emoji: Entity<EmojiPicker>,
    pub(super) emoji_target: Option<EmojiTarget>,
    pub(super) window: AnyWindowHandle,
    pub(super) scroller: Entity<MessageScrollerState>,
    pub(super) prefs: Prefs,
    pub(super) sidebar_toggled: bool,
    prefs_save: Option<Task<()>>,
    pub(super) toast: Option<Toast>,
    pub(super) toast_timer: Option<Task<()>>,
    drag_armed: bool,
    pub(super) notified: HashSet<SharedString>,
    pub(super) panel: Option<(AnyWindowHandle, Entity<QuickPanel>)>,
    _subscriptions: Vec<Subscription>,
    _events: Task<()>,
}

impl AppShell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs = Prefs::load();
        theme::sync(prefs.appearance, window, cx);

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
        let recovery_key = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Recovery key")
                .masked(true)
        });
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder("Write a message…")
        });
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        let command = cx.new(|cx| CommandState::new(window, cx));
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search in this conversation"));
        let emoji = cx.new(|cx| EmojiPicker::new(window, cx));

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
                &recovery_key,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.submit_key(window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &composer,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { shift: false, .. } => this.send(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.observe(&composer, |this, _, cx| {
                this.refresh_suggest(cx);
                cx.notify();
            }),
            cx.subscribe_in(&emoji, window, Self::emoji_picked),
            cx.subscribe_in(&search_input, window, Self::search_typed),
            cx.observe(&scroller, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |this, window, cx| {
                theme::sync(this.prefs.appearance, window, cx)
            }),
            cx.subscribe(&composer, |this, _, event, cx| {
                this.composer_typed(event, cx)
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.read_selected(window);
                this.window_left(window);
                // The answer can change in System Settings while the window is away.
                if this.notifications_off && window.is_window_active() {
                    this.check_notifications(cx);
                }
            }),
        ];
        Self::open_from_notifications(window, cx);

        let (matrix, mut events) = Matrix::start();
        matrix.send(Command::ShareReceipts(prefs.read_receipts));
        let media = Media::new(matrix.clone());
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
            presence: HashMap::new(),
            invites: Invites::default(),
            spaces: Vec::new(),
            active_space: None,
            filter: Filter::default(),
            filter_slots: Rc::default(),
            list_turn: 0,
            stack_turned: None,
            pile_left: Rc::default(),
            header_hover: None,
            entered: Instant::now(),
            landed: None,
            selected: None,
            thread: None,
            search: None,
            search_input,
            rows: Rc::new(Vec::new()),
            loading_older: false,
            timeline_loaded: false,
            focus_handle: cx.focus_handle(),
            command,
            layer_open: false,
            layer_actions: Vec::new(),
            settings_open: false,
            info_open: false,
            members: Vec::new(),
            media,
            homeserver,
            username,
            password,
            trust: Trust::default(),
            verify: None,
            recovery_key,
            composer,
            compose: Compose::Message,
            reacting: None,
            staged: Vec::new(),
            viewer: None,
            video: None,
            typing: Typing::default(),
            suggest: None,
            suggest_dismissed: None,
            drafts: HashMap::new(),
            arrived: None,
            notifications_off: false,
            emoji,
            emoji_target: None,
            window: window.window_handle(),
            scroller,
            prefs,
            sidebar_toggled: false,
            prefs_save: None,
            toast: None,
            toast_timer: None,
            drag_armed: false,
            notified: HashSet::new(),
            panel: None,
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
                self.layer_open = false;
                self.settings_open = false;
                self.trust = Trust::default();
                self.verify = None;
                self.rooms.clear();
                self.invites = Invites::default();
                self.spaces.clear();
                self.active_space = None;
                self.close_timeline(cx);
                self.discard_drafts(cx);
                self.media.clear(window, cx);
                self.clear_notifications(cx);
                if let Some((handle, _)) = self.panel.take() {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                }
            }
            Event::SigningIn { browser } => {
                self.phase = Phase::SigningIn { browser };
                self.login_error = None;
            }
            Event::OpenUrl(url) => cx.open_url(&url),
            Event::SignedIn(account) => {
                self.phase = Phase::Ready;
                self.account = Some(account);
                self.check_notifications(cx);
                self.focus_handle.focus(window, cx);
                self.password
                    .update(cx, |state, cx| state.set_value("", window, cx));
            }
            Event::Rooms { rooms, spaces } => {
                let previous = std::mem::replace(&mut self.rooms, rooms);
                self.mark_presence();
                self.spaces = spaces;
                if self.space().is_none() {
                    self.active_space = None;
                }
                self.unread_changed(&previous, window, cx);
                if let Some((_, panel)) = &self.panel {
                    let rooms = self.rooms.clone();
                    panel.update(cx, |panel, cx| panel.set_rooms(rooms, cx));
                }
            }
            Event::Presence(presence) => {
                self.presence = presence;
                self.mark_presence();
                if let Some((_, panel)) = &self.panel {
                    let rooms = self.rooms.clone();
                    panel.update(cx, |panel, cx| panel.set_rooms(rooms, cx));
                }
            }
            Event::Muted { room_id, muted } => {
                if let Some(room) = self.rooms.iter_mut().find(|room| room.id == room_id) {
                    room.muted = muted;
                }
                let rooms = self.rooms.clone();
                self.unread_changed(&rooms, window, cx);
            }
            Event::Timeline { room_id, rows } => {
                if self.selected.as_ref() != Some(&room_id) {
                } else if let Some(thread) = &mut self.thread {
                    thread.behind = Rc::new(rows);
                } else {
                    let rows = self.mark_arrivals(rows, window);
                    self.apply_rows(rows, cx);
                    self.search_rows_changed(cx);
                }
            }
            Event::Panel { room_id, rows } => {
                if let Some((_, panel)) = &self.panel {
                    panel.update(cx, |panel, cx| panel.set_rows(&room_id, rows, cx));
                }
            }
            Event::Thread { root, rows } => {
                if self
                    .thread
                    .as_ref()
                    .is_some_and(|thread| thread.root == root)
                {
                    self.apply_rows(rows, cx);
                    self.search_rows_changed(cx);
                }
            }
            Event::Members { room_id, members } => {
                if self.selected.as_ref() == Some(&room_id) {
                    self.members = members;
                    self.watch_members();
                }
            }
            Event::Typing { room_id, names } => {
                if self.selected.as_ref() == Some(&room_id) {
                    self.show_typing(&names);
                }
            }
            Event::ChatStarted(room_id) => self.select_room(room_id, cx),
            Event::RoomLeft(room_id) => {
                if self.selected.as_ref() == Some(&room_id) {
                    self.close_timeline(cx);
                }
                self.discard_draft(&room_id, cx);
            }
            Event::Invitations(invitations) => self.set_invitations(invitations, cx),
            Event::InviteFailed(room_id) => self.invite_failed(&room_id),
            Event::Trust(trust) => self.trust = trust,
            Event::Verifying(step) => self.show_verifying(step, window, cx),
            Event::Error(message) => {
                self.loading_older = false;
                self.stop_seeking();
                self.show_toast(message, true, cx);
            }
            Event::Media { uri, kind, bytes } => {
                self.media_loaded(uri, kind, bytes, window, cx);
                if let Some((_, panel)) = &self.panel {
                    panel.update(cx, |panel, cx| panel.refresh(cx));
                }
            }
            Event::Saved => self.show_toast("Saved", false, cx),
            Event::Notification {
                room_id,
                title,
                body,
            } => self.show_notification(room_id, title, body, window, cx),
        }
        cx.notify();
    }

    // Presence is asked for one person at a time, so only the members on show are followed.
    fn watch_members(&self) {
        let shown = if self.info_open { SHOWN_MEMBERS } else { 0 };
        let people = self.members.iter().take(shown);
        self.matrix.send(Command::WatchPresence(
            people.map(|member| member.user_id.clone()).collect(),
        ));
    }

    fn mark_presence(&mut self) {
        for room in &mut self.rooms {
            let peer = room.peer.as_ref();
            room.presence = peer.and_then(|peer| self.presence.get(peer).copied());
        }
    }

    pub(super) fn room(&self) -> Option<&Room> {
        let selected = self.selected.as_ref()?;
        self.rooms.iter().find(|room| &room.id == selected)
    }

    pub(super) fn space(&self) -> Option<&Space> {
        let active = self.active_space.as_ref()?;
        self.spaces.iter().find(|space| &space.id == active)
    }

    pub(super) fn in_space(&self, room: &Room) -> bool {
        self.space()
            .is_none_or(|space| space.rooms.contains(&room.id))
    }

    pub(super) fn select_space(&mut self, space: Option<SharedString>, cx: &mut Context<Self>) {
        if self.active_space != space {
            self.active_space = space;
            self.list_turn += 1;
            cx.notify();
        }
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
            self.close_thread(cx);
            return;
        }
        self.close_timeline(cx);
        self.dismiss_notification(&room_id, cx);
        self.selected = Some(room_id.clone());
        self.matrix.send(Command::OpenRoom(room_id));
        self.matrix.send(Command::LoadMembers);
        self.restore_draft(cx);
        cx.notify();
    }

    pub(super) fn toggle_info(&mut self, cx: &mut Context<Self>) {
        self.info_open = !self.info_open;
        if self.info_open {
            self.matrix.send(Command::LoadMembers);
        }
        self.watch_members();
        cx.notify();
    }

    fn toggle_info_action(&mut self, _: &ToggleInfo, _: &mut Window, cx: &mut Context<Self>) {
        if self.room().is_some() {
            self.toggle_info(cx);
        }
    }

    pub(super) fn sidebar_width(&self) -> Pixels {
        if self.prefs.sidebar_hidden {
            px(0.)
        } else {
            px(self.prefs.sidebar_width)
        }
    }

    pub(super) fn toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs.sidebar_hidden = !self.prefs.sidebar_hidden;
        self.sidebar_toggled = true;
        self.save_prefs(cx);
    }

    pub(super) fn resize_sidebar(&mut self, width: f32, cx: &mut Context<Self>) {
        self.prefs.sidebar_width = width.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
        self.save_prefs(cx);
    }

    pub(super) fn save_prefs(&mut self, cx: &mut Context<Self>) {
        let prefs = self.prefs;
        self.prefs_save = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(PREFS_SAVE_DELAY).await;
            prefs.save();
        }));
        cx.notify();
    }

    pub(super) fn run_room_action(
        &mut self,
        room_id: &SharedString,
        action: RoomAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            RoomAction::SetFavourite(favourite) => self.matrix.send(Command::SetFavourite {
                room_id: room_id.clone(),
                favourite,
            }),
            RoomAction::SetMuted(muted) => self.matrix.send(Command::SetMuted {
                room_id: room_id.clone(),
                muted,
            }),
            RoomAction::CopyLink => {
                let mut link = format!("https://matrix.to/#/{room_id}");
                let server = self
                    .account
                    .as_ref()
                    .and_then(|account| account.user_id.split_once(':'));
                if let Some((_, server)) = server {
                    link.push_str("?via=");
                    link.push_str(server);
                }
                cx.write_to_clipboard(ClipboardItem::new_string(link));
                self.show_toast("Link copied", false, cx);
            }
            RoomAction::Leave => self.confirm_leave(room_id, window, cx),
            RoomAction::MarkRead => self.matrix.send(Command::MarkRead(room_id.clone())),
        }
    }

    fn confirm_leave(
        &mut self,
        room_id: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(room) = self.rooms.iter().find(|room| &room.id == room_id) else {
            return;
        };
        let title = SharedString::from(format!("Leave {}?", room.name));
        let (matrix, room_id) = (self.matrix.clone(), room_id.clone());
        let surface = Palette::of(cx).surface;
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (matrix, room_id) = (matrix.clone(), room_id.clone());
            alert
                .bg(surface)
                .title(title.clone())
                .description("You may need a new invitation to come back.")
                .confirm()
                .ok_text("Leave")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, _| {
                    matrix.send(Command::LeaveRoom(room_id.clone()));
                    true
                })
        });
    }

    pub(super) fn confirm_sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let matrix = self.matrix.clone();
        let surface = Palette::of(cx).surface;
        window.open_alert_dialog(cx, move |alert, _, _| {
            let matrix = matrix.clone();
            alert
                .bg(surface)
                .title("Sign out of Murmure?")
                .description(
                    "This device's encryption keys are removed. Encrypted \
                     history that is not backed up will no longer be readable.",
                )
                .confirm()
                .ok_text("Sign out")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, _| {
                    matrix.send(Command::Logout);
                    true
                })
        });
    }

    pub(super) fn attach(&mut self, cx: &mut Context<Self>) {
        let Some(room_id) = self.selected.clone() else {
            return;
        };
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.selected.as_ref() == Some(&room_id) {
                    this.stage_paths(paths, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn close_timeline(&mut self, cx: &mut Context<Self>) {
        self.stash_draft(cx);
        self.selected = None;
        self.thread = None;
        self.search = None;
        self.rows = Rc::new(Vec::new());
        self.timeline_loaded = false;
        self.loading_older = false;
        self.arrived = None;
        self.members.clear();
        self.watch_members();
        self.close_typing();
        self.drop_compose(cx);
        self.close_viewer(cx);
        self.stop_video(cx);
        self.scroller.update(cx, |state, cx| state.reset(0, cx));
    }

    fn apply_rows(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.rows, Rc::new(rows));
        let new = &self.rows;
        self.loading_older = false;
        let unread = unread_index(&old, new);

        if !self.timeline_loaded {
            self.timeline_loaded = true;
            self.entered = Instant::now();
            let count = new.len();
            self.scroller.update(cx, |state, cx| {
                state.reset(count, cx);
                if let Some(index) = unread {
                    state.scroll_to_item(index, cx);
                }
            });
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
        if removed == 0 && inserted > 0 && prefix == old.len() {
            self.landed = Some((Instant::now(), prefix));
        }
        let loaded_older = suffix > 0
            && new_head > old_head
            && old[..old_head]
                .iter()
                .all(|row| row.messages().next().is_none());

        self.scroller.update(cx, |state, cx| {
            let top = state.logical_scroll_top();
            let at_end = state.is_following_tail();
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
            // The divider can come after the first rows, when the read message loads late.
            if let Some(index) = unread.filter(|_| at_end) {
                state.scroll_to_item(index, cx);
            }
        });
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_none() {
            return;
        }
        let body = self.outgoing(cx);
        let uploads = self.take_uploads(cx);
        if body.body.is_empty() && uploads.is_empty() {
            return;
        }
        self.arrived = None;
        for upload in uploads {
            self.matrix.send(Command::Upload(upload));
        }
        let command = (!body.body.is_empty()).then(|| self.take_compose(body));
        if !matches!(command, Some(Command::Edit { .. })) {
            self.scroller
                .update(cx, |state, cx| state.scroll_to_end(cx));
        }
        if let Some(command) = command {
            self.matrix.send(command);
            self.matrix.send(Command::Typing(false));
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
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
            .relative()
            .flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::cancel_compose_action))
            .on_action(cx.listener(Self::toggle_layer))
            .on_action(cx.listener(Self::new_conversation))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_info_action))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::find_in_conversation))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key != "escape" {
                    return;
                }
                if this.viewer.is_some() {
                    this.dismiss_viewer(window, cx);
                } else if this.verify.is_some() {
                    this.close_verify(window, cx);
                } else if this.settings_open {
                    this.close_settings(window, cx);
                }
            }))
            .bg(palette.wash)
            .text_color(palette.text)
            .text_size(px(13.));

        match self.phase {
            Phase::Starting => {
                root.child(self.drag_region("window-top", cx).w_full().h(HEADER_HEIGHT))
            }
            Phase::SignedOut | Phase::SigningIn { .. } => root.child(self.render_login(window, cx)),
            Phase::Ready => root
                .on_drag_move(
                    cx.listener(|this, event: &DragMoveEvent<ResizeSidebar>, _, cx| {
                        this.resize_sidebar(event.event.position.x.into(), cx);
                    }),
                )
                .when(!self.prefs.sidebar_hidden, |this| {
                    this.child(self.render_sidebar(window, cx))
                })
                .child(self.render_conversation(window, cx))
                .when(!self.prefs.sidebar_hidden, |this| {
                    this.child(self.render_sidebar_handle(cx))
                })
                .child(self.render_sidebar_toggle(&palette, cx))
                .children(self.render_picker_backdrop(cx))
                .when_some(self.viewer.as_ref(), |this, viewer| {
                    this.child(self.render_viewer(viewer, window, cx))
                })
                .when_some(self.toast.clone(), |this, toast| {
                    this.child(self.render_toast(&toast, &palette, cx))
                })
                .when(self.settings_open, |this| {
                    this.child(self.render_settings(window, cx))
                })
                .when_some(self.verify.clone(), |this, state| {
                    this.child(self.render_verify(&state, cx))
                })
                .when(self.layer_open, |this| {
                    this.child(self.render_layer(window, cx))
                }),
        }
    }
}
