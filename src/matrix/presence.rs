use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::SharedString;
use matrix_sdk::Client;
use matrix_sdk::ruma::OwnedUserId;
use matrix_sdk::ruma::api::client::presence::get_presence;
use matrix_sdk::ruma::presence::PresenceState;
use tokio::sync::mpsc::UnboundedSender;

use super::Event;
use crate::model::Presence;

const PERIOD: Duration = Duration::from_secs(60);
const SETTLING: Duration = Duration::from_secs(3);
const PEERS: usize = 50;

// The sync in use carries no presence, so each direct chat's person is asked about in turn.
pub async fn watch(client: Client, events: UnboundedSender<Event>) {
    let mut known = HashMap::new();
    loop {
        let peers = peers(&client).await;
        let mut seen = HashMap::new();
        for peer in &peers {
            let name = SharedString::from(peer.to_string());
            let presence = match client
                .send(get_presence::v3::Request::new(peer.clone()))
                .await
            {
                Ok(response) => match response.presence {
                    PresenceState::Online => Some(Presence::Online),
                    PresenceState::Unavailable => Some(Presence::Away),
                    _ => None,
                },
                Err(_) => known.get(&name).copied(),
            };
            if let Some(presence) = presence {
                seen.insert(name, presence);
            }
        }
        if seen != known {
            known = seen;
            if events.send(Event::Presence(known.clone())).is_err() {
                break;
            }
        }
        let pause = if peers.is_empty() { SETTLING } else { PERIOD };
        tokio::time::sleep(pause).await;
    }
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
