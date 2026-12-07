use std::collections::HashMap;
use std::time::Duration;

use futures_util::{StreamExt as _, stream};
use gpui_kit::SharedString;
use matrix_sdk::Client;
use matrix_sdk::ruma::OwnedUserId;
use matrix_sdk::ruma::api::client::presence::get_presence;
use matrix_sdk::ruma::presence::PresenceState;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use super::Event;
use crate::model::Presence;

const PERIOD: Duration = Duration::from_secs(60);
const SETTLING: Duration = Duration::from_secs(3);
const PEERS: usize = 50;
const AT_ONCE: usize = 8;
const BEAT: Duration = Duration::from_secs(20);

// The sync in use marks nobody as present, and the server drops a presence that is not repeated.
pub async fn announce(client: Client) {
    let Some(own) = client.user_id().map(ToOwned::to_owned) else {
        return;
    };
    loop {
        // Sent back as it stands, since leaving the status message out would erase it.
        if let Ok(current) = client
            .send(get_presence::v3::Request::new(own.clone()))
            .await
        {
            let _ = client
                .set_presence(PresenceState::Online, current.status_msg, true)
                .await;
        }
        tokio::time::sleep(BEAT).await;
    }
}

// The sync in use carries no presence, so each direct chat's person and each watched one is asked about.
pub async fn watch(
    client: Client,
    mut watched: watch::Receiver<Vec<OwnedUserId>>,
    events: UnboundedSender<Event>,
) {
    let mut known = HashMap::new();
    loop {
        let mut people = peers(&client).await;
        for person in watched.borrow_and_update().iter() {
            if !people.contains(person) {
                people.push(person.clone());
            }
        }
        let waiting = people.is_empty();
        let seen: HashMap<_, _> = stream::iter(people)
            .map(|person| ask(&client, person, &known))
            .buffer_unordered(AT_ONCE)
            .filter_map(|answer| async move { answer })
            .collect()
            .await;
        if seen != known {
            known = seen;
            if events.send(Event::Presence(known.clone())).is_err() {
                break;
            }
        }
        let pause = if waiting { SETTLING } else { PERIOD };
        tokio::select! {
            _ = tokio::time::sleep(pause) => {}
            changed = watched.changed() => {
                if changed.is_err() {
                    break;
                }
            }
        }
    }
}

async fn ask(
    client: &Client,
    person: OwnedUserId,
    known: &HashMap<SharedString, Presence>,
) -> Option<(SharedString, Presence)> {
    let name = SharedString::from(person.to_string());
    let presence = match client.send(get_presence::v3::Request::new(person)).await {
        Ok(response) => match response.presence {
            PresenceState::Online => Some(Presence::Online),
            PresenceState::Unavailable => Some(Presence::Away),
            _ => None,
        },
        Err(_) => known.get(&name).copied(),
    };
    presence.map(|presence| (name, presence))
}

async fn peers(client: &Client) -> Vec<OwnedUserId> {
    let mut peers = Vec::new();
    for room in client.joined_rooms() {
        if peers.len() == PEERS {
            break;
        }
        let peer = room
            .direct_targets()
            .into_iter()
            .find_map(|peer| peer.into_user_id());
        if let Some(peer) = peer
            && !peers.contains(&peer)
            && room.is_direct().await.unwrap_or(false)
        {
            peers.push(peer);
        }
    }
    peers
}
