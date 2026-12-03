use std::collections::HashSet;

use gpui_kit::SharedString;

use crate::matrix::MediaRequest;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Favourites,
    People,
    Rooms,
}

impl Section {
    pub const LISTED: [Section; 2] = [Section::People, Section::Rooms];

    pub fn label(self) -> &'static str {
        match self {
            Section::Favourites => "Favourites",
            Section::People => "People",
            Section::Rooms => "Rooms",
        }
    }
}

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

#[derive(Clone)]
pub struct Room {
    pub id: SharedString,
    pub name: SharedString,
    pub subtitle: SharedString,
    pub section: Section,
    pub direct: bool,
    pub encrypted: bool,
    pub unread: u64,
    pub highlight: bool,
    pub avatar: Option<SharedString>,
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
pub struct Message {
    pub sender: SharedString,
    pub body: SharedString,
    pub time: SharedString,
    pub notice: bool,
    pub file: bool,
    pub pending: bool,
    pub sender_avatar: Option<SharedString>,
    pub preview: Option<ImagePreview>,
}

#[derive(Clone)]
pub enum Row {
    LoadOlder,
    Day {
        key: SharedString,
        label: SharedString,
    },
    Message {
        key: SharedString,
        message: Message,
        leads_group: bool,
    },
}

impl Row {
    pub fn key(&self) -> &str {
        match self {
            Row::LoadOlder => "load-older",
            Row::Day { key, .. } | Row::Message { key, .. } => key,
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
