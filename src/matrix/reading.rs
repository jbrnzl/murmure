use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::SharedString;
use matrix_sdk::Room as SdkRoom;
use matrix_sdk::ruma::events::receipt::{Receipt, ReceiptThread, ReceiptType};
use matrix_sdk::ruma::{OwnedEventId, OwnedUserId, UserId};
use matrix_sdk_ui::eyeball_im::Vector;
use matrix_sdk_ui::timeline::{EventTimelineItem, Timeline, TimelineItem};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use super::Event;
use crate::model::Member;

enum Mark {
    After(OwnedEventId),
    From(OwnedEventId),
    Absent,
}

pub struct Unread {
    mark: Mark,
    passed: bool,
    unanchored: bool,
}

impl Unread {
    /// Must run before the conversation is marked as read.
    pub async fn capture(timeline: &Timeline) -> Self {
        let own_user = timeline.room().own_user_id();
        let read = match timeline
            .latest_user_read_receipt_timeline_event_id(own_user)
            .await
        {
            Some(event_id) => Some(event_id),
            // The receipt can point to an event that the timeline has not loaded yet.
            None if timeline.is_threaded() => timeline
                .latest_user_read_receipt(own_user)
                .await
                .map(|(event_id, _)| event_id),
            None => stored_receipt(timeline.room()).await,
        };
        Self {
            mark: read.map_or(Mark::Absent, Mark::After),
            passed: false,
            unanchored: false,
        }
    }

    /// A receipt older than everything loaded makes every loaded message unread.
    pub fn begin_pass(&mut self, items: &Vector<Arc<TimelineItem>>) {
        let loaded = |read: &OwnedEventId| {
            items
                .iter()
                .filter_map(|item| item.as_event())
                .any(|event| event.event_id() == Some(read))
        };
        self.unanchored = matches!(&self.mark, Mark::After(read) if !loaded(read));
        self.passed = self.unanchored;
    }

    /// Takes every event in timeline order; true for the message the divider sits above.
    pub fn starts_at(&mut self, event: &EventTimelineItem, shown: bool) -> bool {
        let event_id = event.event_id();
        match &self.mark {
            Mark::After(read) => {
                if self.passed
                    && shown
                    && !event.is_own()
                    && let Some(event_id) = event_id
                {
                    if self.unanchored {
                        self.passed = false;
                    } else {
                        self.mark = Mark::From(event_id.to_owned());
                    }
                    return true;
                }
                self.passed |= event_id == Some(read);
                false
            }
            Mark::From(first) => shown && event_id == Some(first),
            Mark::Absent => false,
        }
    }

    pub fn end_pass(&mut self) {
        // Everything was read at opening: a message that comes later gets no divider.
        if self.passed && !self.unanchored && matches!(self.mark, Mark::After(_)) {
            self.mark = Mark::Absent;
        }
        self.passed = false;
    }
}

/// A message of one's own in a thread counts as a receipt that the conversation never loads.
async fn stored_receipt(room: &SdkRoom) -> Option<OwnedEventId> {
    let mut latest: Option<(OwnedEventId, Receipt)> = None;
    for kind in [ReceiptType::Read, ReceiptType::ReadPrivate] {
        for thread in [ReceiptThread::Main, ReceiptThread::Unthreaded] {
            let stored = room.load_user_receipt(kind.clone(), &thread, room.own_user_id());
            if let Ok(Some(receipt)) = stored.await
                && latest
                    .as_ref()
                    .is_none_or(|(_, held)| held.ts < receipt.1.ts)
            {
                latest = Some(receipt);
            }
        }
    }
    latest.map(|(event_id, _)| event_id)
}

#[derive(Default)]
pub struct People(HashMap<OwnedUserId, Member>);

impl People {
    pub fn member(&self, user: &UserId) -> Member {
        self.0.get(user).cloned().unwrap_or_else(|| unknown(user))
    }

    /// Returns whether someone was looked up, which calls for new rows.
    pub async fn resolve(&mut self, room: &SdkRoom, items: &Vector<Arc<TimelineItem>>) -> bool {
        let mut resolved = false;
        for item in items {
            let Some(event) = item.as_event() else {
                continue;
            };
            let reactors = event
                .reactions()
                .values()
                .flat_map(|senders| senders.keys());
            for user in event.read_receipts().keys().chain(reactors) {
                if self.0.contains_key(user) {
                    continue;
                }
                let member = match room.get_member_no_sync(user).await {
                    Ok(Some(member)) => Member {
                        name: member.name().to_owned().into(),
                        user_id: user.to_string().into(),
                        avatar: member.avatar_url().map(|url| url.to_string().into()),
                    },
                    _ => unknown(user),
                };
                self.0.insert(user.clone(), member);
                resolved = true;
            }
        }
        resolved
    }
}

fn unknown(user: &UserId) -> Member {
    Member {
        name: user.localpart().to_owned().into(),
        user_id: user.to_string().into(),
        avatar: None,
    }
}

pub async fn watch_typing(room: SdkRoom, room_id: SharedString, events: UnboundedSender<Event>) {
    let (_guard, mut typing) = room.subscribe_to_typing_notifications();
    loop {
        let users = match typing.recv().await {
            Ok(users) => users,
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => break,
        };
        let mut names = Vec::with_capacity(users.len());
        for user in &users {
            let name = match room.get_member_no_sync(user).await {
                Ok(Some(member)) => member.name().to_owned(),
                _ => user.localpart().to_owned(),
            };
            names.push(name.into());
        }
        let event = Event::Typing {
            room_id: room_id.clone(),
            names,
        };
        if events.send(event).is_err() {
            break;
        }
    }
}

/// One at a time, so a notice never overtakes the one sent before it.
pub async fn send_typing(mut notices: UnboundedReceiver<(SdkRoom, bool)>) {
    while let Some((room, typing)) = notices.recv().await {
        let _ = room.typing_notice(typing).await;
    }
}
