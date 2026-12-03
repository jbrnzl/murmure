use std::collections::HashMap;

use gpui_kit::SharedString;
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk::{Client, Room as SdkRoom, RoomDisplayName};
use tokio::sync::mpsc::UnboundedSender;

use super::{Event, known_room};
use crate::model::{Invitation, Room, Section};

pub async fn summary(room: &SdkRoom) -> Invitation {
    let direct = room.is_direct().await.unwrap_or(false);
    let (inviter_id, inviter_name) = match room.invite_details().await {
        Ok(invite) => {
            let name = invite
                .inviter
                .as_ref()
                .and_then(|inviter| inviter.display_name())
                .unwrap_or_else(|| invite.inviter_id.localpart())
                .to_owned();
            (invite.inviter_id.to_string(), name)
        }
        Err(_) => Default::default(),
    };
    let name = match room.cached_display_name() {
        Some(name @ (RoomDisplayName::Named(_) | RoomDisplayName::Aliased(_))) => name.to_string(),
        Some(name @ RoomDisplayName::Calculated(_)) if !direct => name.to_string(),
        _ if !inviter_name.is_empty() => inviter_name.clone(),
        _ => room.room_id().to_string(),
    };

    Invitation {
        id: room.room_id().to_string().into(),
        name: name.into(),
        topic: room.topic().unwrap_or_default().trim().to_owned().into(),
        direct,
        space: room.is_space(),
        inviter_name: inviter_name.into(),
        inviter_id: inviter_id.into(),
    }
}

#[derive(Default)]
pub struct DirectInvites(HashMap<OwnedRoomId, SharedString>);

impl DirectInvites {
    pub fn note(&mut self, room: &SdkRoom, invitation: &Invitation) {
        if invitation.direct {
            self.0
                .insert(room.room_id().to_owned(), invitation.inviter_id.clone());
        }
    }

    // A joined room is direct only once the account data that says so has synced back.
    pub fn keep(&mut self, room: &SdkRoom, mut summary: Room) -> Room {
        if summary.direct {
            self.0.remove(room.room_id());
        } else if let Some(inviter_id) = self.0.get(room.room_id()) {
            summary.direct = true;
            if summary.section == Section::Rooms {
                summary.section = Section::People;
            }
            if room.topic().is_none_or(|topic| topic.is_empty()) {
                summary.subtitle = inviter_id.clone();
            }
        }
        summary
    }
}

pub async fn answer(
    client: Client,
    room_id: SharedString,
    accept: bool,
    events: UnboundedSender<Event>,
) {
    let done = async {
        let room = known_room(&client, &room_id)?;
        if accept {
            room.join().await?;
        } else {
            room.leave().await?;
        }
        anyhow::Ok(())
    };
    if let Err(error) = done.await {
        let verb = if accept { "accept" } else { "decline" };
        let _ = events.send(Event::InviteFailed(room_id));
        let _ = events.send(Event::Error(format!(
            "Could not {verb} the invitation: {error:#}"
        )));
    }
}
