use gpui_kit::App;

pub fn init(cx: &mut App) -> bool {
    #[cfg(target_os = "macos")]
    return sparkle::init(cx);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cx;
        false
    }
}

#[cfg(target_os = "macos")]
mod sparkle {
    use std::path::Path;
    use std::time::Duration;

    use gpui_kit::App;
    use objc2::msg_send;
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSBundle, NSDate, NSString};
    use workspace::{CheckForUpdates, UpdaterBackend, UpdaterStatus};

    const SPARKLE_LOAD_DELAY: Duration = Duration::from_millis(500);

    struct SparkleBackend {
        started: bool,
        controller: Option<Retained<AnyObject>>,
    }

    impl SparkleBackend {
        fn ensure_started(&mut self) -> Option<&AnyObject> {
            if !self.started {
                self.started = true;
                self.controller = start_sparkle();
            }
            self.controller.as_deref()
        }

        fn updater(&mut self) -> Option<Retained<AnyObject>> {
            let controller = self.ensure_started()?;
            // SAFETY: SPUStandardUpdaterController exposes a readonly `updater` property returning SPUUpdater on the main thread.
            unsafe { msg_send![controller, updater] }
        }
    }

    impl UpdaterBackend for SparkleBackend {
        fn status(&mut self) -> Option<UpdaterStatus> {
            let updater = self.updater()?;
            // SAFETY: SPUUpdater properties are accessed on the main thread as Sparkle requires.
            unsafe {
                let automatically_checks: Bool = msg_send![&updater, automaticallyChecksForUpdates];
                let automatically_downloads: Bool =
                    msg_send![&updater, automaticallyDownloadsUpdates];
                let can_check: Bool = msg_send![&updater, canCheckForUpdates];
                let last_check: Option<Retained<NSDate>> = msg_send![&updater, lastUpdateCheckDate];
                let last_checked_unix_secs =
                    last_check.map(|date| date.timeIntervalSince1970().floor() as i64);
                Some(UpdaterStatus::new(
                    automatically_checks.as_bool(),
                    automatically_downloads.as_bool(),
                    last_checked_unix_secs,
                    can_check.as_bool(),
                ))
            }
        }

        fn check_for_updates(&mut self) -> bool {
            let Some(controller) = self.ensure_started() else {
                return false;
            };
            let sender: Option<&AnyObject> = None;
            // SAFETY: SPUStandardUpdaterController implements `checkForUpdates:` and is invoked on the main thread.
            unsafe {
                let _: () = msg_send![controller, checkForUpdates: sender];
            }
            true
        }

        fn set_automatically_checks(&mut self, enabled: bool) {
            let Some(updater) = self.updater() else {
                return;
            };
            // SAFETY: `setAutomaticallyChecksForUpdates:` is a BOOL setter on SPUUpdater invoked on the main thread.
            unsafe {
                let _: () =
                    msg_send![&updater, setAutomaticallyChecksForUpdates: Bool::new(enabled)];
            }
        }

        fn set_automatically_downloads(&mut self, enabled: bool) {
            let Some(updater) = self.updater() else {
                return;
            };
            // SAFETY: `setAutomaticallyDownloadsUpdates:` is a BOOL setter on SPUUpdater invoked on the main thread.
            unsafe {
                let _: () =
                    msg_send![&updater, setAutomaticallyDownloadsUpdates: Bool::new(enabled)];
            }
        }
    }

    pub(super) fn init(cx: &mut App) -> bool {
        if !sparkle_framework_exists() {
            return false;
        }
        workspace::register_updater(
            SparkleBackend {
                started: false,
                controller: None,
            },
            cx,
        );
        cx.on_action(|_: &CheckForUpdates, cx| {
            workspace::check_for_updates(cx);
        });
        cx.spawn(async move |cx| {
            cx.background_executor().timer(SPARKLE_LOAD_DELAY).await;
            cx.update(|cx| {
                let _ = workspace::updater_status(cx);
            });
        })
        .detach();
        true
    }

    fn sparkle_framework_exists() -> bool {
        let Some(frameworks) = NSBundle::mainBundle().privateFrameworksPath() else {
            return false;
        };
        Path::new(&format!("{frameworks}/Sparkle.framework")).is_dir()
    }

    fn start_sparkle() -> Option<Retained<AnyObject>> {
        let frameworks = NSBundle::mainBundle().privateFrameworksPath()?;
        let path = NSString::from_str(&format!("{frameworks}/Sparkle.framework"));
        let bundle = NSBundle::bundleWithPath(&path)?;
        // SAFETY: loading runs Sparkle's initializers, from the copy that
        // script/bundle-mac embedded and signed with the app.
        if !unsafe { bundle.load() } {
            return None;
        }
        let class = AnyClass::get(c"SPUStandardUpdaterController")?;
        let no_delegate: Option<&AnyObject> = None;
        // SAFETY: matches `-[SPUStandardUpdaterController
        // initWithStartingUpdater:updaterDelegate:userDriverDelegate:]` and
        // `-[SPUUpdater startUpdater:]`, called on the main thread as Sparkle
        // requires: GPUI runs `App` code there.
        unsafe {
            let controller: Allocated<AnyObject> = msg_send![class, alloc];
            let controller: Option<Retained<AnyObject>> = msg_send![
                controller,
                initWithStartingUpdater: Bool::NO,
                updaterDelegate: no_delegate,
                userDriverDelegate: no_delegate
            ];
            let controller = controller?;
            let updater: Option<Retained<AnyObject>> = msg_send![&controller, updater];
            let updater = updater?;
            let no_error: *mut *mut AnyObject = std::ptr::null_mut();
            let started: Bool = msg_send![&updater, startUpdater: no_error];
            started.as_bool().then_some(controller)
        }
    }
}
