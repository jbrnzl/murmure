mod auth;
mod session;
mod sync;

use std::sync::Arc;

use anyhow::{Context as _, Result};
use gpui_kit::SharedString;
use matrix_sdk::ruma::RoomId;
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::{Client, SessionChange};
use matrix_sdk_ui::sync_service::SyncService;
use matrix_sdk_ui::timeline::{RoomExt as _, Timeline};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

use crate::model::{Account, Room, Row};

const OLDER_BATCH: u16 = 40;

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
    Send(String),
    LoadOlder,
    Logout,
    SessionExpired,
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
    Rooms(Vec<Room>),
    Timeline {
        room_id: SharedString,
        rows: Vec<Row>,
    },
    Error(String),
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
    tasks: Vec<JoinHandle<()>>,
    timeline_task: Option<JoinHandle<()>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        for task in self.tasks.drain(..).chain(self.timeline_task.take()) {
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

    match session::restore().await {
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
                    && let Err(error) = open_room(session, room_id, &events).await
                {
                    let _ = events.send(Event::Error(format!("{error:#}")));
                }
            }
            Command::Send(body) => {
                if let Some(timeline) = session.as_ref().and_then(|s| s.timeline.clone())
                    && let Err(error) = timeline
                        .send(RoomMessageEventContent::text_plain(body).into())
                        .await
                {
                    let _ = events.send(Event::Error(format!("Could not send: {error}")));
                }
            }
            Command::LoadOlder => {
                if let Some(timeline) = session.as_ref().and_then(|s| s.timeline.clone()) {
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
        }
    }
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
        homeserver: client
            .homeserver()
            .host_str()
            .unwrap_or_default()
            .to_owned()
            .into(),
    };
    let _ = events.send(Event::SignedIn(account.clone()));

    let sync_service = Arc::new(SyncService::builder(client.clone()).build().await?);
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

    Ok(Session {
        client,
        sync_service,
        timeline: None,
        tasks: vec![rooms, profile, session_changes],
        timeline_task: None,
    })
}

async fn open_room(
    session: &mut Session,
    room_id: SharedString,
    events: &UnboundedSender<Event>,
) -> Result<()> {
    if let Some(task) = session.timeline_task.take() {
        task.abort();
    }
    session.timeline = None;

    let id = RoomId::parse(room_id.as_ref())?;
    let room = session
        .client
        .get_room(&id)
        .context("this room is not known yet")?;
    session
        .sync_service
        .room_list_service()
        .set_room_subscriptions(&[&id])
        .await;

    let timeline = Arc::new(room.timeline().await?);
    session.timeline = Some(timeline.clone());
    session.timeline_task = Some(tokio::spawn(sync::watch_timeline(
        timeline.clone(),
        room_id,
        events.clone(),
    )));

    tokio::spawn(async move {
        let _ = timeline.mark_as_read(ReceiptType::Read).await;
    });
    Ok(())
}
