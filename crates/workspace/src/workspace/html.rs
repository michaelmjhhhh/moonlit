use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, Context, FocusHandle, Focusable, IntoElement, ParentElement as _, Render, Styled as _,
    Window, div,
};

#[cfg(target_os = "macos")]
use std::cell::{Cell, RefCell};
#[cfg(target_os = "macos")]
use std::ptr::NonNull;
#[cfg(target_os = "macos")]
use std::sync::OnceLock;
#[cfg(target_os = "macos")]
use std::time::Duration;

#[cfg(target_os = "macos")]
use gpui_kit::{NativeView, Task};

#[cfg(target_os = "macos")]
const LIVE_RELOAD_DEBOUNCE: Duration = Duration::from_millis(180);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavDecision {
    Allow,
    OpenExternal,
    Cancel,
}

pub(super) fn allowed_read_root(file_path: &Path, workspace_folder: Option<&Path>) -> PathBuf {
    let canonical_file =
        std::fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    if let Some(folder) = workspace_folder {
        let canonical_folder =
            std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        if canonical_file.starts_with(&canonical_folder) {
            return canonical_folder;
        }
    }
    canonical_file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or(canonical_file)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
    }
    normalized
}

fn is_within_allowed_root(target: &Path, allowed_root: Option<&Path>) -> bool {
    let Some(root) = allowed_root else {
        return false;
    };
    let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| normalize_path(root));
    let canonical_target = std::fs::canonicalize(target).unwrap_or_else(|_| normalize_path(target));
    canonical_target.starts_with(&canonical_root)
}

fn navigation_decision(
    url_str: &str,
    is_main_frame: bool,
    is_link_activated: bool,
    allowed_root: Option<&Path>,
) -> NavDecision {
    let base = url_str.split('#').next().unwrap_or(url_str);
    if base.eq_ignore_ascii_case("about:blank") || base.eq_ignore_ascii_case("about:srcdoc") {
        return NavDecision::Allow;
    }
    let Ok(parsed) = url::Url::parse(url_str) else {
        return NavDecision::Cancel;
    };
    match parsed.scheme() {
        "data" | "blob" => NavDecision::Allow,
        "file" => match parsed.to_file_path() {
            Ok(path) if is_within_allowed_root(&path, allowed_root) => NavDecision::Allow,
            _ => NavDecision::Cancel,
        },
        "http" | "https" => {
            if is_link_activated {
                NavDecision::OpenExternal
            } else if is_main_frame {
                NavDecision::Cancel
            } else {
                NavDecision::Allow
            }
        }
        "mailto" => {
            if is_link_activated {
                NavDecision::OpenExternal
            } else {
                NavDecision::Cancel
            }
        }
        _ => NavDecision::Cancel,
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use block2::Block;
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
    use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSView, NSWorkspace,
    };
    use objc2_foundation::{NSBundle, NSPoint, NSRect, NSSize, NSString, NSURL};

    struct WebKitClasses {
        config: &'static AnyClass,
        data_store: &'static AnyClass,
        web_view: &'static AnyClass,
    }

    static WEBKIT: OnceLock<Option<WebKitClasses>> = OnceLock::new();

    fn webkit_classes() -> Option<&'static WebKitClasses> {
        WEBKIT
            .get_or_init(|| {
                let path = NSString::from_str("/System/Library/Frameworks/WebKit.framework");
                let bundle = NSBundle::bundleWithPath(&path)?;
                // SAFETY: System framework path; loading registers WKWebView classes on the main thread.
                if !unsafe { bundle.load() } {
                    return None;
                }
                Some(WebKitClasses {
                    config: AnyClass::get(c"WKWebViewConfiguration")?,
                    data_store: AnyClass::get(c"WKWebsiteDataStore")?,
                    web_view: AnyClass::get(c"WKWebView")?,
                })
            })
            .as_ref()
    }

    pub(super) struct DelegateState {
        pub(super) allowed_root: Option<PathBuf>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "MoonlitHtmlNavigationDelegate"]
        #[ivars = RefCell<DelegateState>]
        pub(super) struct HtmlDelegate;

        unsafe impl NSObjectProtocol for HtmlDelegate {}

        impl HtmlDelegate {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            fn decide_policy(
                &self,
                _web_view: *mut AnyObject,
                action: *mut AnyObject,
                decision_handler: *mut AnyObject,
            ) {
                const WK_NAVIGATION_ACTION_POLICY_CANCEL: isize = 0;
                const WK_NAVIGATION_ACTION_POLICY_ALLOW: isize = 1;
                const WK_NAVIGATION_TYPE_LINK_ACTIVATED: isize = 0;

                // SAFETY: WebKit invokes this delegate on the main thread with a live
                // WKNavigationAction and a `void (^)(WKNavigationActionPolicy)` block.
                let decision = unsafe {
                    let request: *mut AnyObject = msg_send![action, request];
                    let url_obj: *mut NSURL = msg_send![request, URL];
                    let nav_type: isize = msg_send![action, navigationType];
                    let target_frame: *mut AnyObject = msg_send![action, targetFrame];
                    let is_main_frame = if target_frame.is_null() {
                        true
                    } else {
                        let main: Bool = msg_send![target_frame, isMainFrame];
                        main.as_bool()
                    };
                    let url_str = url_obj
                        .as_ref()
                        .and_then(|u| u.absoluteString())
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    let allowed_root = self.ivars().borrow().allowed_root.clone();
                    let decision = navigation_decision(
                        &url_str,
                        is_main_frame,
                        nav_type == WK_NAVIGATION_TYPE_LINK_ACTIVATED,
                        allowed_root.as_deref(),
                    );
                    if decision == NavDecision::OpenExternal
                        && let Some(url) = url_obj.as_ref()
                    {
                        NSWorkspace::sharedWorkspace().openURL(url);
                    }
                    decision
                };

                let policy = match decision {
                    NavDecision::Allow => WK_NAVIGATION_ACTION_POLICY_ALLOW,
                    NavDecision::OpenExternal | NavDecision::Cancel => {
                        WK_NAVIGATION_ACTION_POLICY_CANCEL
                    }
                };
                // SAFETY: `decision_handler` is an Objective-C block taking one `NSInteger`.
                unsafe {
                    let handler = &*decision_handler.cast::<Block<dyn Fn(isize)>>();
                    handler.call((policy,));
                }
            }

            #[unsafe(method(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
            fn create_web_view(
                &self,
                _web_view: *mut AnyObject,
                _configuration: *mut AnyObject,
                action: *mut AnyObject,
                _features: *mut AnyObject,
            ) -> *mut AnyObject {
                const WK_NAVIGATION_TYPE_LINK_ACTIVATED: isize = 0;

                // SAFETY: `action` is a live WKNavigationAction on the main thread.
                unsafe {
                    let nav_type: isize = msg_send![action, navigationType];
                    if nav_type != WK_NAVIGATION_TYPE_LINK_ACTIVATED {
                        return std::ptr::null_mut();
                    }
                    let request: *mut AnyObject = msg_send![action, request];
                    let url_obj: *mut NSURL = msg_send![request, URL];
                    if let Some(url) = url_obj.as_ref()
                        && let Some(url_str) = url.absoluteString()
                        && let Ok(parsed) = url::Url::parse(&url_str.to_string())
                        && matches!(parsed.scheme(), "http" | "https" | "mailto")
                    {
                        NSWorkspace::sharedWorkspace().openURL(url);
                    }
                }
                std::ptr::null_mut()
            }
        }
    );

    impl HtmlDelegate {
        pub(super) fn new(mtm: MainThreadMarker, allowed_root: Option<PathBuf>) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(RefCell::new(DelegateState { allowed_root }));
            // SAFETY: Standard NSObject initialization.
            unsafe { msg_send![super(this), init] }
        }

        pub(super) fn set_allowed_root(&self, allowed_root: Option<PathBuf>) {
            self.ivars().borrow_mut().allowed_root = allowed_root;
        }
    }

    pub(super) struct PlatformHtmlView {
        pub(super) native_view: NativeView,
        web_view: Retained<NSView>,
        delegate: Retained<HtmlDelegate>,
        last_dark: Cell<Option<bool>>,
    }

    impl PlatformHtmlView {
        pub(super) fn new(
            allowed_root: Option<PathBuf>,
            window: &mut Window,
            cx: &mut App,
        ) -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let classes = webkit_classes()?;

            // SAFETY: Invoked on the main thread using verified system WebKit classes.
            let (web_view, delegate) = unsafe {
                let config: Option<Retained<AnyObject>> = msg_send![classes.config, new];
                let config = config?;
                let data_store: Option<Retained<AnyObject>> =
                    msg_send![classes.data_store, nonPersistentDataStore];
                let data_store = data_store?;
                let _: () = msg_send![&config, setWebsiteDataStore: &*data_store];

                let responds_airplay: Bool = msg_send![
                    &config,
                    respondsToSelector: sel!(setAllowsAirPlayForMediaPlayback:)
                ];
                if responds_airplay.as_bool() {
                    let _: () = msg_send![&config, setAllowsAirPlayForMediaPlayback: Bool::NO];
                }

                let preferences: Option<Retained<AnyObject>> = msg_send![&config, preferences];
                let preferences = preferences?;
                let _: () =
                    msg_send![&preferences, setJavaScriptCanOpenWindowsAutomatically: Bool::NO];

                let webpage_prefs: Option<Retained<AnyObject>> =
                    msg_send![&config, defaultWebpagePreferences];
                if let Some(webpage_prefs) = webpage_prefs {
                    let responds_js: Bool = msg_send![
                        &webpage_prefs,
                        respondsToSelector: sel!(setAllowsContentJavaScript:)
                    ];
                    if responds_js.as_bool() {
                        let _: () =
                            msg_send![&webpage_prefs, setAllowsContentJavaScript: Bool::YES];
                    }
                }

                let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1., 1.));
                let alloc: Allocated<NSView> = msg_send![classes.web_view, alloc];
                let web_view: Option<Retained<NSView>> =
                    msg_send![alloc, initWithFrame: frame, configuration: &*config];
                let web_view = web_view?;

                let delegate = HtmlDelegate::new(mtm, allowed_root);
                let _: () = msg_send![&web_view, setNavigationDelegate: Some(&*delegate)];
                let _: () = msg_send![&web_view, setUIDelegate: Some(&*delegate)];
                (web_view, delegate)
            };

            let raw_view = NonNull::new(Retained::as_ptr(&web_view).cast_mut().cast())?;
            // SAFETY: `web_view` is a live `WKWebView` (`NSView` subclass) with no superview.
            let native_view = unsafe { NativeView::new(raw_view, window, cx).ok()? };
            reserve_workspace_actions(&native_view);

            Some(Self {
                native_view,
                web_view,
                delegate,
                last_dark: Cell::new(None),
            })
        }

        pub(super) fn load_file(&self, file_path: &Path, allowed_root: &Path) {
            let canonical_file =
                std::fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
            let canonical_root =
                std::fs::canonicalize(allowed_root).unwrap_or_else(|_| allowed_root.to_path_buf());
            self.delegate.set_allowed_root(Some(canonical_root.clone()));
            let file_str = NSString::from_str(&canonical_file.to_string_lossy());
            let root_str = NSString::from_str(&canonical_root.to_string_lossy());
            let file_url = NSURL::fileURLWithPath(&file_str);
            let root_url = NSURL::fileURLWithPath_isDirectory(&root_str, true);
            // SAFETY: `web_view` is a live `WKWebView` on the main thread.
            unsafe {
                let _: *mut AnyObject = msg_send![
                    &self.web_view,
                    loadFileURL: &*file_url,
                    allowingReadAccessToURL: &*root_url
                ];
            }
        }

        pub(super) fn set_allowed_root(&self, allowed_root: Option<PathBuf>) {
            self.delegate.set_allowed_root(allowed_root);
        }

        pub(super) fn load_html_string(&self, html: &str, base_path: Option<&Path>) {
            let html_str = NSString::from_str(html);
            let base_url = base_path.map(|path| {
                let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                let path_str = NSString::from_str(&canonical.to_string_lossy());
                NSURL::fileURLWithPath(&path_str)
            });
            // SAFETY: `web_view` is a live `WKWebView` on the main thread.
            unsafe {
                let _: *mut AnyObject = msg_send![
                    &self.web_view,
                    loadHTMLString: &*html_str,
                    baseURL: base_url.as_deref()
                ];
            }
        }

        pub(super) fn sync_appearance(&self, dark: bool) {
            if self.last_dark.get() == Some(dark) {
                return;
            }
            self.last_dark.set(Some(dark));
            // SAFETY: `NSAppearanceNameDarkAqua` and `NSAppearanceNameAqua` are system constants.
            let appearance = unsafe {
                let name = if dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                };
                NSAppearance::appearanceNamed(name)
            };
            // SAFETY: `web_view` is a live `NSView` on the main thread.
            unsafe {
                let _: () = msg_send![&self.web_view, setAppearance: appearance.as_deref()];
            }
        }
    }

    impl Drop for PlatformHtmlView {
        fn drop(&mut self) {
            // SAFETY: Detach delegates and stop loading on the main thread before `NativeView`
            // removes and releases the `WKWebView`.
            unsafe {
                let _: () = msg_send![&self.web_view, stopLoading];
                let nil: Option<&AnyObject> = None;
                let _: () = msg_send![&self.web_view, setNavigationDelegate: nil];
                let _: () = msg_send![&self.web_view, setUIDelegate: nil];
            }
        }
    }

    fn reserve_workspace_actions(view: &NativeView) {
        use super::super::{
            CloseTab, CloseWindow, FocusLeftPane, FocusRightPane, GoBack, GoForward, NewBoard,
            NewFile, NewFolder, NewTab, NextTab, Open, OpenFolder, OpenSettings, PreviousTab,
            QuickOpen, Quit, ReopenClosedTab, Save, SaveAs, ShowChanges, ShowEditor, ShowFiles,
            ShowOutline, ShowPreview, ShowSearch, ShowSplit, SplitLeft, SplitRight, SwitchFolder,
            ToggleHome, ToggleSidebar, ToggleTheme,
        };
        view.reserve_action::<Quit>();
        view.reserve_action::<QuickOpen>();
        view.reserve_action::<SwitchFolder>();
        view.reserve_action::<ToggleSidebar>();
        view.reserve_action::<ToggleHome>();
        view.reserve_action::<OpenSettings>();
        view.reserve_action::<ShowEditor>();
        view.reserve_action::<ShowSplit>();
        view.reserve_action::<ShowPreview>();
        view.reserve_action::<NewTab>();
        view.reserve_action::<CloseTab>();
        view.reserve_action::<ReopenClosedTab>();
        view.reserve_action::<NextTab>();
        view.reserve_action::<PreviousTab>();
        view.reserve_action::<CloseWindow>();
        view.reserve_action::<Save>();
        view.reserve_action::<SaveAs>();
        view.reserve_action::<Open>();
        view.reserve_action::<OpenFolder>();
        view.reserve_action::<NewFile>();
        view.reserve_action::<NewBoard>();
        view.reserve_action::<NewFolder>();
        view.reserve_action::<GoBack>();
        view.reserve_action::<GoForward>();
        view.reserve_action::<ToggleTheme>();
        view.reserve_action::<SplitRight>();
        view.reserve_action::<SplitLeft>();
        view.reserve_action::<FocusLeftPane>();
        view.reserve_action::<FocusRightPane>();
        view.reserve_action::<ShowSearch>();
        view.reserve_action::<ShowOutline>();
        view.reserve_action::<ShowChanges>();
        view.reserve_action::<ShowFiles>();
    }
}

pub(super) struct HtmlView {
    path: Option<PathBuf>,
    allowed_root: Option<PathBuf>,
    pub(super) focus: FocusHandle,
    #[cfg(target_os = "macos")]
    platform: Option<mac::PlatformHtmlView>,
    #[cfg(target_os = "macos")]
    loaded_source: Option<Arc<str>>,
    #[cfg(target_os = "macos")]
    pending_reload: Option<Task<()>>,
}

impl HtmlView {
    pub(super) fn new(
        path: Option<PathBuf>,
        workspace_folder: Option<&Path>,
        initial_source: Arc<str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let allowed_root = path
            .as_deref()
            .map(|p| allowed_read_root(p, workspace_folder));

        #[cfg(target_os = "macos")]
        {
            let platform = mac::PlatformHtmlView::new(allowed_root.clone(), window, cx);
            let focus = platform
                .as_ref()
                .map(|p| p.native_view.focus_handle(cx))
                .unwrap_or_else(|| cx.focus_handle());
            if let Some(platform) = &platform {
                platform.sync_appearance(cx.theme().is_dark());
                if let (Some(file_path), Some(root)) = (path.as_deref(), allowed_root.as_deref()) {
                    platform.load_file(file_path, root);
                } else {
                    platform.load_html_string(&initial_source, path.as_deref());
                }
            }
            Self {
                path,
                allowed_root,
                focus,
                platform,
                loaded_source: Some(initial_source),
                pending_reload: None,
            }
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _ = (initial_source, window);
            Self {
                path,
                allowed_root,
                focus: cx.focus_handle(),
            }
        }
    }

    pub(super) fn moved_to(
        &mut self,
        path: PathBuf,
        workspace_folder: Option<&Path>,
        dirty_source: Option<Arc<str>>,
        cx: &mut Context<Self>,
    ) {
        let root = allowed_read_root(&path, workspace_folder);
        self.path = Some(path.clone());
        self.allowed_root = Some(root.clone());
        #[cfg(target_os = "macos")]
        {
            self.pending_reload = None;
            if let Some(platform) = &self.platform {
                if let Some(source) = dirty_source {
                    platform.set_allowed_root(Some(root));
                    self.loaded_source = Some(source.clone());
                    platform.load_html_string(&source, Some(&path));
                } else {
                    platform.load_file(&path, &root);
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = dirty_source;
        cx.notify();
    }

    pub(super) fn load_from_disk(
        &mut self,
        path: PathBuf,
        workspace_folder: Option<&Path>,
        source: Arc<str>,
        cx: &mut Context<Self>,
    ) {
        let root = allowed_read_root(&path, workspace_folder);
        self.path = Some(path.clone());
        self.allowed_root = Some(root.clone());
        #[cfg(target_os = "macos")]
        {
            self.pending_reload = None;
            self.loaded_source = Some(source);
            if let Some(platform) = &self.platform {
                platform.load_file(&path, &root);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = source;
        cx.notify();
    }

    pub(super) fn reload_from_disk(&mut self, source: Arc<str>, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            self.update_live_source(source, cx);
            return;
        };
        let root = self
            .allowed_root
            .clone()
            .unwrap_or_else(|| allowed_read_root(&path, None));
        #[cfg(target_os = "macos")]
        {
            self.pending_reload = None;
            self.loaded_source = Some(source);
            if let Some(platform) = &self.platform {
                platform.load_file(&path, &root);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (root, source);
        cx.notify();
    }

    pub(super) fn update_live_source(&mut self, source: Arc<str>, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        {
            if self.loaded_source.as_ref() == Some(&source) {
                return;
            }
            self.loaded_source = Some(source.clone());
            self.pending_reload = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LIVE_RELOAD_DEBOUNCE).await;
                let _ = this.update(cx, |view, _| {
                    view.pending_reload = None;
                    if let Some(platform) = &view.platform {
                        platform.load_html_string(&source, view.path.as_deref());
                    }
                });
            }));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (source, cx);
    }
}

impl Focusable for HtmlView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for HtmlView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        #[cfg(target_os = "macos")]
        if let Some(platform) = &self.platform {
            platform.sync_appearance(theme.is_dark());
            platform.native_view.set_background(theme.background, cx);
            return div().size_full().child(platform.native_view.clone());
        }
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(crate::chrome::label_size())
            .text_color(theme.muted_foreground)
            .child("HTML preview is unavailable.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_read_root_prefers_workspace_folder_and_falls_back_to_parent() {
        let workspace = tempfile::tempdir().unwrap();
        let nested = workspace.path().join("docs");
        std::fs::create_dir_all(&nested).unwrap();
        let inside = nested.join("index.html");
        std::fs::write(&inside, "<h1>Hello</h1>").unwrap();

        let outside_dir = tempfile::tempdir().unwrap();
        let outside = outside_dir.path().join("standalone.html");
        std::fs::write(&outside, "<h1>Standalone</h1>").unwrap();

        let canonical_ws = std::fs::canonicalize(workspace.path()).unwrap();
        let canonical_outside_dir = std::fs::canonicalize(outside_dir.path()).unwrap();

        assert_eq!(
            allowed_read_root(&inside, Some(workspace.path())),
            canonical_ws
        );
        assert_eq!(
            allowed_read_root(&outside, Some(workspace.path())),
            canonical_outside_dir
        );
        assert_eq!(allowed_read_root(&outside, None), canonical_outside_dir);
    }

    #[test]
    fn navigation_policy_allows_in_scope_files_and_routes_external_links() {
        let workspace = tempfile::tempdir().unwrap();
        let page = workspace.path().join("page.html");
        std::fs::write(&page, "<p>ok</p>").unwrap();
        let root = std::fs::canonicalize(workspace.path()).unwrap();
        let page_url = url::Url::from_file_path(&page).unwrap().to_string();

        assert_eq!(
            navigation_decision(&page_url, true, false, Some(&root)),
            NavDecision::Allow
        );
        assert_eq!(
            navigation_decision("about:blank", true, false, Some(&root)),
            NavDecision::Allow
        );
        assert_eq!(
            navigation_decision("about:blank#section", true, true, Some(&root)),
            NavDecision::Allow
        );
        assert_eq!(
            navigation_decision("https://example.com", true, true, Some(&root)),
            NavDecision::OpenExternal
        );
        assert_eq!(
            navigation_decision("https://example.com", true, false, Some(&root)),
            NavDecision::Cancel
        );
        assert_eq!(
            navigation_decision("mailto:test@example.com", true, true, Some(&root)),
            NavDecision::OpenExternal
        );
        assert_eq!(
            navigation_decision("mailto:test@example.com", false, false, Some(&root)),
            NavDecision::Cancel
        );
    }

    #[test]
    fn navigation_policy_blocks_parent_traversal_and_unsafe_schemes() {
        let workspace = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let secret = other.path().join("secret.txt");
        std::fs::write(&secret, "nope").unwrap();
        let root = std::fs::canonicalize(workspace.path()).unwrap();
        let secret_url = url::Url::from_file_path(&secret).unwrap().to_string();

        assert_eq!(
            navigation_decision(&secret_url, true, true, Some(&root)),
            NavDecision::Cancel
        );
        assert_eq!(
            navigation_decision("file:///etc/passwd", true, true, Some(&root)),
            NavDecision::Cancel
        );
        assert_eq!(
            navigation_decision("javascript:alert(1)", true, true, Some(&root)),
            NavDecision::Cancel
        );
        assert_eq!(
            navigation_decision("ssh://example.com", true, true, Some(&root)),
            NavDecision::Cancel
        );
    }
}
