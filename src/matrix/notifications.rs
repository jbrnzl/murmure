use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use matrix_sdk::deserialized_responses::{RawAnySyncOrStrippedTimelineEvent, TimelineEvent};
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType;
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::room::message::sanitize::remove_plain_reply_fallback;
use matrix_sdk::ruma::events::room::message::{MessageType, Relation};
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::push::Action;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, MilliSecondsSinceUnixEpoch, OwnedEventId};
use matrix_sdk::{Client, Room as SdkRoom};
use matrix_sdk_ui::timeline::{RoomExt as _, Timeline};
use tokio::sync::mpsc::UnboundedSender;

use super::Event;

const KEY_ATTEMPTS: usize = 5;
const KEY_WAIT: Duration = Duration::from_secs(2);
const REMEMBERED: usize = 256;

/// Forwards the events that the account's push rules say should notify.
pub async fn watch(client: &Client, events: UnboundedSender<Event>) {
    // Sync also replays older events, when the app starts or a room is opened.
    let started = MilliSecondsSinceUnixEpoch::now();
    let seen = Arc::new(Mutex::new(VecDeque::new()));
    client
        .register_notification_handler(move |notification, room, _| {
            let (events, seen) = (events.clone(), seen.clone());
            async move {
                let RawAnySyncOrStrippedTimelineEvent::Sync(raw) = notification.event else {
                    return;
                };
                let Ok(event) = raw.deserialize() else {
                    return;
                };
                if event.sender() == room.own_user_id()
                    || event.origin_server_ts() < started
                    || !remember(&seen, event.event_id())
                {
                    return;
                }
                // The handler runs inside the sync loop, which must not wait for a room key.
                tokio::spawn(async move {
                    if let Some(event) = notification_for(&room, &raw, event).await {
                        let _ = events.send(event);
                    }
                });
            }
        })
        .await;
}

fn remember(seen: &Mutex<VecDeque<OwnedEventId>>, event_id: &EventId) -> bool {
    let mut seen = seen.lock().unwrap();
    if seen.iter().any(|seen| seen == event_id) {
        return false;
    }
    if seen.len() == REMEMBERED {
        seen.pop_front();
    }
    seen.push_back(event_id.to_owned());
    true
}

async fn notification_for(
    room: &SdkRoom,
    raw: &Raw<AnySyncTimelineEvent>,
    event: AnySyncTimelineEvent,
) -> Option<Event> {
    let text = if is_encrypted(&event) {
        match decrypt(room, raw.cast_ref_unchecked()).await {
            Some(decrypted) => {
                // The rules first ran on the encrypted event, which hides mentions and edits.
                let silent = decrypted
                    .push_actions()
                    .is_some_and(|actions| !actions.iter().any(Action::should_notify));
                if silent {
                    return None;
                }
                summary(&decrypted.raw().deserialize().ok()?)?
            }
            None => "Encrypted message".to_owned(),
        }
    } else {
        summary(&event)?
    };

    let sender = match room.get_member_no_sync(event.sender()).await {
        Ok(Some(member)) => member.name().to_owned(),
        _ => event.sender().localpart().to_owned(),
    };
    let (title, body) = if room.is_direct().await.unwrap_or(false) {
        (sender, text)
    } else {
        let name = room
            .cached_display_name()
            .map(|name| name.to_string())
            .unwrap_or_else(|| room.room_id().to_string());
        (name, format!("{sender}: {text}"))
    };
    Some(Event::Notification {
        room_id: room.room_id().to_string().into(),
        title,
        body,
    })
}

fn is_encrypted(event: &AnySyncTimelineEvent) -> bool {
    matches!(
        event,
        AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomEncrypted(
            SyncMessageLikeEvent::Original(_)
        ))
    )
}

/// The room key often arrives after the event, on the encryption sync.
async fn decrypt(
    room: &SdkRoom,
    raw: &Raw<OriginalSyncRoomEncryptedEvent>,
) -> Option<TimelineEvent> {
    let push_context = room.push_context().await.ok().flatten();
    for attempt in 0..KEY_ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(KEY_WAIT).await;
        }
        if let Ok(event) = room.decrypt_event(raw, push_context.as_ref()).await
            && !event.kind.is_utd()
        {
            return Some(event);
        }
    }
    None
}

fn summary(event: &AnySyncTimelineEvent) -> Option<String> {
    let AnySyncTimelineEvent::MessageLike(event) = event else {
        return None;
    };
    let text = match event {
        AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(message)) => {
            let content = &message.content;
            match &content.msgtype {
                MessageType::Image(_) => "Image",
                MessageType::Video(_) => "Video",
                MessageType::Audio(_) => "Audio message",
                MessageType::File(_) => "File",
                _ if matches!(content.relates_to, Some(Relation::Reply { .. })) => {
                    remove_plain_reply_fallback(content.body())
                }
                _ => content.body(),
            }
        }
        AnySyncMessageLikeEvent::Sticker(SyncMessageLikeEvent::Original(_)) => "Sticker",
        AnySyncMessageLikeEvent::PollStart(SyncMessageLikeEvent::Original(_))
        | AnySyncMessageLikeEvent::UnstablePollStart(SyncMessageLikeEvent::Original(_)) => "Poll",
        AnySyncMessageLikeEvent::CallInvite(SyncMessageLikeEvent::Original(_)) => "Incoming call",
        _ => return None,
    };
    Some(text.to_owned())
}

pub async fn mark_read(
    room: SdkRoom,
    open: Option<Arc<Timeline>>,
    receipt: ReceiptType,
) -> Result<()> {
    let timeline = match open {
        Some(timeline) => timeline,
        None => Arc::new(room.timeline().await?),
    };
    timeline.mark_as_read(receipt).await?;
    room.set_unread_flag(false).await?;
    Ok(())
}
