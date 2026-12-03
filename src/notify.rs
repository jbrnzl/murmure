#[cfg(target_os = "macos")]
mod platform {
    use std::sync::Once;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::Bool;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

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

    /// gpui asks for banners and sounds only, and macOS hides the Dock badge of an app
    /// that was not allowed badges.
    pub fn request_permission() {
        static ASKED: Once = Once::new();
        ASKED.call_once(|| {
            // UserNotifications aborts outside an app bundle.
            if NSBundle::mainBundle().bundleIdentifier().is_none() {
                return;
            }
            // The first call can wait for the notification service.
            std::thread::spawn(|| {
                autoreleasepool(|_| {
                    let answered = RcBlock::new(|_: Bool, _: *mut NSError| {});
                    UNUserNotificationCenter::currentNotificationCenter()
                        .requestAuthorizationWithOptions_completionHandler(
                            UNAuthorizationOptions::Alert
                                | UNAuthorizationOptions::Sound
                                | UNAuthorizationOptions::Badge,
                            &answered,
                        );
                });
            });
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    pub fn set_badge(_count: usize) {}

    pub fn request_permission() {}
}

pub use platform::{request_permission, set_badge};
