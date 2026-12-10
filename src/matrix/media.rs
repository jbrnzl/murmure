use std::io::{BufRead, Cursor, Seek};
use std::path::{Path, PathBuf};

use anyhow::Result;
use gpui_kit::SharedString;
use image::metadata::Orientation;
use image::{ImageDecoder as _, ImageReader};
use matrix_sdk::Client;
use matrix_sdk::attachment::{AttachmentInfo, BaseImageInfo};
use matrix_sdk::media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings};
use matrix_sdk::ruma::api::client::media::get_content_thumbnail::v3::Method;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::{OwnedMxcUri, UInt};
use matrix_sdk_ui::timeline::{AttachmentConfig, AttachmentSource, Timeline};
use mime_guess::mime;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::UnboundedSender;

use super::Event;

// Twice the largest size on screen, for high-density displays.
const AVATAR_SIDE: u32 = 128;
const PREVIEW_WIDTH: u32 = 720;
const PREVIEW_HEIGHT: u32 = 640;

static DOWNLOADS: Semaphore = Semaphore::const_new(6);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Avatar,
    Preview,
    Full,
    Video,
}

#[derive(Clone)]
pub struct MediaRequest {
    pub uri: SharedString,
    pub source: MediaSource,
    pub kind: MediaKind,
}

impl MediaRequest {
    pub fn avatar(uri: &SharedString) -> Self {
        Self {
            uri: uri.clone(),
            source: MediaSource::Plain(OwnedMxcUri::from(uri.as_ref())),
            kind: MediaKind::Avatar,
        }
    }

    pub fn preview(source: MediaSource) -> Self {
        Self::new(source, MediaKind::Preview)
    }

    pub fn full(source: MediaSource) -> Self {
        Self::new(source, MediaKind::Full)
    }

    pub fn video(&self) -> Self {
        Self {
            kind: MediaKind::Video,
            ..self.clone()
        }
    }

    fn new(source: MediaSource, kind: MediaKind) -> Self {
        let uri = match &source {
            MediaSource::Plain(uri) => uri,
            MediaSource::Encrypted(file) => &file.url,
        };
        Self {
            uri: uri.to_string().into(),
            source,
            kind,
        }
    }
}

pub enum Upload {
    File(PathBuf),
    Data { name: String, bytes: Vec<u8> },
}

pub async fn send(timeline: &Timeline, upload: Upload) -> Result<()> {
    let name = match &upload {
        Upload::File(path) => path.as_path(),
        Upload::Data { name, .. } => Path::new(name),
    };
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    let info = (mime.type_() == mime::IMAGE).then(|| AttachmentInfo::Image(image_info(&upload)));
    let config = AttachmentConfig {
        info,
        ..Default::default()
    };
    let source = match upload {
        Upload::File(path) => AttachmentSource::File(path),
        Upload::Data { name, bytes } => AttachmentSource::Data {
            bytes,
            filename: name,
        },
    };
    timeline
        .send_attachment(source, mime, config)
        .use_send_queue()
        .await?;
    Ok(())
}

// An encrypted image sent without a thumbnail is previewed only when it declares its size.
fn image_info(upload: &Upload) -> BaseImageInfo {
    let (size, dimensions) = match upload {
        Upload::File(path) => (
            std::fs::metadata(path).ok().map(|file| file.len()),
            ImageReader::open(path).ok().and_then(dimensions),
        ),
        Upload::Data { bytes, .. } => (
            Some(bytes.len() as u64),
            dimensions(ImageReader::new(Cursor::new(bytes))),
        ),
    };
    BaseImageInfo {
        size: size.and_then(UInt::new),
        width: dimensions.map(|(width, _)| width.into()),
        height: dimensions.map(|(_, height)| height.into()),
        ..Default::default()
    }
}

fn dimensions<R: BufRead + Seek>(reader: ImageReader<R>) -> Option<(u32, u32)> {
    let mut decoder = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let turned = matches!(
        decoder.orientation().ok()?,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    Some(if turned {
        (height, width)
    } else {
        (width, height)
    })
}

pub async fn fetch(client: Client, request: MediaRequest, events: UnboundedSender<Event>) {
    let format = match (&request.source, request.kind) {
        (MediaSource::Plain(_), MediaKind::Avatar) => {
            MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
                Method::Crop,
                AVATAR_SIDE.into(),
                AVATAR_SIDE.into(),
            ))
        }
        (MediaSource::Plain(_), MediaKind::Preview) => MediaFormat::Thumbnail(
            MediaThumbnailSettings::new(PREVIEW_WIDTH.into(), PREVIEW_HEIGHT.into()),
        ),
        // The server cannot scale a file it cannot read.
        _ => MediaFormat::File,
    };
    let bytes = download(&client, request.source, format).await.ok();
    let _ = events.send(Event::Media {
        uri: request.uri,
        kind: request.kind,
        bytes,
    });
}

pub async fn save(
    client: Client,
    source: MediaSource,
    path: PathBuf,
    events: UnboundedSender<Event>,
) {
    let saved = async {
        let bytes = download(&client, source, MediaFormat::File).await?;
        tokio::task::spawn_blocking(move || std::fs::write(path, bytes)).await??;
        anyhow::Ok(())
    };
    let _ = events.send(match saved.await {
        Ok(()) => Event::Saved,
        Err(error) => Event::Error(format!("Could not save the file: {error:#}")),
    });
}

async fn download(client: &Client, source: MediaSource, format: MediaFormat) -> Result<Vec<u8>> {
    let parameters = MediaRequestParameters { source, format };
    let _permit = DOWNLOADS.acquire().await?;
    Ok(client.media().get_media_content(&parameters, true).await?)
}
