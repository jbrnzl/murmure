use std::sync::Arc;

use futures_util::{StreamExt as _, pin_mut};
use gpui_kit::SharedString;
use matrix_sdk::Room as SdkRoom;
use matrix_sdk::ruma::MilliSecondsSinceUnixEpoch;
use matrix_sdk::ruma::events::room::message::MessageType;
use matrix_sdk_ui::RoomListService;
use matrix_sdk_ui::eyeball_im::Vector;
use matrix_sdk_ui::room_list_service::filters::new_filter_joined;
use matrix_sdk_ui::timeline::{
    EventTimelineItem, MsgLikeKind, Timeline, TimelineDetails, TimelineItem, TimelineItemContent,
    TimelineItemKind, VirtualTimelineItem,
};
use tokio::sync::mpsc::UnboundedSender;

use super::Event;
use crate::model::{Message, Room, Row, Section};

const ROOM_LIST_PAGE: usize = 10_000;

pub async fn watch_rooms(service: Arc<RoomListService>, events: UnboundedSender<Event>) {
    let room_list = match service.all_rooms().await {
        Ok(room_list) => room_list,
        Err(error) => {
            let _ = events.send(Event::Error(format!("Could not load rooms: {error}")));
            return;
        }
    };
    let (stream, controller) = room_list.entries_with_dynamic_adapters(ROOM_LIST_PAGE);
    controller.set_filter(Box::new(new_filter_joined()));
    pin_mut!(stream);

    let mut items = Vector::new();
    while let Some(diffs) = stream.next().await {
        for diff in diffs {
            diff.apply(&mut items);
        }
        let mut rooms = Vec::with_capacity(items.len());
        for item in &items {
            rooms.push(room_summary(item).await);
        }
        if events.send(Event::Rooms(rooms)).is_err() {
            break;
        }
    }
}

async fn room_summary(room: &SdkRoom) -> Room {
    let direct = room.is_direct().await.unwrap_or(false);
    let name = room
        .cached_display_name()
        .map(|name| name.to_string())
        .unwrap_or_else(|| room.room_id().to_string());
    let subtitle = match room.topic() {
        Some(topic) if !topic.is_empty() => topic,
        _ if direct => room
            .direct_targets()
            .into_iter()
            .next()
            .map(|target| target.to_string())
            .unwrap_or_default(),
        _ => match room.joined_members_count() {
            1 => "1 member".to_owned(),
            count => format!("{count} members"),
        },
    };
    let section = if room.is_favourite() {
        Section::Favourites
    } else if direct {
        Section::People
    } else {
        Section::Rooms
    };

    Room {
        id: room.room_id().to_string().into(),
        name: name.into(),
        subtitle: subtitle.into(),
        section,
        direct,
        encrypted: room.encryption_state().is_encrypted(),
        unread: room.num_unread_messages(),
        highlight: room.num_unread_mentions() > 0,
    }
}

pub async fn watch_timeline(
    timeline: Arc<Timeline>,
    room_id: SharedString,
    events: UnboundedSender<Event>,
) {
    let (mut items, stream) = timeline.subscribe().await;
    pin_mut!(stream);
    loop {
        let event = Event::Timeline {
            room_id: room_id.clone(),
            rows: timeline_rows(&items),
        };
        if events.send(event).is_err() {
            break;
        }
        let Some(diffs) = stream.next().await else {
            break;
        };
        for diff in diffs {
            diff.apply(&mut items);
        }
    }
}

fn timeline_rows(items: &Vector<Arc<TimelineItem>>) -> Vec<Row> {
    let mut rows = Vec::with_capacity(items.len() + 1);
    let mut reached_start = false;
    let mut previous_sender = None;
    let mut previous_day = None;

    for item in items {
        let event = match item.kind() {
            TimelineItemKind::Virtual(VirtualTimelineItem::TimelineStart) => {
                reached_start = true;
                continue;
            }
            // The timeline's own date dividers are missing when it starts from the local cache.
            TimelineItemKind::Virtual(_) => continue,
            TimelineItemKind::Event(event) => event,
        };
        let Some((body, kind)) = event_body(event) else {
            continue;
        };
        let day = local_time(event.timestamp()).map(|time| time.date());
        if let Some(day) = day.filter(|day| previous_day != Some(*day)) {
            rows.push(Row::Day {
                key: format!("day-{day}").into(),
                label: day_label(day).into(),
            });
            previous_day = Some(day);
            previous_sender = None;
        }
        let leads_group = previous_sender != Some(event.sender());
        previous_sender = Some(event.sender());
        rows.push(Row::Message {
            key: item.unique_id().0.clone().into(),
            leads_group,
            message: Message {
                sender: sender_name(event).into(),
                body: body.into(),
                time: time_label(event.timestamp()).into(),
                notice: kind == Kind::Notice,
                file: kind == Kind::File,
                pending: event.is_local_echo(),
            },
        });
    }

    if !reached_start && !rows.is_empty() {
        rows.insert(0, Row::LoadOlder);
    }
    rows
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    File,
    Notice,
}

fn event_body(event: &EventTimelineItem) -> Option<(String, Kind)> {
    let TimelineItemContent::MsgLike(content) = event.content() else {
        return None;
    };
    let notice = |text: &str| Some((text.to_owned(), Kind::Notice));
    match &content.kind {
        MsgLikeKind::Message(message) => {
            let kind = match message.msgtype() {
                MessageType::File(_)
                | MessageType::Image(_)
                | MessageType::Audio(_)
                | MessageType::Video(_) => Kind::File,
                _ => Kind::Text,
            };
            Some((message.body().to_owned(), kind))
        }
        MsgLikeKind::Redacted => notice("Message deleted"),
        MsgLikeKind::UnableToDecrypt(_) => notice("Unable to decrypt this message"),
        MsgLikeKind::Sticker(_) => notice("Sticker"),
        MsgLikeKind::Poll(_) => notice("Poll"),
        _ => None,
    }
}

fn sender_name(event: &EventTimelineItem) -> String {
    match event.sender_profile() {
        TimelineDetails::Ready(profile) => profile.display_name.clone(),
        _ => None,
    }
    .unwrap_or_else(|| event.sender().localpart().to_owned())
}

fn local_time(timestamp: MilliSecondsSinceUnixEpoch) -> Option<jiff::ZonedDateTime> {
    let timestamp = jiff::Timestamp::from_millisecond(i64::from(timestamp.0)).ok()?;
    Some(timestamp.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

fn time_label(timestamp: MilliSecondsSinceUnixEpoch) -> String {
    local_time(timestamp)
        .map(|time| time.strftime("%H:%M").to_string())
        .unwrap_or_default()
}

fn day_label(date: jiff::civil::Date) -> String {
    let today = jiff::ZonedDateTime::now().date();
    if date == today {
        "Today".to_owned()
    } else if today.yesterday().is_ok_and(|yesterday| yesterday == date) {
        "Yesterday".to_owned()
    } else if date.year() == today.year() {
        date.strftime("%A, %-d %B").to_string()
    } else {
        date.strftime("%-d %B %Y").to_string()
    }
}
