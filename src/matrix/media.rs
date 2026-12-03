use std::path::Path;

use anyhow::Result;
use gpui_kit::SharedString;
use matrix_sdk::Client;
use matrix_sdk::attachment::{AttachmentInfo, BaseImageInfo};
use matrix_sdk::media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings};
use matrix_sdk::ruma::api::client::media::get_content_thumbnail::v3::Method;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::{OwnedMxcUri, UInt};
use matrix_sdk_ui::timeline::AttachmentConfig;
use mime_guess::{Mime, mime};
use tokio::sync::Semaphore;
use tokio::sync::mpsc::UnboundedSender;

use super::Event;

// Twice the largest size on screen, for high-density displays.
const AVATAR_SIDE: u32 = 128;
const PREVIEW_WIDTH: u32 = 720;
const PREVIEW_HEIGHT: u32 = 640;

static DOWNLOADS: Semaphore = Semaphore::const_new(6);

#[derive(Clone)]
pub struct MediaRequest {
    pub uri: SharedString,
    pub source: MediaSource,
    pub avatar: bool,
}

impl MediaRequest {
    pub fn avatar(uri: &SharedString) -> Self {
        Self {
            uri: uri.clone(),
            source: MediaSource::Plain(OwnedMxcUri::from(uri.as_ref())),
            avatar: true,
        }
    }

    pub fn preview(source: MediaSource) -> Self {
        let uri = match &source {
            MediaSource::Plain(uri) => uri,
            MediaSource::Encrypted(file) => &file.url,
        };
        Self {
            uri: uri.to_string().into(),
            source,
            avatar: false,
        }
    }
}

// An encrypted image sent without a thumbnail is previewed only when it declares its size.
pub fn attachment_config(path: &Path, mime: &Mime) -> AttachmentConfig {
    let info = (mime.type_() == mime::IMAGE).then(|| {
        let size = std::fs::metadata(path).ok().map(|file| file.len());
        AttachmentInfo::Image(BaseImageInfo {
            size: size.and_then(UInt::new),
            ..Default::default()
        })
    });
    AttachmentConfig {
        info,
        ..Default::default()
    }
}

pub async fn fetch(client: Client, request: MediaRequest, events: UnboundedSender<Event>) {
    let bytes = download(&client, &request).await.ok();
    let _ = events.send(Event::Media {
        uri: request.uri,
        avatar: request.avatar,
        bytes,
    });
}

async fn download(client: &Client, request: &MediaRequest) -> Result<Vec<u8>> {
    let format = match &request.source {
        // The server cannot scale a file it cannot read.
        MediaSource::Encrypted(_) => MediaFormat::File,
        MediaSource::Plain(_) if request.avatar => {
            MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
                Method::Crop,
                AVATAR_SIDE.into(),
                AVATAR_SIDE.into(),
            ))
        }
        MediaSource::Plain(_) => MediaFormat::Thumbnail(MediaThumbnailSettings::new(
            PREVIEW_WIDTH.into(),
            PREVIEW_HEIGHT.into(),
        )),
    };
    let parameters = MediaRequestParameters {
        source: request.source.clone(),
        format,
    };
    let _permit = DOWNLOADS.acquire().await?;
    Ok(client.media().get_media_content(&parameters, true).await?)
}
