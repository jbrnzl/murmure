use std::io::Cursor;
use std::sync::Arc;

use gpui_kit::{Image, ImageFormat, RenderImage, SvgRenderer};
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader, Limits};
use tokio::sync::Semaphore;

const MAX_SOURCE_PIXELS: u64 = 64 << 20;
const MAX_DECODE_ALLOC: u64 = 512 << 20;
const MAX_ANIMATED_SOURCE: usize = 4 << 20;

// A large photo takes hundreds of megabytes while it is decoded.
static DECODES: Semaphore = Semaphore::const_new(2);

#[derive(Clone, Copy)]
pub(super) struct Fit {
    pub side: u32,
    pub bytes: usize,
}

/// Decodes an image, scaled down to fit a square of `fit.side` pixels.
pub(super) async fn render(
    bytes: Vec<u8>,
    fit: Fit,
    renderer: SvgRenderer,
) -> Option<Arc<RenderImage>> {
    let format = format(&bytes)?;
    let _permit = DECODES.acquire().await.ok()?;
    let (width, height) = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    let animated = matches!(format, ImageFormat::Gif | ImageFormat::Webp);
    if width > fit.side || height > fit.side || (animated && bytes.len() > MAX_ANIMATED_SOURCE) {
        return still(&bytes, fit.side);
    }
    let source = Image::from_bytes(format, bytes);
    match source.to_image_data(renderer) {
        Ok(image) if weight(&image) <= fit.bytes => Some(image),
        _ => still(source.bytes(), fit.side),
    }
}

fn still(bytes: &[u8], side: u32) -> Option<Arc<RenderImage>> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if width > side || height > side {
        image = image.thumbnail(side, side);
    }
    image.apply_orientation(orientation);
    let mut pixels = image.into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

pub(super) fn weight(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .filter_map(|frame| image.as_bytes(frame))
        .map(<[u8]>::len)
        .sum()
}

pub(super) fn format(bytes: &[u8]) -> Option<ImageFormat> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(ImageFormat::Png),
        [0xff, 0xd8, 0xff, ..] => Some(ImageFormat::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(ImageFormat::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(ImageFormat::Webp),
        [b'B', b'M', ..] => Some(ImageFormat::Bmp),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(width, height, image::Rgb([200, 40, 10]))
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    fn size(image: &RenderImage) -> (i32, i32) {
        let size = image.size(0);
        (size.width.0, size.height.0)
    }

    #[test]
    fn scales_a_large_image_down() {
        let image = still(&png(3000, 2000), 960).unwrap();
        assert_eq!(size(&image), (960, 640));
        assert_eq!(image.as_bytes(0).unwrap()[..4], [10, 40, 200, 255]);
    }

    #[test]
    fn keeps_a_small_image_as_it_is() {
        let image = still(&png(400, 300), 960).unwrap();
        assert_eq!(size(&image), (400, 300));
    }
}
