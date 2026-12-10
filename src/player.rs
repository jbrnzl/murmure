use std::path::Path;

pub use platform::Player;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Container {
    Mp4,
    QuickTime,
    M4v,
}

impl Container {
    /// `None` for a video this build cannot play, which stays a file to save.
    pub fn of(mime: Option<&str>, name: &str) -> Option<Self> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let extension = Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        match (mime, extension.as_deref()) {
            (Some("video/mp4"), _) | (None, Some("mp4")) => Some(Self::Mp4),
            (Some("video/quicktime"), _) | (None, Some("mov")) => Some(Self::QuickTime),
            (Some("video/x-m4v"), _) | (None, Some("m4v")) => Some(Self::M4v),
            _ => None,
        }
    }

    #[cfg(target_os = "macos")]
    fn uniform_type(self) -> &'static str {
        match self {
            Self::Mp4 => "public.mpeg-4",
            Self::QuickTime => "com.apple.quicktime-movie",
            Self::M4v => "com.apple.m4v-video",
        }
    }
}

/// Copies BGRA pixels out of padded rows, turned clockwise by quarter turns.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn turned(
    source: &[u8],
    stride: usize,
    width: usize,
    height: usize,
    turns: u8,
) -> (Vec<u8>, usize, usize) {
    let mut pixels = Vec::with_capacity(width * height * 4);
    if turns == 0 {
        for row in 0..height {
            pixels.extend_from_slice(&source[row * stride..][..width * 4]);
        }
        return (pixels, width, height);
    }
    let (out_width, out_height) = if turns == 2 {
        (width, height)
    } else {
        (height, width)
    };
    for y in 0..out_height {
        for x in 0..out_width {
            let (from_x, from_y) = match turns {
                1 => (y, height - 1 - x),
                2 => (width - 1 - x, height - 1 - y),
                _ => (width - 1 - y, x),
            };
            pixels.extend_from_slice(&source[from_y * stride + from_x * 4..][..4]);
        }
    }
    (pixels, out_width, out_height)
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::Arc;

    use gpui_kit::RenderImage;
    use image::{Frame, RgbaImage};
    use objc2::encode::{Encode, Encoding, RefEncode};
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
    use objc2::{AnyThread, DefinedClass, MainThreadMarker, class, define_class, msg_send};
    use objc2_foundation::{NSData, NSDictionary, NSNumber, NSRange, NSString, NSURL};

    use super::{Container, turned};

    const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
    const READY: isize = 1;
    const FAILED: isize = 2;
    const READ_ONLY: u64 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Time {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    const EXACT: Time = Time {
        value: 0,
        timescale: 1,
        flags: 1,
        epoch: 0,
    };

    unsafe impl Encode for Time {
        const ENCODING: Encoding = Encoding::Struct(
            "?",
            &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING],
        );
    }

    unsafe impl RefEncode for Time {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Size {
        width: f64,
        height: f64,
    }

    unsafe impl Encode for Size {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Transform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }

    unsafe impl Encode for Transform {
        const ENCODING: Encoding = Encoding::Struct("CGAffineTransform", &[f64::ENCODING; 6]);
    }

    #[repr(C)]
    struct PixelBuffer {
        _opaque: [u8; 0],
    }

    unsafe impl RefEncode for PixelBuffer {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CVBuffer", &[]));
    }

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeVideo: &'static NSString;
    }

    #[link(name = "CoreMedia", kind = "framework")]
    unsafe extern "C" {
        fn CMTimeGetSeconds(time: Time) -> f64;
        fn CMTimeMakeWithSeconds(seconds: f64, timescale: i32) -> Time;
    }

    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        static kCVPixelBufferPixelFormatTypeKey: &'static NSString;
        static kCVPixelBufferWidthKey: &'static NSString;
        static kCVPixelBufferHeightKey: &'static NSString;
        fn CVPixelBufferLockBaseAddress(buffer: *mut PixelBuffer, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(buffer: *mut PixelBuffer, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(buffer: *mut PixelBuffer) -> *const u8;
        fn CVPixelBufferGetBytesPerRow(buffer: *mut PixelBuffer) -> usize;
        fn CVPixelBufferGetWidth(buffer: *mut PixelBuffer) -> usize;
        fn CVPixelBufferGetHeight(buffer: *mut PixelBuffer) -> usize;
        fn CVPixelBufferRelease(buffer: *mut PixelBuffer);
    }

    unsafe extern "C" {
        static _dispatch_main_q: c_void;
    }

    struct Source {
        data: Retained<NSData>,
        kind: Retained<NSString>,
    }

    define_class!(
        // Serves the video from memory: its decrypted bytes never reach the disk.
        #[unsafe(super(NSObject))]
        #[ivars = Source]
        struct Loader;

        impl Loader {
            #[unsafe(method(resourceLoader:shouldWaitForLoadingOfRequestedResource:))]
            fn serve(&self, _loader: &AnyObject, request: &AnyObject) -> bool {
                let Source { data, kind } = self.ivars();
                let length = data.len();
                unsafe {
                    let info: Option<Retained<AnyObject>> =
                        msg_send![request, contentInformationRequest];
                    if let Some(info) = info {
                        let _: () = msg_send![&info, setContentType: &**kind];
                        let _: () = msg_send![&info, setContentLength: length as i64];
                        let _: () = msg_send![&info, setByteRangeAccessSupported: true];
                    }
                    let wanted: Option<Retained<AnyObject>> = msg_send![request, dataRequest];
                    if let Some(wanted) = wanted {
                        let start: i64 = msg_send![&wanted, currentOffset];
                        let count: isize = msg_send![&wanted, requestedLength];
                        let start = (start.max(0) as usize).min(length);
                        let end = start.saturating_add(count.max(0) as usize).min(length);
                        let part = data.subdataWithRange(NSRange::new(start, end - start));
                        let _: () = msg_send![&wanted, respondWithData: &*part];
                    }
                    let _: () = msg_send![request, finishLoading];
                }
                true
            }
        }

        unsafe impl NSObjectProtocol for Loader {}
    );

    impl Loader {
        fn new(bytes: Vec<u8>, container: Container) -> Retained<Self> {
            let this = Self::alloc().set_ivars(Source {
                data: NSData::from_vec(bytes),
                kind: NSString::from_str(container.uniform_type()),
            });
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct Player {
        player: Retained<AnyObject>,
        item: Retained<AnyObject>,
        output: Option<Retained<AnyObject>>,
        // The asset holds its loader weakly.
        _loader: Retained<Loader>,
        side: u32,
        turns: u8,
        paused: bool,
    }

    impl Player {
        /// Starts playing; frames are at most `side` pixels on their longest side.
        pub fn new(bytes: Vec<u8>, container: Container, side: u32) -> Option<Self> {
            MainThreadMarker::new()?;
            let loader = Loader::new(bytes, container);
            // A scheme the system cannot load by itself, so that it asks the loader.
            let url = NSURL::URLWithString(&NSString::from_str("murmure-video://memory/video"))?;
            let (player, item) = unsafe {
                let asset: Retained<AnyObject> = msg_send![
                    class!(AVURLAsset),
                    URLAssetWithURL: &*url,
                    options: ptr::null::<AnyObject>(),
                ];
                let resources: Retained<AnyObject> = msg_send![&asset, resourceLoader];
                let queue = (&raw const _dispatch_main_q).cast::<AnyObject>();
                let _: () = msg_send![&resources, setDelegate: &*loader, queue: queue];
                let item: Retained<AnyObject> =
                    msg_send![class!(AVPlayerItem), playerItemWithAsset: &*asset];
                let player: Retained<AnyObject> =
                    msg_send![class!(AVPlayer), playerWithPlayerItem: &*item];
                let _: () = msg_send![&player, play];
                (player, item)
            };
            Some(Self {
                player,
                item,
                output: None,
                _loader: loader,
                side,
                turns: 0,
                paused: false,
            })
        }

        pub fn paused(&self) -> bool {
            self.paused
        }

        pub fn set_paused(&mut self, paused: bool) {
            self.paused = paused;
            unsafe {
                if paused {
                    let _: () = msg_send![&self.player, pause];
                } else {
                    let _: () = msg_send![&self.player, play];
                }
            }
        }

        pub fn set_muted(&mut self, muted: bool) {
            unsafe {
                let _: () = msg_send![&self.player, setMuted: muted];
            }
        }

        pub fn position(&self) -> f64 {
            unsafe { CMTimeGetSeconds(msg_send![&self.player, currentTime]) }
        }

        /// `None` until the video is read far enough to know it.
        pub fn duration(&self) -> Option<f64> {
            let seconds = unsafe { CMTimeGetSeconds(msg_send![&self.item, duration]) };
            (seconds.is_finite() && seconds > 0.).then_some(seconds)
        }

        pub fn seek(&mut self, seconds: f64) {
            unsafe {
                let _: () = msg_send![
                    &self.player,
                    seekToTime: CMTimeMakeWithSeconds(seconds, 600),
                    toleranceBefore: EXACT,
                    toleranceAfter: EXACT,
                ];
            }
        }

        pub fn failed(&self) -> bool {
            let status: isize = unsafe { msg_send![&self.item, status] };
            status == FAILED
        }

        pub fn ended(&self) -> bool {
            let rate: f32 = unsafe { msg_send![&self.player, rate] };
            !self.paused
                && rate == 0.
                && self
                    .duration()
                    .is_some_and(|duration| self.position() >= duration - 0.1)
        }

        /// The frame to show now, when it is another one than at the last call.
        pub fn frame(&mut self) -> Option<Arc<RenderImage>> {
            if self.output.is_none() {
                self.attach()?;
            }
            let output = self.output.as_ref()?;
            unsafe {
                let now: Time = msg_send![&self.player, currentTime];
                let fresh: bool = msg_send![output, hasNewPixelBufferForItemTime: now];
                if !fresh {
                    return None;
                }
                let buffer: *mut PixelBuffer = msg_send![
                    output,
                    copyPixelBufferForItemTime: now,
                    itemTimeForDisplay: ptr::null_mut::<Time>(),
                ];
                if buffer.is_null() {
                    return None;
                }
                let image = image(buffer, self.turns);
                CVPixelBufferRelease(buffer);
                image
            }
        }

        // The size and the orientation of the frames are known once the video is ready.
        fn attach(&mut self) -> Option<()> {
            unsafe {
                let status: isize = msg_send![&self.item, status];
                if status != READY {
                    return None;
                }
                let track = video_track(&self.item)?;
                let natural: Size = msg_send![&track, naturalSize];
                let turn: Transform = msg_send![&track, preferredTransform];
                self.turns = match (turn.a.round() as i8, turn.b.round() as i8) {
                    (0, 1) => 1,
                    (-1, 0) => 2,
                    (0, -1) => 3,
                    _ => 0,
                };
                let (width, height) = (natural.width.abs(), natural.height.abs());
                let scale = (f64::from(self.side) / width.max(height)).min(1.);
                let even = |length: f64| ((length * scale / 2.).round() as u32).max(1) * 2;
                let attributes = NSDictionary::from_slices(
                    &[
                        kCVPixelBufferPixelFormatTypeKey,
                        kCVPixelBufferWidthKey,
                        kCVPixelBufferHeightKey,
                    ],
                    &[
                        &*NSNumber::new_u32(BGRA),
                        &*NSNumber::new_u32(even(width)),
                        &*NSNumber::new_u32(even(height)),
                    ],
                );
                let output: Allocated<AnyObject> =
                    msg_send![class!(AVPlayerItemVideoOutput), alloc];
                let output: Retained<AnyObject> =
                    msg_send![output, initWithPixelBufferAttributes: &*attributes];
                let _: () = msg_send![&self.item, addOutput: &*output];
                self.output = Some(output);
            }
            Some(())
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            unsafe {
                let _: () = msg_send![&self.player, pause];
            }
        }
    }

    unsafe fn video_track(item: &AnyObject) -> Option<Retained<AnyObject>> {
        unsafe {
            let tracks: Retained<AnyObject> = msg_send![item, tracks];
            let count: usize = msg_send![&tracks, count];
            (0..count).find_map(|index| {
                let track: Retained<AnyObject> = msg_send![&tracks, objectAtIndex: index];
                let track: Option<Retained<AnyObject>> = msg_send![&track, assetTrack];
                let track = track?;
                let kind: Retained<NSString> = msg_send![&track, mediaType];
                (&*kind == AVMediaTypeVideo).then_some(track)
            })
        }
    }

    unsafe fn image(buffer: *mut PixelBuffer, turns: u8) -> Option<Arc<RenderImage>> {
        let (pixels, width, height) = unsafe {
            CVPixelBufferLockBaseAddress(buffer, READ_ONLY);
            let base = CVPixelBufferGetBaseAddress(buffer);
            let stride = CVPixelBufferGetBytesPerRow(buffer);
            let width = CVPixelBufferGetWidth(buffer);
            let height = CVPixelBufferGetHeight(buffer);
            let copied = (!base.is_null() && width > 0 && height > 0).then(|| {
                let length = stride * (height - 1) + width * 4;
                turned(
                    std::slice::from_raw_parts(base, length),
                    stride,
                    width,
                    height,
                    turns,
                )
            });
            CVPixelBufferUnlockBaseAddress(buffer, READ_ONLY);
            copied?
        };
        let pixels = RgbaImage::from_raw(width as u32, height as u32, pixels)?;
        Some(Arc::new(RenderImage::new([Frame::new(pixels)])))
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use std::sync::Arc;

    use gpui_kit::RenderImage;

    use super::Container;

    pub struct Player;

    impl Player {
        pub fn new(_bytes: Vec<u8>, _container: Container, _side: u32) -> Option<Self> {
            None
        }

        pub fn paused(&self) -> bool {
            true
        }

        pub fn set_paused(&mut self, _paused: bool) {}

        pub fn set_muted(&mut self, _muted: bool) {}

        pub fn position(&self) -> f64 {
            0.
        }

        pub fn duration(&self) -> Option<f64> {
            None
        }

        pub fn seek(&mut self, _seconds: f64) {}

        pub fn failed(&self) -> bool {
            true
        }

        pub fn ended(&self) -> bool {
            true
        }

        pub fn frame(&mut self) -> Option<Arc<RenderImage>> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Container, turned};

    // Two pixels side by side, in rows padded to twelve bytes.
    const SOURCE: [u8; 12] = [1, 1, 1, 1, 2, 2, 2, 2, 0, 0, 0, 0];

    #[test]
    fn copies_rows_without_their_padding() {
        assert_eq!(turned(&SOURCE, 12, 2, 1, 0), (SOURCE[..8].to_vec(), 2, 1));
    }

    #[test]
    fn turns_a_frame_by_quarters() {
        let first_then_second = SOURCE[..8].to_vec();
        let second_then_first = vec![2, 2, 2, 2, 1, 1, 1, 1];
        assert_eq!(turned(&SOURCE, 12, 2, 1, 1), (first_then_second, 1, 2));
        assert_eq!(
            turned(&SOURCE, 12, 2, 1, 2),
            (second_then_first.clone(), 2, 1)
        );
        assert_eq!(turned(&SOURCE, 12, 2, 1, 3), (second_then_first, 1, 2));
    }

    #[test]
    fn plays_only_what_the_system_decodes() {
        let playable = cfg!(target_os = "macos");
        assert_eq!(Container::of(Some("video/mp4"), "clip").is_some(), playable);
        assert_eq!(Container::of(None, "Clip.MOV").is_some(), playable);
        assert_eq!(Container::of(Some("video/webm"), "clip.mp4"), None);
    }
}
