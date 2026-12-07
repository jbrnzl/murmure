mod auth;
mod html;
mod invites;
mod media;
mod notifications;
mod outgoing;
mod presence;
mod reading;
mod session;
mod sync;
mod verification;

pub use html::is_user_link;
pub use matrix_sdk_ui::timeline::TimelineEventItemId as MessageId;
pub use media::{MediaKind, MediaRequest, Upload};
pub use outgoing::{Mention, Outgoing};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use gpui_kit::SharedString;
use matrix_sdk::notification_settings::RoomNotificationMode;
use matrix_sdk::room::edit::EditedContent;
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType;
use matrix_sdk::ruma::{OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, Room as SdkRoom, RoomMemberships, SessionChange};
use matrix_sdk_ui::sync_service::SyncService;
use matrix_sdk_ui::timeline::{RoomExt as _, Timeline, TimelineFocus};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::flavor;
use crate::model::{Account, Invitation, Member, Presence, Room, Row, Space, Trust, Verifying};

pub use verification::Answer;

const OLDER_BATCH: u16 = 40;
const THREAD_BATCH: u16 = 100;
const PANEL_BATCH: u16 = 20;

pub enum Command {
    LoginPassword {
        homeserver: String,
        username: String,
        password: String,
    },
    LoginBrowser {
        homeserver: String,
    },
    CancelLogin,
    OpenRoom(SharedString),
    OpenThread(MessageId),
    CloseThread,
    OpenPanel(SharedString),
    ClosePanel,
    PanelSend(Outgoing),
    Send(Outgoing),
    Reply {
        to: MessageId,
        body: Outgoing,
    },
    Edit {
        id: MessageId,
        body: Outgoing,
    },
    ToggleReaction {
        id: MessageId,
        key: SharedString,
    },
    Redact(MessageId),
    Upload(Upload),
    LoadOlder,
    LoadMembers,
    WatchPresence(Vec<SharedString>),
    StartChat(String),
    SetFavourite {
        room_id: SharedString,
        favourite: bool,
    },
    SetMuted {
        room_id: SharedString,
        muted: bool,
    },
    LeaveRoom(SharedString),
    Recover(String),
    Verify,
    IncomingVerification(String),
    VerificationAnswer(Answer),
    Logout,
    SessionExpired,
    FetchMedia(MediaRequest),
    AnswerInvite {
        room_id: SharedString,
        accept: bool,
    },
    MarkRead(SharedString),
    SaveMedia {
        media: MediaRequest,
        path: PathBuf,
    },
    Typing(bool),
    ShareReceipts(bool),
}

pub enum Event {
    SignedOut {
        error: Option<String>,
    },
    SigningIn {
        browser: bool,
    },
    OpenUrl(String),
    SignedIn(Account),
    Rooms {
        rooms: Vec<Room>,
        spaces: Vec<Space>,
    },
    Presence(HashMap<SharedString, Presence>),
    Timeline {
        room_id: SharedString,
        rows: Vec<Row>,
    },
    Panel {
        room_id: SharedString,
        rows: Vec<Row>,
    },
    Thread {
        root: SharedString,
        rows: Vec<Row>,
    },
    Members {
        room_id: SharedString,
        members: Vec<Member>,
    },
    ChatStarted(SharedString),
    RoomLeft(SharedString),
    Trust(Trust),
    Verifying(Verifying),
    Error(String),
    Media {
        uri: SharedString,
        kind: MediaKind,
        bytes: Option<Vec<u8>>,
    },
    Invitations(Vec<Invitation>),
    InviteFailed(SharedString),
    Notification {
        room_id: SharedString,
        title: String,
        body: String,
    },
    Saved,
    Muted {
        room_id: SharedString,
        muted: bool,
    },
    Typing {
        room_id: SharedString,
        names: Vec<SharedString>,
    },
}

#[derive(Clone)]
pub struct Matrix {
    commands: UnboundedSender<Command>,
}

impl Matrix {
    /// Runs the Matrix client on its own tokio runtime; the UI talks to it through channels.
    pub fn start() -> (Self, UnboundedReceiver<Event>) {
        let (commands, command_rx) = unbounded_channel();
        let (events, event_rx) = unbounded_channel();
        let backend_commands = commands.clone();
        std::thread::Builder::new()
            .name("matrix".into())
            .spawn(move || {
                tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .expect("failed to start the tokio runtime")
                    .block_on(run(command_rx, backend_commands, events));
            })
            .expect("failed to start the matrix thread");
        (Self { commands }, event_rx)
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

struct Session {
    client: Client,
    sync_service: Arc<SyncService>,
    timeline: Option<Arc<Timeline>>,
    thread: Option<Arc<Timeline>>,
    verification: Option<verification::Flow>,
    tasks: Vec<JoinHandle<()>>,
    panel: Option<Arc<Timeline>>,
    timeline_task: Option<JoinHandle<()>>,
    thread_task: Option<JoinHandle<()>>,
    panel_task: Option<JoinHandle<()>>,
    typing: UnboundedSender<(SdkRoom, bool)>,
    watched: watch::Sender<Vec<OwnedUserId>>,
}

impl Session {
    /// Where messages are sent and acted on: the open thread, else the conversation.
    fn active(&self) -> Option<Arc<Timeline>> {
        self.thread.clone().or_else(|| self.timeline.clone())
    }

    fn close_thread(&mut self) {
        if let Some(task) = self.thread_task.take() {
            task.abort();
        }
        self.thread = None;
    }

    fn close_timeline(&mut self) {
        self.close_thread();
        if let Some(task) = self.timeline_task.take() {
            task.abort();
        }
        self.timeline = None;
    }

    fn close_panel(&mut self) {
        if let Some(task) = self.panel_task.take() {
            task.abort();
        }
        self.panel = None;
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let open = self
            .timeline_task
            .take()
            .into_iter()
            .chain(self.thread_task.take())
            .chain(self.panel_task.take());
        for task in self.tasks.drain(..).chain(open) {
            task.abort();
        }
    }
}

async fn run(
    mut commands: UnboundedReceiver<Command>,
    command_tx: UnboundedSender<Command>,
    events: UnboundedSender<Event>,
) {
    let mut session = None;
    let mut receipt = ReceiptType::Read;

    match initial_client().await {
        Ok(Some(client)) => session = start_session(client, &command_tx, &events).await,
        Ok(None) => signed_out(&events, None),
        Err(error) => signed_out(&events, Some(format!("{error:#}"))),
    }

    while let Some(command) = commands.recv().await {
        match command {
            Command::LoginPassword {
                homeserver,
                username,
                password,
            } => {
                let _ = events.send(Event::SigningIn { browser: false });
                match auth::login_password(&homeserver, &username, &password).await {
                    Ok(client) => session = start_session(client, &command_tx, &events).await,
                    Err(error) => signed_out(&events, Some(format!("{error:#}"))),
                }
            }
            Command::LoginBrowser { homeserver } => {
                let _ = events.send(Event::SigningIn { browser: true });
                let login = auth::login_browser(&homeserver, &events);
                tokio::pin!(login);
                let outcome = loop {
                    tokio::select! {
                        outcome = &mut login => break Some(outcome),
                        command = commands.recv() => {
                            if matches!(command, Some(Command::CancelLogin) | None) {
                                break None;
                            }
                        }
                    }
                };
                match outcome {
                    Some(Ok(client)) => session = start_session(client, &command_tx, &events).await,
                    Some(Err(error)) => signed_out(&events, Some(format!("{error:#}"))),
                    None => signed_out(&events, None),
                }
            }
            Command::CancelLogin => {}
            Command::OpenRoom(room_id) => {
                if let Some(session) = &mut session
                    && let Err(error) = open_room(session, room_id, receipt.clone(), &events).await
                {
                    let _ = events.send(Event::Error(format!("{error:#}")));
                }
            }
            Command::OpenThread(id) => {
                if let Some(session) = &mut session
                    && let Err(error) = open_thread(session, id, receipt.clone(), &events).await
                {
                    let _ = events.send(Event::Error(format!(
                        "Could not open the thread: {error:#}"
                    )));
                }
            }
            Command::CloseThread => {
                if let Some(session) = &mut session {
                    session.close_thread();
                }
            }
            Command::OpenPanel(room_id) => {
                if let Some(session) = &mut session
                    && let Err(error) = open_panel(session, room_id, &events).await
                {
                    let _ = events.send(Event::Error(format!("{error:#}")));
                }
            }
            Command::ClosePanel => {
                if let Some(session) = &mut session {
                    session.close_panel();
                }
            }
            Command::PanelSend(body) => {
                if let Some(timeline) = session.as_ref().and_then(|session| session.panel.clone())
                    && let Err(error) = timeline
                        .send(body.into_content().with_relation(None).into())
                        .await
                {
                    let _ = events.send(Event::Error(format!("Could not send: {error}")));
                }
            }
            Command::Send(body) => {
                if let Some(timeline) = session.as_ref().and_then(Session::active)
                    && let Err(error) = timeline
                        .send(body.into_content().with_relation(None).into())
                        .await
                {
                    let _ = events.send(Event::Error(format!("Could not send: {error}")));
                }
            }
            Command::Reply { to, body } => {
                if let Some(timeline) = session.as_ref().and_then(Session::active) {
                    let content = body.into_content();
                    let sent = match to {
                        MessageId::EventId(event_id) => {
                            timeline.send_reply(content, event_id).await.map(drop)
                        }
                        MessageId::TransactionId(_) => timeline
                            .send(content.with_relation(None).into())
                            .await
                            .map(drop),
                    };
                    if let Err(error) = sent {
                        let _ = events.send(Event::Error(format!("Could not send: {error}")));
                    }
                }
            }
            Command::Edit { id, body } => {
                if let Some(timeline) = session.as_ref().and_then(Session::active) {
                    let content = body.into_content();
                    if let Err(error) = timeline
                        .edit(&id, EditedContent::RoomMessage(content))
                        .await
                    {
                        let _ = events.send(Event::Error(format!("Could not edit: {error}")));
                    }
                }
            }
            Command::ToggleReaction { id, key } => {
                if let Some(timeline) = session.as_ref().and_then(Session::active) {
                    let events = events.clone();
                    tokio::spawn(async move {
                        if let Err(error) = timeline.toggle_reaction(&id, &key).await {
                            let _ = events.send(Event::Error(format!("Could not react: {error}")));
                        }
                    });
                }
            }
            Command::Redact(id) => {
                if let Some(timeline) = session.as_ref().and_then(Session::active) {
                    let events = events.clone();
                    tokio::spawn(async move {
                        if let Err(error) = timeline.redact(&id, None).await {
                            let _ = events.send(Event::Error(format!(
                                "Could not delete the message: {error}"
                            )));
                        }
                    });
                }
            }
            // Queued in line, so that the text typed with a file is sent after it.
            Command::Upload(upload) => {
                if let Some(timeline) = session.as_ref().and_then(Session::active)
                    && let Err(error) = media::send(&timeline, upload).await
                {
                    let _ = events.send(Event::Error(format!("Could not send the file: {error}")));
                }
            }
            Command::LoadMembers => {
                if let Some(timeline) = session.as_ref().and_then(|s| s.timeline.clone()) {
                    let events = events.clone();
                    tokio::spawn(async move {
                        let room = timeline.room();
                        let _ = events.send(match members(room).await {
                            Ok(members) => Event::Members {
                                room_id: room.room_id().to_string().into(),
                                members,
                            },
                            Err(error) => {
                                Event::Error(format!("Could not load members: {error:#}"))
                            }
                        });
                    });
                }
            }
            Command::WatchPresence(people) => {
                if let Some(session) = &session {
                    let people: Vec<_> = people
                        .iter()
                        .filter_map(|person| UserId::parse(person.as_ref()).ok())
                        .collect();
                    session.watched.send_if_modified(|watched| {
                        let changed = *watched != people;
                        *watched = people;
                        changed
                    });
                }
            }
            Command::StartChat(user_id) => {
                if let Some(session) = &session {
                    let (client, events) = (session.client.clone(), events.clone());
                    tokio::spawn(async move {
                        let _ = events.send(match start_chat(&client, &user_id).await {
                            Ok(room_id) => Event::ChatStarted(room_id),
                            Err(error) => {
                                Event::Error(format!("Could not start the conversation: {error:#}"))
                            }
                        });
                    });
                }
            }
            Command::SetFavourite { room_id, favourite } => {
                if let Some(session) = &session {
                    let (client, events) = (session.client.clone(), events.clone());
                    tokio::spawn(async move {
                        let done = async {
                            let room = known_room(&client, &room_id)?;
                            room.set_is_favourite(favourite, None).await?;
                            anyhow::Ok(())
                        };
                        if let Err(error) = done.await {
                            let _ = events.send(Event::Error(format!(
                                "Could not update favourites: {error:#}"
                            )));
                        }
                    });
                }
            }
            Command::SetMuted { room_id, muted } => {
                if let Some(session) = &session {
                    let (client, events) = (session.client.clone(), events.clone());
                    tokio::spawn(async move {
                        let done = async {
                            let room = known_room(&client, &room_id)?;
                            let settings = client.notification_settings().await;
                            if muted {
                                let mode = RoomNotificationMode::Mute;
                                settings
                                    .set_room_notification_mode(room.room_id(), mode)
                                    .await?;
                                room.update_cached_user_defined_notification_mode(mode);
                            } else {
                                settings
                                    .delete_user_defined_room_rules(room.room_id())
                                    .await?;
                                room.clear_user_defined_notification_mode();
                            }
                            anyhow::Ok(())
                        };
                        // The room list does not report a change of notification mode.
                        let _ = events.send(match done.await {
                            Ok(()) => Event::Muted { room_id, muted },
                            Err(error) => {
                                Event::Error(format!("Could not change notifications: {error:#}"))
                            }
                        });
                    });
                }
            }
            Command::LeaveRoom(room_id) => {
                if let Some(session) = &mut session {
                    let _ = events.send(match leave_room(session, &room_id).await {
                        Ok(()) => Event::RoomLeft(room_id),
                        Err(error) => {
                            Event::Error(format!("Could not leave the conversation: {error:#}"))
                        }
                    });
                }
            }
            Command::Recover(key) => {
                if let Some(session) = &session {
                    tokio::spawn(verification::recover(
                        session.client.clone(),
                        key,
                        events.clone(),
                    ));
                }
            }
            Command::Verify => {
                if let Some(session) = &mut session {
                    match verification::outgoing(&session.client, &events).await {
                        Ok(flow) => session.verification = Some(flow),
                        Err(error) => {
                            let _ = events.send(Event::Verifying(Verifying::Failed(
                                format!("{error:#}").into(),
                            )));
                        }
                    }
                }
            }
            Command::IncomingVerification(flow_id) => {
                if let Some(session) = &mut session
                    && session
                        .verification
                        .as_ref()
                        .is_none_or(verification::Flow::is_finished)
                    && let Ok(flow) =
                        verification::incoming(&session.client, &flow_id, &events).await
                {
                    session.verification = Some(flow);
                }
            }
            Command::VerificationAnswer(answer) => {
                if let Some(flow) = session.as_ref().and_then(|s| s.verification.as_ref()) {
                    flow.answer(answer);
                }
            }
            Command::LoadOlder => {
                if let Some(timeline) = session.as_ref().and_then(Session::active) {
                    let events = events.clone();
                    tokio::spawn(async move {
                        if let Err(error) = timeline.paginate_backwards(OLDER_BATCH).await {
                            let _ = events.send(Event::Error(format!(
                                "Could not load earlier messages: {error}"
                            )));
                        }
                    });
                }
            }
            Command::Logout => {
                if let Some(session) = session.take() {
                    session.sync_service.stop().await;
                    let _ = session.client.logout().await;
                }
                let error = session::clear().err().map(|error| format!("{error:#}"));
                signed_out(&events, error);
            }
            Command::SessionExpired => {
                session = None;
                let _ = session::clear();
                signed_out(
                    &events,
                    Some("Your session has expired. Sign in again.".to_owned()),
                );
            }
            Command::FetchMedia(request) => {
                if let Some(session) = &session {
                    tokio::spawn(media::fetch(
                        session.client.clone(),
                        request,
                        events.clone(),
                    ));
                }
            }
            Command::AnswerInvite { room_id, accept } => {
                if let Some(session) = &session {
                    tokio::spawn(invites::answer(
                        session.client.clone(),
                        room_id,
                        accept,
                        events.clone(),
                    ));
                }
            }
            Command::MarkRead(room_id) => {
                if let Some(session) = &session
                    && let Ok(room) = known_room(&session.client, &room_id)
                {
                    let open = session
                        .timeline
                        .clone()
                        .filter(|timeline| timeline.room().room_id() == room.room_id());
                    let (events, receipt) = (events.clone(), receipt.clone());
                    tokio::spawn(async move {
                        // The open conversation is marked as it is read: a failure needs no toast.
                        let quiet = open.is_some();
                        if let Err(error) = notifications::mark_read(room, open, receipt).await
                            && !quiet
                        {
                            let _ = events
                                .send(Event::Error(format!("Could not mark as read: {error:#}")));
                        }
                    });
                }
            }
            Command::SaveMedia { media, path } => {
                if let Some(session) = &session {
                    tokio::spawn(media::save(
                        session.client.clone(),
                        media.source,
                        path,
                        events.clone(),
                    ));
                }
            }
            Command::Typing(typing) => {
                if let Some(session) = &session
                    && let Some(timeline) = &session.timeline
                {
                    let _ = session.typing.send((timeline.room().clone(), typing));
                }
            }
            Command::ShareReceipts(shared) => {
                receipt = if shared {
                    ReceiptType::Read
                } else {
                    ReceiptType::ReadPrivate
                };
            }
        }
    }
}

async fn initial_client() -> Result<Option<Client>> {
    // Lets scripts/dev-app.sh sign a test account in without going through the form.
    if !flavor::PROD
        && let (Ok(user), Ok(password)) = (
            std::env::var("MURMURE_DEV_LOGIN"),
            std::env::var("MURMURE_DEV_PASSWORD"),
        )
    {
        let client = auth::login_password(flavor::DEFAULT_HOMESERVER, &user, &password).await?;
        return Ok(Some(client));
    }
    session::restore().await
}

fn signed_out(events: &UnboundedSender<Event>, error: Option<String>) {
    let _ = events.send(Event::SignedOut { error });
}

async fn start_session(
    client: Client,
    commands: &UnboundedSender<Command>,
    events: &UnboundedSender<Event>,
) -> Option<Session> {
    match try_start_session(client, commands, events).await {
        Ok(session) => Some(session),
        Err(error) => {
            signed_out(events, Some(format!("{error:#}")));
            None
        }
    }
}

async fn try_start_session(
    client: Client,
    commands: &UnboundedSender<Command>,
    events: &UnboundedSender<Event>,
) -> Result<Session> {
    let user_id = client.user_id().context("the session has no user")?;
    let mut account = Account {
        user_id: user_id.to_string().into(),
        display_name: user_id.localpart().to_owned().into(),
        avatar: None,
    };
    let _ = events.send(Event::SignedIn(account.clone()));

    let sync_service = Arc::new(SyncService::builder(client.clone()).build().await?);
    notifications::watch(&client, events.clone()).await;
    sync_service.start().await;

    let rooms = tokio::spawn(sync::watch_rooms(
        sync_service.room_list_service(),
        events.clone(),
    ));

    let profile = tokio::spawn({
        let (client, events) = (client.clone(), events.clone());
        async move {
            if let Ok(Some(name)) = client.account().get_display_name().await {
                account.display_name = name.into();
                let _ = events.send(Event::SignedIn(account.clone()));
            }
            if let Ok(Some(url)) = client.account().get_avatar_url().await {
                account.avatar = Some(url.to_string().into());
                let _ = events.send(Event::SignedIn(account));
            }
        }
    });

    let session_changes = tokio::spawn({
        let (client, commands) = (client.clone(), commands.clone());
        let mut changes = client.subscribe_to_session_changes();
        async move {
            while let Ok(change) = changes.recv().await {
                match change {
                    SessionChange::TokensRefreshed => {
                        let _ = session::save(&client);
                    }
                    SessionChange::UnknownToken(_) => {
                        let _ = commands.send(Command::SessionExpired);
                    }
                }
            }
        }
    });

    let trust = tokio::spawn(verification::watch_trust(client.clone(), events.clone()));
    let (watched, watching) = watch::channel(Vec::new());
    let presence = tokio::spawn(presence::watch(client.clone(), watching, events.clone()));
    let announcing = tokio::spawn(presence::announce(client.clone()));
    verification::watch_requests(&client, commands.clone());

    let (typing, notices) = unbounded_channel();
    let typing_notices = tokio::spawn(reading::send_typing(notices));

    Ok(Session {
        client,
        sync_service,
        timeline: None,
        thread: None,
        verification: None,
        tasks: vec![
            rooms,
            profile,
            session_changes,
            trust,
            presence,
            announcing,
            typing_notices,
        ],
        panel: None,
        timeline_task: None,
        thread_task: None,
        panel_task: None,
        typing,
        watched,
    })
}

async fn open_room(
    session: &mut Session,
    room_id: SharedString,
    receipt: ReceiptType,
    events: &UnboundedSender<Event>,
) -> Result<()> {
    session.close_timeline();

    let room = known_room(&session.client, &room_id)?;
    session
        .sync_service
        .room_list_service()
        .set_room_subscriptions(&[room.room_id()])
        .await;

    let focus = TimelineFocus::Live {
        hide_threaded_events: true,
    };
    let timeline = Arc::new(room.timeline_builder().with_focus(focus).build().await?);
    session.timeline = Some(timeline.clone());
    let unread = reading::Unread::capture(&timeline).await;
    let typing = reading::watch_typing(room, room_id.clone(), events.clone());
    let rows = sync::watch_timeline(timeline.clone(), unread, events.clone(), {
        let room_id = room_id.clone();
        move |rows| Event::Timeline {
            room_id: room_id.clone(),
            rows,
        }
    });
    session.timeline_task = Some(tokio::spawn(async move {
        tokio::join!(rows, typing);
    }));

    tokio::spawn(async move {
        let _ = timeline.mark_as_read(receipt).await;
    });
    Ok(())
}

async fn open_panel(
    session: &mut Session,
    room_id: SharedString,
    events: &UnboundedSender<Event>,
) -> Result<()> {
    session.close_panel();
    let room = known_room(&session.client, &room_id)?;
    let focus = TimelineFocus::Live {
        hide_threaded_events: true,
    };
    let timeline = Arc::new(room.timeline_builder().with_focus(focus).build().await?);
    session.panel = Some(timeline.clone());
    let unread = reading::Unread::capture(&timeline).await;
    let rows = sync::watch_timeline(timeline.clone(), unread, events.clone(), move |rows| {
        Event::Panel {
            room_id: room_id.clone(),
            rows,
        }
    });
    // A conversation that was never opened holds only its last few messages.
    let earlier = async move {
        let _ = timeline.paginate_backwards(PANEL_BATCH).await;
    };
    session.panel_task = Some(tokio::spawn(async move {
        tokio::join!(rows, earlier);
    }));
    Ok(())
}

async fn open_thread(
    session: &mut Session,
    id: MessageId,
    receipt: ReceiptType,
    events: &UnboundedSender<Event>,
) -> Result<()> {
    session.close_thread();
    let MessageId::EventId(thread_id) = id else {
        anyhow::bail!("this message is not sent yet");
    };
    let room = session
        .timeline
        .as_ref()
        .context("no conversation is open")?
        .room()
        .clone();
    let root = SharedString::from(thread_id.to_string());
    let focus = TimelineFocus::Thread { thread_id };
    let timeline = Arc::new(room.timeline_builder().with_focus(focus).build().await?);
    session.thread = Some(timeline.clone());
    let unread = reading::Unread::capture(&timeline).await;
    let rows = sync::watch_timeline(timeline.clone(), unread, events.clone(), move |rows| {
        Event::Thread {
            root: root.clone(),
            rows,
        }
    });
    // A thread timeline never says where it starts, so it is loaded whole.
    let load = async move {
        while let Ok(false) = timeline.paginate_backwards(THREAD_BATCH).await {}
        let _ = timeline.mark_as_read(receipt).await;
    };
    session.thread_task = Some(tokio::spawn(async move {
        tokio::join!(rows, load);
    }));
    Ok(())
}

fn known_room(client: &Client, room_id: &str) -> Result<SdkRoom> {
    client
        .get_room(&RoomId::parse(room_id)?)
        .context("this room is not known yet")
}

async fn leave_room(session: &mut Session, room_id: &str) -> Result<()> {
    let room = known_room(&session.client, room_id)?;
    room.leave().await?;
    let open = session
        .timeline
        .as_ref()
        .map(|timeline| timeline.room().room_id());
    if open == Some(room.room_id()) {
        session.close_timeline();
    }
    let floating = session.panel.as_ref().map(|panel| panel.room().room_id());
    if floating == Some(room.room_id()) {
        session.close_panel();
    }
    Ok(())
}

async fn members(room: &SdkRoom) -> Result<Vec<Member>> {
    let mut members: Vec<_> = room
        .members(RoomMemberships::JOIN)
        .await?
        .iter()
        .map(|member| Member {
            name: member.name().to_owned().into(),
            user_id: member.user_id().to_string().into(),
            avatar: member.avatar_url().map(|url| url.to_string().into()),
        })
        .collect();
    members.sort_by_cached_key(|member| member.name.to_lowercase());
    Ok(members)
}

async fn start_chat(client: &Client, user_id: &str) -> Result<SharedString> {
    let user_id = UserId::parse(user_id).context("enter a Matrix ID like @name:server")?;
    anyhow::ensure!(
        client.user_id() != Some(&*user_id),
        "that is your own Matrix ID"
    );
    let room = match client.get_dm_room(&user_id) {
        Some(room) => room,
        None => client.create_dm(&user_id).await?,
    };
    Ok(room.room_id().to_string().into())
}
