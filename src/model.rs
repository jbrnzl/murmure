use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::SharedString;

use crate::matrix::{MediaRequest, MessageId};
use crate::player::Container;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Trust {
    #[default]
    Unknown,
    Unset,
    Verified,
    Unverified,
}

#[derive(Clone)]
pub enum Verifying {
    Incoming,
    Waiting,
    Emoji(Vec<(SharedString, SharedString)>),
    Confirming,
    Done,
    Failed(SharedString),
}

#[derive(Clone)]
pub struct Account {
    pub user_id: SharedString,
    pub display_name: SharedString,
    pub avatar: Option<SharedString>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Presence {
    Online,
    Away,
}

#[derive(Clone)]
pub struct Room {
    pub id: SharedString,
    pub name: SharedString,
    pub subtitle: SharedString,
    pub favourite: bool,
    pub direct: bool,
    pub peer: Option<SharedString>,
    pub presence: Option<Presence>,
    pub encrypted: bool,
    pub unread: u64,
    pub highlight: bool,
    pub muted: bool,
    pub avatar: Option<SharedString>,
    pub members: u64,
    pub preview: SharedString,
    pub time: SharedString,
}

#[derive(Clone)]
pub struct Space {
    pub id: SharedString,
    pub name: SharedString,
    pub rooms: HashSet<SharedString>,
    pub avatar: Option<SharedString>,
}

#[derive(Clone)]
pub struct Member {
    pub name: SharedString,
    pub user_id: SharedString,
    pub avatar: Option<SharedString>,
}

#[derive(Clone)]
pub struct ImagePreview {
    pub media: MediaRequest,
    pub size: Option<(u32, u32)>,
    pub captioned: bool,
}

#[derive(Clone)]
pub struct Video {
    pub container: Container,
    pub poster: Option<MediaRequest>,
    pub size: Option<(u32, u32)>,
    pub duration: Option<Duration>,
    pub captioned: bool,
}

#[derive(Clone)]
pub struct Attachment {
    pub media: MediaRequest,
    pub name: SharedString,
    pub size: Option<u64>,
}

#[derive(Clone)]
pub struct Quote {
    pub sender: SharedString,
    pub excerpt: SharedString,
}

#[derive(Clone)]
pub struct Thread {
    pub replies: u32,
    pub latest: Option<Quote>,
}

#[derive(Clone)]
pub struct Reaction {
    pub key: SharedString,
    pub senders: Vec<SharedString>,
    pub own: bool,
}

#[derive(Clone)]
pub struct Message {
    pub id: MessageId,
    pub sender: SharedString,
    pub body: SharedString,
    pub html: Option<SharedString>,
    pub time: SharedString,
    pub notice: bool,
    pub file: bool,
    pub pending: bool,
    pub own: bool,
    pub editable: bool,
    pub can_reply: bool,
    pub edited: bool,
    pub redacted: bool,
    pub reply: Option<Quote>,
    pub thread: Option<Thread>,
    pub can_thread: bool,
    pub reactions: Vec<Reaction>,
    pub sender_avatar: Option<SharedString>,
    pub preview: Option<ImagePreview>,
    pub video: Option<Video>,
    pub attachment: Option<Attachment>,
    pub highlight: bool,
    pub readers: Vec<Member>,
}

impl Message {
    pub fn excerpt(&self) -> SharedString {
        match &self.html {
            Some(html) => excerpt(&plain_text(html)),
            None => excerpt(&self.body),
        }
    }
}

pub fn plain_text(html: &str) -> String {
    const INLINE: [&str; 14] = [
        "a", "b", "strong", "i", "em", "u", "s", "del", "strike", "code", "span", "font", "sub",
        "sup",
    ];
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((before, tag)) = rest.split_once('<') {
        text.push_str(before);
        let (tag, after) = tag.split_once('>').unwrap_or((tag, ""));
        let name = tag.trim_start_matches('/');
        let name = name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        if !INLINE.contains(&name) {
            text.push('\n');
        }
        rest = after;
    }
    text.push_str(rest);
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

pub fn excerpt(body: &str) -> SharedString {
    const MAX: usize = 140;
    let line = body.lines().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or_default().trim();
    match line.char_indices().nth(MAX) {
        Some((end, _)) => format!("{}…", &line[..end]).into(),
        None => line.to_owned().into(),
    }
}

#[derive(Clone)]
pub enum Row {
    LoadOlder,
    Unread,
    Day {
        key: SharedString,
        label: SharedString,
    },
    Message {
        key: SharedString,
        message: Box<Message>,
        leads_group: bool,
        ends_group: bool,
    },
    Album {
        key: SharedString,
        items: Vec<(SharedString, Message)>,
        leads_group: bool,
        ends_group: bool,
    },
}

impl Row {
    pub fn key(&self) -> &str {
        match self {
            Row::LoadOlder => "load-older",
            Row::Unread => "unread",
            Row::Day { key, .. } | Row::Message { key, .. } | Row::Album { key, .. } => key,
        }
    }

    pub fn messages(&self) -> impl Iterator<Item = (&SharedString, &Message)> {
        let (one, many) = match self {
            Row::Message { key, message, .. } => (Some((key, &**message)), &[][..]),
            Row::Album { items, .. } => (None, &items[..]),
            _ => (None, &[][..]),
        };
        one.into_iter()
            .chain(many.iter().map(|(key, message)| (key, message)))
    }

    pub fn group_mut(&mut self) -> Option<(&mut bool, &mut bool)> {
        match self {
            Row::Message {
                leads_group,
                ends_group,
                ..
            }
            | Row::Album {
                leads_group,
                ends_group,
                ..
            } => Some((leads_group, ends_group)),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct Invitation {
    pub id: SharedString,
    pub name: SharedString,
    pub topic: SharedString,
    pub direct: bool,
    pub space: bool,
    pub inviter_name: SharedString,
    pub inviter_id: SharedString,
}
