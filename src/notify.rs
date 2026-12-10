#[cfg(target_os = "macos")]
mod platform {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::Bool;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};
    use tokio::sync::oneshot;

    use crate::flavor;

    pub fn set_badge(count: usize) {
        static SHOWN: AtomicUsize = AtomicUsize::new(0);
        let Some(main_thread) = MainThreadMarker::new() else {
            return;
        };
        if SHOWN.swap(count, Ordering::Relaxed) == count {
            return;
        }
        let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
        NSApplication::sharedApplication(main_thread)
            .dockTile()
            .setBadgeLabel(label.as_deref());
    }

    /// The bundle's own icon is the dark one; a bundle without a light one keeps it.
    pub fn set_icon(light: bool) {
        let Some(main_thread) = MainThreadMarker::new() else {
            return;
        };
        let image = light
            .then(|| NSImage::imageNamed(&NSString::from_str("AppIconLight")))
            .flatten();
        unsafe {
            NSApplication::sharedApplication(main_thread).setApplicationIconImage(image.as_deref())
        };
    }

    /// Answers whether notifications are allowed; macOS asks the user while that is undecided.
    ///
    /// gpui asks for banners and sounds only, and macOS hides the Dock badge of an app
    /// that was not allowed badges.
    pub fn authorize() -> Option<oneshot::Receiver<bool>> {
        // UserNotifications aborts outside an app bundle.
        NSBundle::mainBundle().bundleIdentifier()?;
        let (answer, allowed) = oneshot::channel();
        let answer = Mutex::new(Some(answer));
        // The first call can wait for the notification service.
        std::thread::spawn(move || {
            autoreleasepool(|_| {
                let answered = RcBlock::new(move |granted: Bool, _: *mut NSError| {
                    if let Some(answer) = answer.lock().unwrap().take() {
                        let _ = answer.send(granted.as_bool());
                    }
                });
                UNUserNotificationCenter::currentNotificationCenter()
                    .requestAuthorizationWithOptions_completionHandler(
                        UNAuthorizationOptions::Alert
                            | UNAuthorizationOptions::Sound
                            | UNAuthorizationOptions::Badge,
                        &answered,
                    );
            });
        });
        Some(allowed)
    }

    pub fn settings_url() -> String {
        format!(
            "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={}",
            flavor::APP_ID
        )
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use tokio::sync::oneshot;

    pub fn set_badge(_count: usize) {}

    pub fn set_icon(_light: bool) {}

    pub fn authorize() -> Option<oneshot::Receiver<bool>> {
        None
    }

    pub fn settings_url() -> String {
        String::new()
    }
}

pub use platform::{authorize, set_badge, set_icon, settings_url};
