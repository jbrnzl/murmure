use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use futures_util::{FutureExt as _, StreamExt as _, pin_mut};
use gpui_kit::SharedString;
use matrix_sdk::deserialized_responses::SyncOrStrippedState;
use matrix_sdk::notification_settings::RoomNotificationMode;
use matrix_sdk::ruma::events::SyncStateEvent;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::room::message::{
    ImageMessageEventContent, MessageFormat, MessageType,
};
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::ruma::{MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedRoomId, RoomId, UserId};
use matrix_sdk::{Room as SdkRoom, RoomState};
use matrix_sdk_ui::RoomListService;
use matrix_sdk_ui::eyeball_im::Vector;
use matrix_sdk_ui::room_list_service::filters::{
    new_filter_any, new_filter_invite, new_filter_joined,
};
use matrix_sdk_ui::timeline::{
    EventTimelineItem, LatestEventValue, Message as TimelineMessage, MsgLikeContent, MsgLikeKind,
    Profile, RoomExt, Timeline, TimelineDetails, TimelineItem, TimelineItemContent,
    TimelineItemKind, VirtualTimelineItem,
};
use tokio::sync::mpsc::UnboundedSender;

use super::invites::{self, DirectInvites};
use super::reading::{People, Unread};
use super::{Event, MediaRequest, OLDER_BATCH, html};
use crate::model::{
    Attachment, ImagePreview, Member, Message, Quote, Reaction, Room, Row, Space, Thread, Video,
    excerpt, plain_text,
};
use crate::player::Container;

const ROOM_LIST_PAGE: usize = 10_000;
const MAX_PREVIEW_SOURCE: u64 = 32 << 20;
const MAX_VIDEO: u64 = 256 << 20;

pub async fn watch_rooms(service: Arc<RoomListService>, events: UnboundedSender<Event>) {
    let room_list = match service.all_rooms().await {
        Ok(room_list) => room_list,
        Err(error) => {
            let _ = events.send(Event::Error(format!("Could not load rooms: {error}")));
            return;
        }
    };
    let (stream, controller) = room_list.entries_with_dynamic_adapters(ROOM_LIST_PAGE);
    controller.set_filter(Box::new(new_filter_any(vec![
        Box::new(new_filter_joined()),
        Box::new(new_filter_invite()),
    ])));
    pin_mut!(stream);

    let mut items = Vector::new();
    let mut direct_invites = DirectInvites::default();
    let mut previewed = HashSet::new();
    while let Some(diffs) = stream.next().await {
        for diff in diffs {
            diff.apply(&mut items);
        }
        preview_rooms(&items, &mut previewed).await;
        let mut rooms = Vec::with_capacity(items.len());
        let mut space_rooms = Vec::new();
        let mut invitations = Vec::new();
        for item in &items {
            if item.state() == RoomState::Invited {
                let invitation = invites::summary(item).await;
                direct_invites.note(item, &invitation);
                invitations.push(invitation);
            } else if item.is_space() {
                space_rooms.push(&**item);
            } else {
                rooms.push(direct_invites.keep(item, room_summary(item).await));
            }
        }
        let spaces = spaces(&space_rooms).await;
        if events.send(Event::Rooms { rooms, spaces }).is_err()
            || events.send(Event::Invitations(invitations)).is_err()
        {
            break;
        }
    }
}

/// A room's last message is only kept up to date once the room is listened to.
async fn preview_rooms(
    items: &Vector<matrix_sdk_ui::room_list_service::RoomListItem>,
    previewed: &mut HashSet<OwnedRoomId>,
) {
    for item in items {
        if item.state() != RoomState::Joined || !previewed.insert(item.room_id().to_owned()) {
            continue;
        }
        if let Some(latest_events) = item.client().latest_events().await {
            let _ = latest_events.listen_to_room(item.room_id()).await;
        }
    }
}

async fn spaces(rooms: &[&SdkRoom]) -> Vec<Space> {
    let mut children: HashMap<OwnedRoomId, Vec<OwnedRoomId>> = HashMap::new();
    for room in rooms {
        let events = room
            .get_state_events_static::<SpaceChildEventContent>()
            .await
            .unwrap_or_default();
        let ids = events
            .into_iter()
            .filter_map(|raw| match raw.deserialize().ok()? {
                SyncOrStrippedState::Sync(SyncStateEvent::Original(event))
                    if !event.content.via.is_empty() =>
                {
                    Some(event.state_key)
                }
                _ => None,
            })
            .collect();
        children.insert(room.room_id().to_owned(), ids);
    }

    let nested: HashSet<&OwnedRoomId> = children
        .values()
        .flatten()
        .filter(|id| children.contains_key(*id))
        .collect();
    rooms
        .iter()
        .filter(|room| !nested.contains(&room.room_id().to_owned()))
        .map(|room| Space {
            id: room.room_id().to_string().into(),
            name: room
                .cached_display_name()
                .map(|name| name.to_string())
                .unwrap_or_else(|| room.room_id().to_string())
                .into(),
            rooms: descendants(room.room_id(), &children),
            avatar: room.avatar_url().map(|url| url.to_string().into()),
        })
        .collect()
}

fn descendants(
    space: &RoomId,
    children: &HashMap<OwnedRoomId, Vec<OwnedRoomId>>,
) -> HashSet<SharedString> {
    let mut rooms = HashSet::new();
    let mut visited = HashSet::from([space]);
    let mut pending = vec![space];
    while let Some(space) = pending.pop() {
        for child in children.get(space).into_iter().flatten() {
            if !children.contains_key(child) {
                rooms.insert(child.to_string().into());
            } else if visited.insert(child) {
                pending.push(child);
            }
        }
    }
    rooms
}

async fn room_summary(room: &SdkRoom) -> Room {
    let direct = room.is_direct().await.unwrap_or(false);
    let name = room
        .cached_display_name()
        .map(|name| name.to_string())
        .unwrap_or_else(|| room.room_id().to_string());
    let peer = direct
        .then(|| room.direct_targets().into_iter().next())
        .flatten()
        .map(|target| target.to_string());
    let subtitle = match room.topic() {
        Some(topic) if !topic.is_empty() => topic,
        _ if direct => peer.clone().unwrap_or_default(),
        _ => match room.joined_members_count() {
            1 => "1 member".to_owned(),
            count => format!("{count} members"),
        },
    };
    let (preview, time) = latest_message(room, direct).await.unwrap_or_default();

    Room {
        id: room.room_id().to_string().into(),
        name: name.into(),
        subtitle: subtitle.into(),
        favourite: room.is_favourite(),
        direct,
        peer: peer.map(Into::into),
        presence: None,
        encrypted: room.encryption_state().is_encrypted(),
        unread: room.num_unread_messages(),
        highlight: room.num_unread_mentions() > 0,
        muted: room.cached_user_defined_notification_mode() == Some(RoomNotificationMode::Mute),
        avatar: room_avatar(room, direct),
        members: room.joined_members_count(),
        preview: preview.into(),
        time: time.into(),
    }
}

async fn latest_message(room: &SdkRoom, direct: bool) -> Option<(String, String)> {
    let (timestamp, sender, own, profile, content) = match RoomExt::latest_event(room).await {
        LatestEventValue::Remote {
            timestamp,
            sender,
            is_own,
            profile,
            content,
        } => (timestamp, sender, is_own, profile, content),
        LatestEventValue::Local {
            timestamp,
            sender,
            profile,
            content,
            ..
        } => (timestamp, sender, true, profile, content),
        _ => return None,
    };
    let TimelineItemContent::MsgLike(content) = &content else {
        return None;
    };
    let text = excerpt(&preview_text(content)?);
    let preview = if own {
        format!("You: {text}")
    } else if direct {
        text.to_string()
    } else {
        format!("{}: {text}", profile_name(&profile, &sender))
    };
    Some((preview, stamp_label(timestamp)))
}

fn preview_text(content: &MsgLikeContent) -> Option<String> {
    let media = match &content.kind {
        MsgLikeKind::Message(message) => match message.msgtype() {
            MessageType::Image(_) => Some("Photo"),
            MessageType::Video(_) => Some("Video"),
            MessageType::Audio(_) => Some("Audio"),
            _ => None,
        },
        _ => None,
    };
    match media {
        Some(label) => Some(label.to_owned()),
        None => quoted_text(content),
    }
}

fn room_avatar(room: &SdkRoom, direct: bool) -> Option<SharedString> {
    let url = room.avatar_url().or_else(|| {
        // A direct chat without a picture of its own shows the other person's.
        let info = direct.then(|| room.clone_info())?;
        match info.heroes() {
            [hero] => hero.avatar_url.clone(),
            _ => None,
        }
    })?;
    Some(url.to_string().into())
}

pub async fn watch_timeline(
    timeline: Arc<Timeline>,
    mut unread: Unread,
    events: UnboundedSender<Event>,
    event: impl Fn(Vec<Row>) -> Event,
) {
    let own_user = timeline.room().own_user_id().to_owned();
    let threaded = timeline.is_threaded();
    let mut quotes_requested = HashSet::new();
    let mut people = People::default();
    let (mut items, stream) = timeline.subscribe().await;
    pin_mut!(stream);
    let mut stalled = false;
    loop {
        let rows = timeline_rows(&items, &own_user, &people, &mut unread, threaded);
        // A window that holds only reactions has no row, so the search for one goes on unasked.
        let seeking = !stalled && matches!(rows.as_slice(), [Row::LoadOlder]);
        if !seeking && events.send(event(rows)).is_err() {
            break;
        }
        // Rows go out first with the names at hand, so a large room does not open late.
        if people.resolve(timeline.room(), &items).await {
            continue;
        }
        fetch_quotes(&timeline, &items, &mut quotes_requested);
        if seeking {
            match timeline.paginate_backwards(OLDER_BATCH).await {
                Ok(false) => {
                    // A page of hidden events changes no item, so no diff may ever come.
                    while let Some(Some(diffs)) = stream.next().now_or_never() {
                        for diff in diffs {
                            diff.apply(&mut items);
                        }
                    }
                    continue;
                }
                Ok(true) => {}
                Err(_) => {
                    stalled = true;
                    continue;
                }
            }
        }
        let Some(diffs) = stream.next().await else {
            break;
        };
        for diff in diffs {
            diff.apply(&mut items);
        }
    }
}

fn fetch_quotes(
    timeline: &Arc<Timeline>,
    items: &Vector<Arc<TimelineItem>>,
    requested: &mut HashSet<OwnedEventId>,
) {
    for item in items {
        let Some(event) = item.as_event() else {
            continue;
        };
        let unavailable = event
            .content()
            .as_msglike()
            .and_then(|content| content.in_reply_to.as_ref())
            .is_some_and(|reply| reply.event.is_unavailable());
        if let Some(event_id) = event.event_id().filter(|_| unavailable)
            && requested.insert(event_id.to_owned())
        {
            let (timeline, event_id) = (timeline.clone(), event_id.to_owned());
            tokio::spawn(async move {
                let _ = timeline.fetch_details_for_event(&event_id).await;
            });
        }
    }
}

fn timeline_rows(
    items: &Vector<Arc<TimelineItem>>,
    own_user: &UserId,
    people: &People,
    unread: &mut Unread,
    threaded: bool,
) -> Vec<Row> {
    let mut rows = Vec::with_capacity(items.len() + 2);
    let mut reached_start = false;
    let mut previous_sender = None;
    let mut previous_day = None;
    let mut last_message: Option<(usize, &UserId)> = None;
    unread.begin_pass(items);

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
        let shown = match event.content() {
            TimelineItemContent::MsgLike(content) => {
                event_body(content).map(|body| (content, body))
            }
            _ => None,
        };
        let Some((content, (body, kind))) = shown else {
            unread.starts_at(event, false);
            // A receipt on an event that has no row belongs under the message before it.
            if let Some((index, author)) = last_message
                && let Row::Message { message, .. } = &mut rows[index]
            {
                message
                    .readers
                    .extend(event_readers(event, author, own_user, people));
            }
            continue;
        };
        let message = match &content.kind {
            MsgLikeKind::Message(message) => Some(message),
            _ => None,
        };
        let text = message.filter(|message| matches!(message.msgtype(), MessageType::Text(_)));
        let day = local_time(event.timestamp()).map(|time| time.date());
        if let Some(day) = day.filter(|day| previous_day != Some(*day)) {
            rows.push(Row::Day {
                key: format!("day-{day}").into(),
                label: day_label(day).into(),
            });
            previous_day = Some(day);
            previous_sender = None;
        }
        if unread.starts_at(event, true) {
            rows.push(Row::Unread);
            previous_sender = None;
        }
        let leads_group = previous_sender != Some(event.sender());
        previous_sender = Some(event.sender());
        last_message = Some((rows.len(), event.sender()));
        rows.push(Row::Message {
            key: item.unique_id().0.clone().into(),
            leads_group,
            ends_group: true,
            message: Box::new(Message {
                id: event.identifier(),
                sender: profile_name(event.sender_profile(), event.sender()).into(),
                html: message.and_then(message_html).map(Into::into),
                body: body.into(),
                time: time_label(event.timestamp()).into(),
                notice: kind == Kind::Notice,
                file: kind == Kind::File,
                pending: event.is_local_echo(),
                own: event.is_own(),
                editable: text.is_some() && event.is_editable(),
                can_reply: message.is_some() && event.can_be_replied_to(),
                edited: message.is_some_and(TimelineMessage::is_edited),
                redacted: matches!(content.kind, MsgLikeKind::Redacted),
                reply: quote(content),
                thread: thread(content).filter(|_| !threaded),
                can_thread: !threaded && message.is_some() && event.can_be_replied_to(),
                reactions: reactions(event, own_user, people),
                sender_avatar: sender_avatar(event),
                preview: image_preview(event),
                video: message.and_then(video),
                attachment: message.and_then(attachment),
                highlight: event.is_highlighted() && !event.is_own(),
                readers: event_readers(event, event.sender(), own_user, people).collect(),
            }),
        });
    }
    unread.end_pass();

    let mut ends = true;
    for row in rows.iter_mut().rev() {
        ends = match row {
            Row::Message {
                leads_group,
                ends_group,
                ..
            } => {
                *ends_group = ends;
                *leads_group
            }
            _ => true,
        };
    }

    let mut rows = group_pictures(rows);
    if !reached_start && !threaded {
        rows.insert(0, Row::LoadOlder);
    }
    rows
}

fn joins_album(message: &Message) -> bool {
    let bare = |preview: &ImagePreview| !preview.captioned;
    message.preview.as_ref().is_some_and(bare)
        && !message.redacted
        && message.reply.is_none()
        && message.thread.is_none()
        && message.reactions.is_empty()
}

/// Pictures that follow each other in one group share a row.
fn group_pictures(rows: Vec<Row>) -> Vec<Row> {
    let mut grouped: Vec<Row> = Vec::with_capacity(rows.len());
    for row in rows {
        let (key, mut message, ends) = match row {
            Row::Message {
                key,
                message,
                leads_group: false,
                ends_group,
            } if joins_album(&message) => (key, message, ends_group),
            row => {
                grouped.push(row);
                continue;
            }
        };
        let (mut items, leads_group) = match grouped.pop() {
            Some(Row::Album {
                items, leads_group, ..
            }) => (items, leads_group),
            Some(Row::Message {
                key: first,
                message: before,
                leads_group,
                ..
            }) if joins_album(&before) => (vec![(first, *before)], leads_group),
            other => {
                grouped.extend(other);
                grouped.push(Row::Message {
                    key,
                    message,
                    leads_group: false,
                    ends_group: ends,
                });
                continue;
            }
        };
        // Receipts go under the album, with its last picture.
        if let Some((_, last)) = items.last_mut() {
            message.readers.splice(0..0, last.readers.drain(..));
        }
        items.push((key, *message));
        grouped.push(Row::Album {
            // A longer album is another row to the list, which measures it again.
            key: format!("{}+{}", items[0].0, items.len()).into(),
            items,
            leads_group,
            ends_group: ends,
        });
    }
    grouped
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    File,
    Notice,
}

fn event_body(content: &MsgLikeContent) -> Option<(String, Kind)> {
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

fn message_html(message: &TimelineMessage) -> Option<String> {
    let formatted = match message.msgtype() {
        MessageType::Text(content) => &content.formatted,
        MessageType::Notice(content) => &content.formatted,
        MessageType::Emote(content) => &content.formatted,
        _ => return None,
    };
    match formatted {
        Some(formatted) if formatted.format == MessageFormat::Html => {
            Some(html::mark_mentions(&html::link_urls(&formatted.body)))
        }
        _ => html::has_url(message.body()).then(|| html::from_plain(message.body())),
    }
}

fn quoted_text(content: &MsgLikeContent) -> Option<String> {
    if let MsgLikeKind::Message(message) = &content.kind
        && let Some(html) = message_html(message)
    {
        return Some(plain_text(&html));
    }
    event_body(content).map(|(body, _)| body)
}

fn quote(content: &MsgLikeContent) -> Option<Quote> {
    let reply = content.in_reply_to.as_ref()?;
    let placeholder = |text: &'static str| Quote {
        sender: "".into(),
        excerpt: text.into(),
    };
    Some(match &reply.event {
        TimelineDetails::Ready(event) => Quote {
            sender: profile_name(&event.sender_profile, &event.sender).into(),
            excerpt: match &event.content {
                TimelineItemContent::MsgLike(content) => quoted_text(content),
                _ => None,
            }
            .map_or("Message".into(), |text| excerpt(&text)),
        },
        TimelineDetails::Error(_) => placeholder("Message unavailable"),
        _ => placeholder("Loading…"),
    })
}

fn thread(content: &MsgLikeContent) -> Option<Thread> {
    let summary = content.thread_summary.as_ref()?;
    let latest = match &summary.latest_event {
        TimelineDetails::Ready(event) => Some(Quote {
            sender: profile_name(&event.sender_profile, &event.sender).into(),
            excerpt: match &event.content {
                TimelineItemContent::MsgLike(content) => preview_text(content),
                _ => None,
            }
            .map_or("Message".into(), |text| excerpt(&text)),
        }),
        _ => None,
    };
    Some(Thread {
        replies: summary.num_replies,
        latest,
    })
}

fn reactions(event: &EventTimelineItem, own_user: &UserId, people: &People) -> Vec<Reaction> {
    event
        .reactions()
        .iter()
        .map(|(key, senders)| Reaction {
            key: key.clone().into(),
            senders: senders
                .keys()
                .map(|user| {
                    if user == own_user {
                        "You".into()
                    } else {
                        people.member(user).name
                    }
                })
                .collect(),
            own: senders.contains_key(own_user),
        })
        .collect()
}

fn event_readers(
    event: &EventTimelineItem,
    author: &UserId,
    own_user: &UserId,
    people: &People,
) -> impl Iterator<Item = Member> {
    event
        .read_receipts()
        .keys()
        .filter(move |user| *user != author && *user != own_user)
        .map(|user| people.member(user))
}

fn image_preview(event: &EventTimelineItem) -> Option<ImagePreview> {
    let TimelineItemContent::MsgLike(content) = event.content() else {
        return None;
    };
    let MsgLikeKind::Message(message) = &content.kind else {
        return None;
    };
    let MessageType::Image(image) = message.msgtype() else {
        return None;
    };
    let info = image.info.as_deref();
    let size = info.and_then(|info| {
        let width = u32::try_from(info.width?).ok()?;
        let height = u32::try_from(info.height?).ok()?;
        Some((width, height))
    });
    Some(ImagePreview {
        media: MediaRequest::preview(preview_source(image)?),
        size,
        captioned: image.caption().is_some(),
    })
}

fn video(message: &TimelineMessage) -> Option<Video> {
    let MessageType::Video(video) = message.msgtype() else {
        return None;
    };
    let info = video.info.as_deref();
    let mime = info.and_then(|info| info.mimetype.as_deref());
    let container = Container::of(mime, video.filename())?;
    // The whole video is held in memory while it plays.
    if info.and_then(|info| info.size).map(u64::from) > Some(MAX_VIDEO) {
        return None;
    }
    let size = info.and_then(|info| {
        let width = u32::try_from(info.width?).ok()?;
        let height = u32::try_from(info.height?).ok()?;
        Some((width, height))
    });
    Some(Video {
        container,
        poster: info
            .and_then(|info| info.thumbnail_source.clone())
            .map(MediaRequest::preview),
        size,
        duration: info.and_then(|info| info.duration),
        captioned: video.caption().is_some(),
    })
}

fn preview_source(image: &ImageMessageEventContent) -> Option<MediaSource> {
    // The server scales a plain image; an encrypted one is scaled here once downloaded.
    if matches!(image.source, MediaSource::Plain(_)) {
        return Some(image.source.clone());
    }
    let info = image.info.as_deref();
    if let Some(thumbnail) = info.and_then(|info| info.thumbnail_source.clone()) {
        return Some(thumbnail);
    }
    let size = u64::from(info?.size?);
    (size <= MAX_PREVIEW_SOURCE).then(|| image.source.clone())
}

fn attachment(message: &TimelineMessage) -> Option<Attachment> {
    let (source, name, size) = match message.msgtype() {
        MessageType::File(file) => (
            &file.source,
            file.filename(),
            file.info.as_ref().and_then(|info| info.size),
        ),
        MessageType::Image(image) => (
            &image.source,
            image.filename(),
            image.info.as_ref().and_then(|info| info.size),
        ),
        MessageType::Audio(audio) => (
            &audio.source,
            audio.filename(),
            audio.info.as_ref().and_then(|info| info.size),
        ),
        MessageType::Video(video) => (
            &video.source,
            video.filename(),
            video.info.as_ref().and_then(|info| info.size),
        ),
        _ => return None,
    };
    Some(Attachment {
        media: MediaRequest::full(source.clone()),
        name: name.to_owned().into(),
        size: size.map(u64::from),
    })
}

fn sender_avatar(event: &EventTimelineItem) -> Option<SharedString> {
    match event.sender_profile() {
        TimelineDetails::Ready(profile) => profile.avatar_url.as_ref(),
        _ => None,
    }
    .map(|url| url.to_string().into())
}

fn profile_name(profile: &TimelineDetails<Profile>, user: &UserId) -> String {
    match profile {
        TimelineDetails::Ready(profile) => profile.display_name.clone(),
        _ => None,
    }
    .unwrap_or_else(|| user.localpart().to_owned())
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

fn stamp_label(timestamp: MilliSecondsSinceUnixEpoch) -> String {
    let Some(time) = local_time(timestamp) else {
        return String::new();
    };
    let today = jiff::ZonedDateTime::now().date();
    let days = time
        .date()
        .until(today)
        .map_or(i32::MAX, |age| age.get_days());
    let format = match days {
        ..=0 => "%H:%M",
        1..=6 => "%a",
        _ if time.year() == today.year() => "%-d %b",
        _ => "%d/%m/%y",
    };
    time.strftime(format).to_string()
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
