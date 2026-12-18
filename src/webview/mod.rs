//! Cross-platform child WebView abstraction over `wry::WebView`.
//!
//! All Windows-specific WebView2 COM logic (Shields `WebResourceRequested`,
//! `TrySuspend`/`Resume`, `IsDocumentPlayingAudio`, HWND z-order, DWM polish,
//! Chrome WebView hardening, process-tree RAM telemetry, working-set trim,
//! EcoQoS, real Chromium Manifest V3 extensions, downloads, print UI, browsing
//! data clearing, folder picker, and accelerator hooks) lives in [`windows`] so
//! future macOS/Linux ports stay clean.

#[cfg(target_os = "windows")]
mod windows;

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use tao::window::Window;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Response, StatusCode};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

#[cfg(target_os = "windows")]
use wry::{Theme, WebViewBuilderExtWindows, WebViewExtWindows};

use crate::shields::{self, BlockKind, ShieldsEngine};
use crate::types::{DownloadItem, ExtensionInfo, ShieldStats, CHROME_UI_ORIGIN, NEWTAB_URL};
use crate::ui::{self, NEWTAB_PROTOCOL_ORIGIN};

/// Authentic Brave Dark surface (`#17171f`) for Normal content WebViews (strictly opaque).
pub const NORMAL_BACKDROP_RGBA: (u8, u8, u8, u8) = (0x17, 0x17, 0x1F, 255);
/// Authentic Brave Private surface (`#241639`) for Private content WebViews (strictly opaque).
pub const PRIVATE_BACKDROP_RGBA: (u8, u8, u8, u8) = (0x24, 0x16, 0x39, 255);
/// Transparent surface for the Chrome UI WebView so Windows 11 Acrylic glass shows through.
pub const TRANSPARENT_BACKDROP_RGBA: (u8, u8, u8, u8) = (0, 0, 0, 0);

/// Aggressive low-RAM & low-CPU Chromium/WebView2 flags shared identically across
/// the single `ICoreWebView2Environment`:
/// - Keeps native Win32 occlusion active (stops occluded/background painting!)
/// - Keeps Chromium Component Updater + background networking active so Edge
///   WebView2 downloads and activates Widevine CDM for DRM playback (Spotify, etc.)
/// - Enables `IntensiveWakeUpThrottling` so background tabs throttle JS timers
/// - Keeps `msSmartScreenProtection` enabled for phishing/malware protection
/// - Disables BFCache, spare renderer, prerender, MediaRouter, Edge bloat/telemetry
/// - Caps renderer processes (`--renderer-process-limit=2`) + reuses per-site (`--process-per-site`)
/// - Optimizes V8 heap/JIT footprint (`--js-flags=--optimize-for-size`)
/// - Caps disk cache (20 MB) and disables GPU shader disk cache while leaving MSE
///   media buffers unconstrained for smooth DRM audio/video streaming
#[cfg(target_os = "windows")]
const LIGHTWEIGHT_BROWSER_ARGS: &str = concat!(
    "--disable-breakpad ",
    "--disable-domain-reliability ",
    "--disable-sync ",
    "--metrics-recording-only ",
    "--no-first-run ",
    "--disable-gpu-shader-disk-cache ",
    "--renderer-process-limit=2 ",
    "--process-per-site ",
    "--js-flags=--optimize-for-size ",
    "--disk-cache-size=20971520 ",
    "--enable-features=IntensiveWakeUpThrottling ",
    "--disable-features=BackForwardCache,SpareRendererForSitePerProcess,Prerender2,OptimizationHints,MediaRouter,DialMediaRouteProvider,msEdgeMouseGestureSupported,msEdgeMiniMenu,msWebOOUI,msPdfOOUI,Translate"
);

/// Metadata for a real Chromium extension registered inside WebView2.
#[derive(Debug, Clone)]
pub struct WebViewExtension {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

/// Loader callback used by the `chrome-ui` custom protocol to serve `/wallpaper`.
pub type WallpaperLoader = Arc<dyn Fn() -> Option<(&'static str, Vec<u8>)> + Send + Sync + 'static>;

/// Browser-level keyboard shortcuts intercepted from WebView2 controllers or `tao`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserShortcut {
    NewTab,
    CloseTab,
    NewWindow,
    NewPrivateWindow,
    FocusOmnibox,
    NextTab,
    PrevTab,
    Reload,
    GoBack,
    GoForward,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleFullscreen,
    Print,
    FindInPage,
    ToggleDownloads,
    OpenDevTools,
    OpenClearBrowsingData,
}

/// Deterministic child HWND stacking order for sibling WebViews.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZOrder {
    Bottom,
    Top,
}

/// Apply OS-native frameless window polish (Windows 11 dark mode, Acrylic glass,
/// rounded corners, hairline border, embedded EXE icons).
pub fn apply_window_polish(window: &Window, is_private: bool) {
    #[cfg(target_os = "windows")]
    windows::apply_window_polish(window, is_private);
    #[cfg(not(target_os = "windows"))]
    let _ = (window, is_private);
}

/// Update OS-native window corner rounding when maximize/restore state changes.
pub fn update_window_corners(window: &Window, is_maximized: bool) {
    #[cfg(target_os = "windows")]
    windows::update_window_corners(window, is_maximized);
    #[cfg(not(target_os = "windows"))]
    let _ = (window, is_maximized);
}

/// Restore (if minimized) and bring an existing browser window to the foreground.
pub fn bring_window_to_foreground(window: &Window) {
    #[cfg(target_os = "windows")]
    windows::bring_window_to_foreground(window);
    #[cfg(not(target_os = "windows"))]
    {
        window.set_minimized(false);
        window.set_focus();
    }
}

/// Open a native OS folder picker for selecting an unpacked Chrome/Brave extension directory.
pub fn pick_extension_folder(owner: &Window) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        windows::pick_extension_folder(owner)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = owner;
        None
    }
}

/// Reveal a downloaded file in the OS file manager (`explorer.exe /select,<path>` on Windows).
pub fn open_download_folder(path: &str) {
    #[cfg(target_os = "windows")]
    windows::open_download_folder(path);
    #[cfg(not(target_os = "windows"))]
    let _ = path;
}

/// Sample `(process_count, total_working_set_mb, total_private_mb)` for this
/// browser process tree (host + WebView2 children).
pub fn sample_process_tree_memory() -> (u32, f32, f32) {
    #[cfg(target_os = "windows")]
    {
        windows::sample_process_tree_memory()
    }
    #[cfg(not(target_os = "windows"))]
    {
        (1, 0.0, 0.0)
    }
}

/// Trim unused working-set pages across this process tree back to the OS.
pub fn trim_process_tree_memory() {
    #[cfg(target_os = "windows")]
    windows::trim_process_tree_memory();
}

/// Toggle OS power/EcoQoS throttling for the browser process tree when unfocused.
pub fn set_process_eco_qos(enabled: bool) {
    #[cfg(target_os = "windows")]
    windows::set_process_eco_qos(enabled);
    #[cfg(not(target_os = "windows"))]
    let _ = enabled;
}

#[inline]
fn backdrop_for_mode(is_private: bool) -> (u8, u8, u8, u8) {
    if is_private {
        PRIVATE_BACKDROP_RGBA
    } else {
        NORMAL_BACKDROP_RGBA
    }
}

/// Single shared WebView context + `ICoreWebView2Environment` pool for all
/// Chrome UI, Normal, and InPrivate WebViews (guarantees one process tree with
/// browser extensions enabled).
pub struct WebViewProfilePool {
    normal_context: WebContext,
    #[cfg(target_os = "windows")]
    shared_env: Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment>,
}

impl WebViewProfilePool {
    pub fn new(webview_data_dir: PathBuf) -> Self {
        Self {
            normal_context: WebContext::new(Some(webview_data_dir)),
            #[cfg(target_os = "windows")]
            shared_env: None,
        }
    }

    fn builder(&mut self, is_private: bool, transparent: bool) -> WebViewBuilder<'_> {
        let mut builder = WebViewBuilder::new_with_web_context(&mut self.normal_context)
            .with_incognito(is_private)
            .with_transparent(transparent);

        if !transparent {
            builder = builder.with_background_color(backdrop_for_mode(is_private));
        }

        #[cfg(target_os = "windows")]
        {
            builder = builder
                .with_theme(Theme::Dark)
                .with_browser_extensions_enabled(true)
                .with_additional_browser_args(LIGHTWEIGHT_BROWSER_ARGS);
            if let Some(env) = &self.shared_env {
                builder = builder.with_environment(env.clone());
            }
        }

        builder
    }

    fn capture_shared_env(&mut self, webview: &WebView) {
        #[cfg(target_os = "windows")]
        {
            if self.shared_env.is_none() {
                self.shared_env = Some(webview.environment());
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = webview;
    }
}

/// Callbacks wired from a Content WebView back to the `tao` event loop.
pub struct ContentCallbacks {
    pub on_ipc: Box<dyn Fn(String) + 'static>,
    pub on_title_changed: Box<dyn Fn(String) + 'static>,
    pub on_page_load: Box<dyn Fn(PageLoadEvent, String) + 'static>,
    pub on_source_changed: Box<dyn Fn(String) + 'static>,
    pub on_history_changed: Box<dyn Fn(bool, bool) + 'static>,
    pub on_audio_changed: Box<dyn Fn(bool) + 'static>,
    pub on_favicon_changed: Box<dyn Fn(Option<String>) + 'static>,
    pub on_zoom_changed: Box<dyn Fn(u16) + 'static>,
    pub on_download_update: Box<dyn Fn(DownloadItem) + 'static>,
    pub on_shield_blocked: Box<dyn Fn(BlockKind) + 'static>,
    pub on_https_upgrade: Box<dyn Fn(String) + 'static>,
    pub on_new_tab_requested: Box<dyn Fn(String) + 'static>,
    pub on_shortcut: Box<dyn Fn(BrowserShortcut) + 'static>,
}

/// Thin wrapper over a child `wry::WebView` with platform-isolated browser hooks.
pub struct ChildWebView {
    inner: WebView,
}

impl ChildWebView {
    /// Build the Chrome UI child WebView occupying `(0, 0, w, h)` at bottom z-order.
    pub fn create_chrome<FIpc, FShortcut>(
        window: &Window,
        pool: &mut WebViewProfilePool,
        is_private: bool,
        bounds: Rect,
        wallpaper_loader: WallpaperLoader,
        on_ipc: FIpc,
        on_shortcut: FShortcut,
    ) -> wry::Result<Self>
    where
        FIpc: Fn(String) + 'static,
        FShortcut: Fn(BrowserShortcut) + 'static,
    {
        let mut builder = pool
            .builder(is_private, true)
            .with_bounds(bounds)
            .with_visible(true)
            .with_focused(false)
            .with_devtools(cfg!(debug_assertions))
            .with_hotkeys_zoom(false)
            .with_url(CHROME_UI_ORIGIN)
            .with_custom_protocol("chrome-ui".to_string(), move |_id, request| {
                let uri = request.uri().to_string();
                if is_wallpaper_route(&uri) {
                    return match wallpaper_loader() {
                        Some((mime, bytes)) => build_asset_response(mime, Cow::Owned(bytes)),
                        None => build_not_found_response(),
                    };
                }
                match ui::resolve_chrome_asset(&uri) {
                    Some(asset) => build_asset_response(asset.mime, asset.bytes),
                    None => build_not_found_response(),
                }
            })
            .with_navigation_handler(|url| is_chrome_ui_url(&url))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_ipc_handler(move |request| {
                // Defense-in-depth: only honor Chrome IPC from our exact Chrome UI origin.
                let origin = request.uri().to_string();
                if is_chrome_ui_url(&origin) {
                    on_ipc(request.into_body());
                }
            });

        #[cfg(target_os = "windows")]
        {
            builder = builder.with_default_context_menus(false);
        }

        let webview = builder.build_as_child(window)?;
        pool.capture_shared_env(&webview);

        #[cfg(target_os = "windows")]
        {
            windows::set_default_background_color(&webview, TRANSPARENT_BACKDROP_RGBA);
            windows::configure_chrome_settings(&webview);
            windows::configure_z_order(&webview, ZOrder::Bottom);
            windows::attach_accelerator_hook(&webview, on_shortcut);
        }
        #[cfg(not(target_os = "windows"))]
        let _ = on_shortcut;

        Ok(Self { inner: webview })
    }

    /// Build a tab Content child WebView with Brave Shields, HTTPS auto-upgrade,
    /// embedded `brave-ntp` protocol, downloads, Memory Saver hooks, and keyboard shortcuts.
    #[allow(clippy::too_many_arguments)]
    pub fn create_content(
        window: &Window,
        pool: &mut WebViewProfilePool,
        is_private: bool,
        initial_logical_url: &str,
        bounds: Rect,
        visible: bool,
        zoom_percent: u16,
        shields: ShieldsEngine,
        https_upgrade_enabled: Arc<AtomicBool>,
        shared_stats: Arc<RwLock<ShieldStats>>,
        callbacks: ContentCallbacks,
    ) -> wry::Result<Self> {
        let initial_url = resolve_builder_url(initial_logical_url);
        let shields_for_nav = shields.clone();
        let on_https_upgrade = callbacks.on_https_upgrade;
        let on_ipc = callbacks.on_ipc;
        let on_title_changed = callbacks.on_title_changed;
        let on_page_load = callbacks.on_page_load;
        let on_new_tab_requested = callbacks.on_new_tab_requested;

        let builder = pool
            .builder(is_private, false)
            .with_bounds(bounds)
            .with_visible(visible)
            .with_focused(visible)
            .with_clipboard(true)
            .with_hotkeys_zoom(true)
            .with_url(initial_url)
            .with_custom_protocol("brave-ntp".to_string(), move |_id, request| {
                let uri = request.uri().to_string();
                let stats_snapshot = shared_stats.read().ok().map(|s| *s);
                match ui::resolve_newtab_asset(&uri, stats_snapshot.as_ref(), is_private) {
                    Some(asset) => build_asset_response(asset.mime, asset.bytes),
                    None => build_not_found_response(),
                }
            })
            .with_ipc_handler(move |request| {
                // Security boundary: only honor IPC from our embedded New Tab Page.
                let origin = request.uri().to_string();
                if is_newtab_url(&origin) {
                    on_ipc(request.into_body());
                }
            })
            .with_document_title_changed_handler(move |title| {
                on_title_changed(title);
            })
            .with_on_page_load_handler(move |event, url| {
                on_page_load(event, display_url(&url));
            })
            .with_navigation_handler(move |url| {
                if is_internal_or_chrome_url(&url) {
                    return true;
                }
                if https_upgrade_enabled.load(Ordering::Relaxed) {
                    let site_enabled = shields_for_nav.is_shields_enabled_for(&url);
                    if let Some(upgraded) = shields::maybe_upgrade_https(&url, site_enabled) {
                        on_https_upgrade(upgraded);
                        return false;
                    }
                }
                true
            })
            .with_new_window_req_handler(move |url, _features| {
                if !url.is_empty() && url != "about:blank" {
                    on_new_tab_requested(url);
                }
                NewWindowResponse::Deny
            });

        let webview = builder.build_as_child(window)?;
        pool.capture_shared_env(&webview);

        #[cfg(target_os = "windows")]
        {
            windows::set_default_background_color(&webview, backdrop_for_mode(is_private));
            windows::configure_content_zoom_settings(&webview);
            windows::configure_z_order(&webview, ZOrder::Top);
            if !visible {
                windows::set_memory_usage_low(&webview, true);
            }
            if zoom_percent != 100 {
                windows::set_zoom_factor(&webview, (zoom_percent.clamp(50, 200) as f64) / 100.0);
            }
            windows::attach_zoom_changed_hook(&webview, callbacks.on_zoom_changed);
            windows::attach_media_permission_hook(&webview);
            windows::attach_shields_hook(&webview, shields, callbacks.on_shield_blocked);
            windows::attach_download_hook(&webview, callbacks.on_download_update);
            windows::attach_content_state_hooks(
                &webview,
                move |raw_url| (callbacks.on_source_changed)(display_url(&raw_url)),
                callbacks.on_history_changed,
                callbacks.on_audio_changed,
                callbacks.on_favicon_changed,
            );
            windows::attach_accelerator_hook(&webview, callbacks.on_shortcut);
        }
        #[cfg(not(target_os = "windows"))]
        {
            if zoom_percent != 100 {
                let _ = webview.zoom((zoom_percent.clamp(50, 200) as f64) / 100.0);
            }
            let _ = (
                shields,
                callbacks.on_zoom_changed,
                callbacks.on_shield_blocked,
                callbacks.on_download_update,
                callbacks.on_source_changed,
                callbacks.on_history_changed,
                callbacks.on_audio_changed,
                callbacks.on_favicon_changed,
                callbacks.on_shortcut,
            );
        }

        Ok(Self { inner: webview })
    }

    pub fn set_bounds(&self, rect: Rect) -> wry::Result<()> {
        self.inner.set_bounds(rect)
    }

    pub fn set_visible(&self, visible: bool) -> wry::Result<()> {
        self.inner.set_visible(visible)
    }

    pub fn set_z_order(&self, z: ZOrder) {
        #[cfg(target_os = "windows")]
        windows::configure_z_order(&self.inner, z);
        #[cfg(not(target_os = "windows"))]
        let _ = z;
    }

    pub fn set_memory_usage_low(&self, low: bool) {
        #[cfg(target_os = "windows")]
        windows::set_memory_usage_low(&self.inner, low);
        #[cfg(not(target_os = "windows"))]
        let _ = low;
    }

    pub fn set_zoom(&self, zoom_percent: u16) {
        let factor = (zoom_percent.clamp(50, 200) as f64) / 100.0;
        #[cfg(target_os = "windows")]
        windows::set_zoom_factor(&self.inner, factor);
        #[cfg(not(target_os = "windows"))]
        {
            let _ = self.inner.zoom(factor);
        }
    }

    pub fn zoom_factor(&self) -> f64 {
        #[cfg(target_os = "windows")]
        {
            windows::zoom_factor(&self.inner)
        }
        #[cfg(not(target_os = "windows"))]
        {
            1.0
        }
    }

    pub fn show_print_ui(&self) {
        #[cfg(target_os = "windows")]
        windows::show_print_ui(&self.inner);
        #[cfg(not(target_os = "windows"))]
        {
            let _ = self.inner.evaluate_script("window.print();");
        }
    }

    pub fn open_devtools(&self) {
        #[cfg(target_os = "windows")]
        windows::open_devtools(&self.inner);
    }

    pub fn clear_browsing_data<F>(
        &self,
        clear_history: bool,
        clear_cache: bool,
        clear_cookies: bool,
        on_done: F,
    ) where
        F: FnOnce(Result<(), String>) + 'static,
    {
        #[cfg(target_os = "windows")]
        windows::clear_browsing_data(
            &self.inner,
            clear_history,
            clear_cache,
            clear_cookies,
            on_done,
        );
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (clear_history, clear_cache, clear_cookies);
            on_done(Ok(()));
        }
    }

    pub fn supports_browser_extensions(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            windows::supports_browser_extensions(&self.inner)
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    pub fn add_browser_extension<F>(&self, folder_path: &str, on_done: F)
    where
        F: FnOnce(Result<WebViewExtension, String>) + 'static,
    {
        #[cfg(target_os = "windows")]
        windows::add_browser_extension(&self.inner, folder_path, move |res| {
            on_done(res.map(|r| WebViewExtension {
                id: r.id,
                name: r.name,
                enabled: r.enabled,
            }));
        });
        #[cfg(not(target_os = "windows"))]
        {
            let _ = folder_path;
            on_done(Err("Browser extensions require Windows WebView2".to_string()));
        }
    }

    pub fn get_browser_extensions<F>(&self, on_done: F)
    where
        F: FnOnce(Result<Vec<WebViewExtension>, String>) + 'static,
    {
        #[cfg(target_os = "windows")]
        windows::get_browser_extensions(&self.inner, move |res| {
            on_done(res.map(|items| {
                items
                    .into_iter()
                    .map(|r| WebViewExtension {
                        id: r.id,
                        name: r.name,
                        enabled: r.enabled,
                    })
                    .collect()
            }));
        });
        #[cfg(not(target_os = "windows"))]
        on_done(Ok(Vec::new()));
    }

    pub fn set_browser_extension_enabled<F>(&self, ext_id: &str, enabled: bool, on_done: F)
    where
        F: FnOnce(Result<(), String>) + 'static,
    {
        #[cfg(target_os = "windows")]
        windows::set_browser_extension_enabled(&self.inner, ext_id, enabled, on_done);
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (ext_id, enabled);
            on_done(Err("Browser extensions require Windows WebView2".to_string()));
        }
    }

    pub fn remove_browser_extension<F>(&self, ext_id: &str, on_done: F)
    where
        F: FnOnce(Result<(), String>) + 'static,
    {
        #[cfg(target_os = "windows")]
        windows::remove_browser_extension(&self.inner, ext_id, on_done);
        #[cfg(not(target_os = "windows"))]
        {
            let _ = ext_id;
            on_done(Err("Browser extensions require Windows WebView2".to_string()));
        }
    }

    pub fn focus(&self) -> wry::Result<()> {
        self.inner.focus()
    }

    /// Navigate to a logical URL (`brave://newtab` is automatically mapped to
    /// the platform custom-protocol URI).
    pub fn load_url(&self, logical_url: &str) -> wry::Result<()> {
        let target = resolve_nav_url(logical_url);
        self.inner.load_url(&target)
    }

    pub fn reload(&self) -> wry::Result<()> {
        self.inner.reload()
    }

    pub fn stop(&self) {
        #[cfg(target_os = "windows")]
        windows::stop_loading(&self.inner);
    }

    pub fn go_back(&self) -> wry::Result<()> {
        self.inner.go_back()
    }

    pub fn go_forward(&self) -> wry::Result<()> {
        self.inner.go_forward()
    }

    pub fn can_go_back(&self) -> bool {
        self.inner.can_go_back().unwrap_or(false)
    }

    pub fn can_go_forward(&self) -> bool {
        self.inner.can_go_forward().unwrap_or(false)
    }

    pub fn url(&self) -> Option<String> {
        self.inner.url().ok().map(|u| display_url(&u))
    }

    pub fn evaluate_script(&self, js: &str) -> wry::Result<()> {
        self.inner.evaluate_script(js)
    }

    /// Soft-suspend this tab (hide + WebView2 `TrySuspend` + low memory level).
    pub fn suspend(&self) {
        #[cfg(target_os = "windows")]
        windows::suspend(&self.inner);
        #[cfg(not(target_os = "windows"))]
        {
            let _ = self.inner.set_visible(false);
        }
    }

    /// Resume a suspended tab (WebView2 `Resume` + normal memory level + show).
    pub fn resume(&self) {
        #[cfg(target_os = "windows")]
        windows::resume(&self.inner);
        #[cfg(not(target_os = "windows"))]
        {
            let _ = self.inner.set_visible(true);
        }
    }

    /// Returns `true` if this WebView is actively playing audio.
    pub fn is_playing_audio(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            windows::is_playing_audio(&self.inner)
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    /// Returns the page's current favicon URI from WebView2, if available.
    pub fn favicon_uri(&self) -> Option<String> {
        #[cfg(target_os = "windows")]
        {
            windows::favicon_uri(&self.inner)
        }
        #[cfg(not(target_os = "windows"))]
        {
            None
        }
    }
}

/// Built-in zero-RAM Power-Up Extensions metadata catalog.
pub fn builtin_extensions_catalog(enabled_ids: &[String]) -> Vec<ExtensionInfo> {
    const BUILTINS: &[(&str, &str, &str, &str)] = &[
        (
            "cookie-blocker",
            "Cookie Banner Blocker",
            "1.0",
            "Hides intrusive GDPR & cookie consent overlays automatically.",
        ),
        (
            "dark-reader",
            "Auto Dark Mode",
            "1.0",
            "Applies a clean smart dark theme to bright websites while preserving media.",
        ),
        (
            "yt-enhancer",
            "YouTube Ad & Sponsor Skipper",
            "1.0",
            "Auto-clicks Skip Ad buttons and fast-forwards ad slots on YouTube.",
        ),
        (
            "allow-copy",
            "Force Right-Click & Copy",
            "1.0",
            "Restores text selection, copy, and context menus on restricted pages.",
        ),
    ];

    BUILTINS
        .iter()
        .map(|&(id, name, version, desc)| ExtensionInfo {
            id: id.to_string(),
            name: name.to_string(),
            version: version.to_string(),
            description: desc.to_string(),
            enabled: enabled_ids.iter().any(|e| e == id),
            is_builtin: true,
            path: None,
        })
        .collect()
}

/// Returns `true` if `id` is one of the 4 built-in Power-Up Extension IDs.
pub fn is_builtin_extension_id(id: &str) -> bool {
    matches!(
        id,
        "cookie-blocker" | "dark-reader" | "yt-enhancer" | "allow-copy"
    )
}

/// Build an idempotent JS snippet applying (or cleanly removing) all 4 Built-in
/// Power-Up Extensions on a live external HTTP(S) Content WebView.
pub fn builtin_extensions_sync_script(enabled_ids: &[String], page_url: &str) -> String {
    let has = |id: &str| enabled_ids.iter().any(|e| e == id);
    let cookie_on = has("cookie-blocker");
    let dark_on = has("dark-reader");
    let yt_on = has("yt-enhancer") && is_youtube_url(page_url);
    let copy_on = has("allow-copy");

    format!(
        r#"(() => {{
  const setStyle = (id, css) => {{
    let el = document.getElementById(id);
    if (!css) {{ if (el) el.remove(); return; }}
    if (!el) {{
      el = document.createElement('style');
      el.id = id;
      (document.head || document.documentElement).appendChild(el);
    }}
    if (el.textContent !== css) el.textContent = css;
  }};

  // 1. Cookie Banner Blocker
  setStyle('__brave_rust_ext_cookie', {cookie_css});

  // 2. Auto Dark Mode (skips already-dark pages & counter-inverts media)
  (() => {{
    const on = {dark_on};
    if (!on) {{ setStyle('__brave_rust_ext_dark', ''); return; }}
    const cs = getComputedStyle(document.documentElement);
    const bodyCs = document.body ? getComputedStyle(document.body) : null;
    const bg = (bodyCs && bodyCs.backgroundColor && bodyCs.backgroundColor !== 'rgba(0, 0, 0, 0)')
      ? bodyCs.backgroundColor : cs.backgroundColor;
    const m = /rgba?\((\d+),\s*(\d+),\s*(\d+)/.exec(bg || '');
    const luma = m ? (0.299 * +m[1] + 0.587 * +m[2] + 0.114 * +m[3]) : 255;
    const alreadyDark = (cs.colorScheme || '').includes('dark') || luma < 110;
    setStyle('__brave_rust_ext_dark', alreadyDark ? '' :
      'html{{filter:invert(0.92) hue-rotate(180deg) !important;background:#111 !important;}}' +
      'img,video,picture,canvas,svg,iframe{{filter:invert(1) hue-rotate(180deg) !important;}}'
    );
  }})();

  // 3. YouTube Ad & Sponsor Skipper
  (() => {{
    if (window.__braveRustYtTimer) {{ clearInterval(window.__braveRustYtTimer); window.__braveRustYtTimer = null; }}
    if (!{yt_on}) return;
    const tick = () => {{
      const skip = document.querySelector('.ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button');
      if (skip) skip.click();
      const player = document.querySelector('.html5-video-player.ad-showing');
      const vid = player && player.querySelector('video');
      if (vid && isFinite(vid.duration) && vid.duration > 0) {{
        vid.muted = true;
        vid.currentTime = vid.duration;
      }}
    }};
    tick();
    window.__braveRustYtTimer = setInterval(tick, 600);
  }})();

  // 4. Force Right-Click & Copy
  (() => {{
    setStyle('__brave_rust_ext_copy', {copy_on} ? '*{{user-select:text !important;-webkit-user-select:text !important;}}' : '');
    if ({copy_on} && !window.__braveRustAllowCopy) {{
      window.__braveRustAllowCopy = true;
      for (const ev of ['contextmenu', 'copy', 'cut', 'selectstart']) {{
        window.addEventListener(ev, (e) => e.stopPropagation(), true);
      }}
    }}
  }})();
}})();"#,
        cookie_css = if cookie_on {
            "'#onetrust-banner-sdk,#onetrust-consent-sdk,.cc-window,.cc-banner,[id*=\"cookie-banner\"],[class*=\"cookie-banner\"],[id*=\"cookie-consent\"],[class*=\"cookie-consent\"],[aria-label*=\"cookie\" i][role=\"dialog\"]{display:none !important;visibility:hidden !important;pointer-events:none !important;}'"
        } else {
            "''"
        },
        dark_on = dark_on,
        yt_on = yt_on,
        copy_on = copy_on,
    )
}

fn is_youtube_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    host.eq_ignore_ascii_case("youtube.com")
        || host.to_ascii_lowercase().ends_with(".youtube.com")
}

/// Build a logical-pixel `wry::Rect` (automatically scaled to physical pixels by `wry`).
pub fn make_logical_rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(width.max(0.0), height.max(0.0)).into(),
    }
}

/// URL passed to `WebViewBuilder::with_url` (wry applies its custom protocol workaround at build time).
fn resolve_builder_url(logical_url: &str) -> String {
    let trimmed = logical_url.trim();
    if is_newtab_url(trimmed) || trimmed.is_empty() {
        NEWTAB_PROTOCOL_ORIGIN.to_string()
    } else {
        trimmed.to_string()
    }
}

/// URL passed to `WebView::load_url` on an already-created WebView.
pub fn resolve_nav_url(logical_url: &str) -> String {
    let trimmed = logical_url.trim();
    if is_newtab_url(trimmed) || trimmed.is_empty() {
        #[cfg(target_os = "windows")]
        {
            return "http://brave-ntp.newtab/index.html".to_string();
        }
        #[cfg(not(target_os = "windows"))]
        {
            return NEWTAB_PROTOCOL_ORIGIN.to_string();
        }
    }

    #[cfg(target_os = "windows")]
    if let Some(rest) = trimmed.strip_prefix("brave-ntp://") {
        return format!("http://brave-ntp.{rest}");
    }

    trimmed.to_string()
}

/// Convert raw WebView URLs (including Windows custom-protocol workaround URLs)
/// back into clean logical URLs shown in the omnibox and stored in `TabSummary`.
pub fn display_url(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if is_newtab_url(trimmed) {
        NEWTAB_URL.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Returns `true` when a `chrome-ui` request targets the custom wallpaper route (`/wallpaper`).
pub fn is_wallpaper_route(uri: &str) -> bool {
    let without_query = uri.split(['?', '#']).next().unwrap_or(uri);
    let path = if let Some(idx) = without_query.find("://") {
        let after = &without_query[idx + 3..];
        match after.find('/') {
            Some(slash) => &after[slash..],
            None => "/",
        }
    } else {
        without_query
    };
    let clean = path.trim_start_matches('/');
    let clean = clean.strip_prefix("app/").unwrap_or(clean);
    clean == "wallpaper"
}

/// Strictly validates that `url` belongs to the embedded Chrome UI origin
/// (`chrome-ui://app/...`, `chrome-ui://localhost/...`, or Windows WebView2's
/// `http(s)://chrome-ui.{app,localhost}/...`), rejecting spoofed lookalike domains.
pub fn is_chrome_ui_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    match parsed.scheme() {
        "chrome-ui" => host.eq_ignore_ascii_case("app") || host.eq_ignore_ascii_case("localhost"),
        "http" | "https" => {
            host.eq_ignore_ascii_case("chrome-ui.app")
                || host.eq_ignore_ascii_case("chrome-ui.localhost")
        }
        _ => false,
    }
}

/// Strictly validates that `url` represents the embedded New Tab Page in any
/// supported protocol form, rejecting spoofed domains like `brave-ntp.localhost.evil.com`.
pub fn is_newtab_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    match parsed.scheme() {
        "brave" => host.eq_ignore_ascii_case("newtab"),
        "brave-ntp" => {
            host.eq_ignore_ascii_case("newtab") || host.eq_ignore_ascii_case("localhost")
        }
        "http" | "https" => {
            host.eq_ignore_ascii_case("brave-ntp.newtab")
                || host.eq_ignore_ascii_case("brave-ntp.localhost")
        }
        _ => false,
    }
}

/// Returns `true` for internal UI, New Tab Page, or non-network schemes that
/// Shields/HTTPS-upgrade/History must never touch.
pub fn is_internal_or_chrome_url(url: &str) -> bool {
    let trimmed = url.trim();
    if is_newtab_url(trimmed) || is_chrome_ui_url(trimmed) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("brave://")
        || lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || lower.starts_with("javascript:")
        || lower.starts_with("file://")
}

fn build_asset_response(mime: &'static str, body: Cow<'static, [u8]>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .body(body)
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[])))
}

fn build_not_found_response() -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header("Content-Type", "text/plain; charset=utf-8")
        .body(Cow::Borrowed(b"Not Found".as_slice()))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_newtab_and_internal_urls_cleanly() {
        assert!(is_newtab_url("brave://newtab"));
        assert!(is_newtab_url("brave-ntp://newtab/index.html"));
        assert!(is_newtab_url("http://brave-ntp.newtab/index.html"));
        assert!(!is_newtab_url("https://brave.com"));

        assert_eq!(display_url("http://brave-ntp.newtab/index.html"), NEWTAB_URL);
        assert_eq!(display_url("brave-ntp://newtab/index.html"), NEWTAB_URL);
        assert_eq!(display_url("https://example.com/"), "https://example.com/");

        assert!(is_internal_or_chrome_url("http://chrome-ui.app/index.html"));
        assert!(is_internal_or_chrome_url("http://brave-ntp.newtab/newtab.css"));
        assert!(is_internal_or_chrome_url("about:blank"));
        assert!(!is_internal_or_chrome_url("https://example.com"));

        assert!(is_wallpaper_route("chrome-ui://app/wallpaper?v=123"));
        assert!(is_wallpaper_route("http://chrome-ui.app/wallpaper"));
        assert!(!is_wallpaper_route("chrome-ui://app/index.html"));

        #[cfg(target_os = "windows")]
        assert_eq!(
            resolve_nav_url("brave://newtab"),
            "http://brave-ntp.newtab/index.html"
        );
    }

    #[test]
    fn chrome_ui_and_newtab_origin_checks_reject_spoofed_hosts() {
        assert!(is_chrome_ui_url("chrome-ui://app/index.html"));
        assert!(is_chrome_ui_url("http://chrome-ui.app/index.html"));
        assert!(is_chrome_ui_url("http://chrome-ui.localhost/index.html"));
        assert!(is_chrome_ui_url("https://chrome-ui.localhost/chrome.js"));
        assert!(!is_chrome_ui_url("http://chrome-ui.localhost.evil.com/index.html"));
        assert!(!is_chrome_ui_url("http://chrome-ui.app.evil.com/index.html"));
        assert!(!is_chrome_ui_url("https://chrome-ui.evil.com/"));
        assert!(!is_chrome_ui_url("http://chrome-ui.localhost:8080/index.html"));
        assert!(!is_chrome_ui_url("https://example.com/?next=chrome-ui://app/"));
        assert!(!is_chrome_ui_url("javascript:alert(1)"));

        assert!(is_newtab_url("brave://newtab"));
        assert!(is_newtab_url("brave-ntp://newtab/index.html"));
        assert!(is_newtab_url("http://brave-ntp.newtab/index.html"));
        assert!(is_newtab_url("https://brave-ntp.localhost/index.html"));
        assert!(!is_newtab_url("http://brave-ntp.localhost.evil.com/index.html"));
        assert!(!is_newtab_url("http://brave-ntp.newtab.evil.com/"));
        assert!(!is_newtab_url("https://brave-ntp.evil.com/"));
        assert!(!is_newtab_url("http://brave-ntp.newtab:8080/"));

        assert!(!is_internal_or_chrome_url("http://chrome-ui.localhost.evil.com/"));
        assert!(!is_internal_or_chrome_url("http://brave-ntp.localhost.evil.com/"));
    }

    #[test]
    fn backdrop_colors_match_brave_themes() {
        assert_eq!(backdrop_for_mode(false), (0x17, 0x17, 0x1F, 255));
        assert_eq!(backdrop_for_mode(true), (0x24, 0x16, 0x39, 255));
    }

    #[test]
    fn builtin_extensions_catalog_and_scripts_work() {
        let enabled = vec!["cookie-blocker".to_string(), "yt-enhancer".to_string()];
        let catalog = builtin_extensions_catalog(&enabled);
        assert_eq!(catalog.len(), 4);
        assert!(catalog.iter().find(|e| e.id == "cookie-blocker").unwrap().enabled);
        assert!(!catalog.iter().find(|e| e.id == "dark-reader").unwrap().enabled);
        assert!(is_builtin_extension_id("allow-copy"));
        assert!(!is_builtin_extension_id("some-unpacked-id"));

        let script = builtin_extensions_sync_script(&enabled, "https://www.youtube.com/watch?v=1");
        assert!(script.contains("__brave_rust_ext_cookie"));
        assert!(script.contains("__braveRustYtTimer"));
    }

    #[test]
    fn process_tree_memory_sample_returns_nonzero_host_metrics() {
        let (procs, ws_mb, priv_mb) = sample_process_tree_memory();
        assert!(procs >= 1);
        #[cfg(target_os = "windows")]
        {
            assert!(ws_mb > 0.0);
            assert!(priv_mb > 0.0);
        }
        #[cfg(not(target_os = "windows"))]
        let _ = (ws_mb, priv_mb);
    }
}
