//! Multi-window `tao` event loop, Zero-WebView NTP tab manager, IPC router,
//! Brave Shields integration (batched stats & coalesced IPC), custom wallpaper
//! serving, real WebView2 + built-in extensions, downloads, everyday Brave
//! controls, live process-tree RAM telemetry, and Hybrid Pintar Memory Saver.

use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tao::dpi::LogicalSize;
use tao::event::{ElementState, Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::keyboard::{KeyCode, ModifiersState};
use tao::window::{Fullscreen, Icon, Window, WindowBuilder};
use wry::{PageLoadEvent, Rect};

use crate::config::{self, AppConfig};
use crate::memory_saver::{MemorySaver, SleepAction, TabActivity};
use crate::shields::{self, BlockKind, ShieldsEngine};
use crate::storage::Storage;
use crate::types::{
    AppSettings, DownloadItem, ExtensionInfo, IpcCommand, MemoryInfo, ShieldStats, SidePanelKind,
    TabId, TabSleepState, TabSummary, UiEvent, WindowId, CHROME_TOP_HEIGHT, NEWTAB_URL,
    SIDEBAR_RAIL_WIDTH, SIDE_PANEL_WIDTH,
};
use crate::ui;
use crate::webview::{
    self, BrowserShortcut, ChildWebView, ContentCallbacks, WallpaperLoader, WebViewExtension,
    WebViewProfilePool, ZOrder,
};

const MEMORY_SAVER_TICK_INTERVAL: Duration = Duration::from_secs(15);
const STATS_FLUSH_COALESCE_INTERVAL: Duration = Duration::from_millis(150);
const DEFAULT_WINDOW_WIDTH: f64 = 1280.0;
const DEFAULT_WINDOW_HEIGHT: f64 = 820.0;
const MIN_WINDOW_WIDTH: f64 = 640.0;
const MIN_WINDOW_HEIGHT: f64 = 420.0;
const MAX_AUTOCOMPLETE_HEIGHT: u32 = 420;
const MAX_DOWNLOADS_HISTORY: usize = 50;
const INSTANCE_LOCK_FILE: &str = "instance.lock";
const INSTANCE_IPC_TIMEOUT: Duration = Duration::from_millis(500);
const INSTANCE_IPC_MAX_BYTES: u64 = 64 * 1024;

/// Internal events routed through `tao::event_loop::EventLoopProxy<AppEvent>`.
pub enum AppEvent {
    IpcCommand {
        window_id: WindowId,
        from_ntp_tab: Option<TabId>,
        raw: String,
    },
    TabTitleChanged {
        window_id: WindowId,
        tab_id: TabId,
        title: String,
    },
    TabPageLoad {
        window_id: WindowId,
        tab_id: TabId,
        event: PageLoadEvent,
        url: String,
    },
    TabSourceChanged {
        window_id: WindowId,
        tab_id: TabId,
        url: String,
    },
    TabHistoryChanged {
        window_id: WindowId,
        tab_id: TabId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    TabAudioChanged {
        window_id: WindowId,
        tab_id: TabId,
        is_audible: bool,
    },
    FaviconChanged {
        window_id: WindowId,
        tab_id: TabId,
        favicon: Option<String>,
    },
    ZoomFactorChanged {
        window_id: WindowId,
        tab_id: TabId,
        zoom_percent: u16,
    },
    DownloadUpdated {
        item: DownloadItem,
    },
    ExtensionsFetched {
        window_id: Option<WindowId>,
        result: Result<Vec<WebViewExtension>, String>,
        notice: Option<String>,
    },
    ExtensionLoaded {
        window_id: WindowId,
        folder_path: String,
        result: Result<WebViewExtension, String>,
    },
    BrowsingDataCleared {
        window_id: WindowId,
        message: String,
    },
    ShieldBlocked {
        window_id: WindowId,
        tab_id: TabId,
        kind: BlockKind,
    },
    HttpsUpgrade {
        window_id: WindowId,
        tab_id: TabId,
        upgraded_url: String,
    },
    OpenUrlInNewTab {
        window_id: WindowId,
        url: String,
    },
    OpenExternalUrl(String),
    Shortcut {
        window_id: WindowId,
        shortcut: BrowserShortcut,
    },
    FlushShieldsStats,
    MemorySaverTick,
}

struct TabState {
    id: TabId,
    title: String,
    url: String,
    favicon: Option<String>,
    is_loading: bool,
    is_audible: bool,
    is_pinned: bool,
    can_go_back: bool,
    can_go_forward: bool,
    sleep_state: TabSleepState,
    last_active: Instant,
    shields_blocked: u64,
    /// `None` for Zero-WebView `brave://newtab` tabs AND for `Unloaded` tabs.
    webview: Option<ChildWebView>,
}

impl TabState {
    fn to_summary(&self, is_active: bool, shields: &ShieldsEngine) -> TabSummary {
        let shields_enabled = if webview::is_internal_or_chrome_url(&self.url) {
            shields.default_enabled()
        } else {
            shields.is_shields_enabled_for(&self.url)
        };

        TabSummary {
            id: self.id,
            title: self.title.clone(),
            url: self.url.clone(),
            favicon: self.favicon.clone(),
            is_active,
            is_loading: self.is_loading,
            is_audible: self.is_audible,
            is_pinned: self.is_pinned,
            can_go_back: self.can_go_back,
            can_go_forward: self.can_go_forward,
            sleep_state: self.sleep_state,
            shields_blocked: self.shields_blocked,
            shields_enabled,
        }
    }
}

struct BrowserWindow {
    tao_id: tao::window::WindowId,
    window: Window,
    is_private: bool,
    chrome: ChildWebView,
    tabs: Vec<TabState>,
    active_tab: Option<TabId>,
    side_panel: SidePanelKind,
    autocomplete_height_px: u32,
    last_maximized: bool,
    is_fullscreen: bool,
    is_focused: bool,
    modifiers: ModifiersState,
}

impl BrowserWindow {
    fn logical_size(&self) -> Option<(f64, f64)> {
        let phys = self.window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return None;
        }
        let scale = self.window.scale_factor().max(0.5);
        let logical: LogicalSize<f64> = phys.to_logical(scale);
        Some((logical.width, logical.height))
    }

    fn chrome_rect(&self) -> Option<Rect> {
        let (w, h) = self.logical_size()?;
        Some(webview::make_logical_rect(0.0, 0.0, w, h))
    }

    fn content_rect(&self, sidebar_visible: bool) -> Option<Rect> {
        let (w, h) = self.logical_size()?;
        let (x, y, cw, ch) = compute_content_bounds(
            w,
            h,
            self.autocomplete_height_px,
            sidebar_visible,
            self.side_panel != SidePanelKind::None,
        );
        Some(webview::make_logical_rect(x, y, cw, ch))
    }

    fn sync_layout(&self, sidebar_visible: bool) {
        let Some(chrome_rect) = self.chrome_rect() else {
            return;
        };
        let _ = self.chrome.set_bounds(chrome_rect);
        self.chrome.set_z_order(ZOrder::Bottom);

        if let Some(content_rect) = self.content_rect(sidebar_visible) {
            if let Some(active) = self.active_tab_ref() {
                if let Some(wv) = &active.webview {
                    let _ = wv.set_bounds(content_rect);
                    wv.set_z_order(ZOrder::Top);
                }
            }
        }
    }

    fn active_tab_ref(&self) -> Option<&TabState> {
        let active_id = self.active_tab?;
        self.tabs.iter().find(|t| t.id == active_id)
    }

    fn tab_mut(&mut self, tab_id: TabId) -> Option<&mut TabState> {
        self.tabs.iter_mut().find(|t| t.id == tab_id)
    }

    fn emit_chrome(&self, event: &UiEvent) {
        if let Ok(script) = ui::ui_event_script(event) {
            let _ = self.chrome.evaluate_script(&script);
        }
    }

    fn emit_to_ntp_tabs(&self, event: &UiEvent) {
        self.emit_chrome(event);
    }

    fn summaries(&self, shields: &ShieldsEngine) -> Vec<TabSummary> {
        self.tabs
            .iter()
            .map(|t| t.to_summary(self.active_tab == Some(t.id), shields))
            .collect()
    }
}

#[derive(Default)]
struct PendingStatsBatch {
    db_ads: u64,
    db_trackers: u64,
    db_https_upgrades: u64,
    dirty_tabs: HashSet<(WindowId, TabId)>,
    ntp_stats_dirty: bool,
    flush_scheduled: bool,
}

impl PendingStatsBatch {
    fn has_db_deltas(&self) -> bool {
        (self.db_ads | self.db_trackers | self.db_https_upgrades) != 0
    }

    fn is_dirty(&self) -> bool {
        self.has_db_deltas() || !self.dirty_tabs.is_empty() || self.ntp_stats_dirty
    }
}

struct BrowserApp {
    config: AppConfig,
    storage: Storage,
    shields: ShieldsEngine,
    memory_saver: MemorySaver,
    settings: AppSettings,
    https_upgrade_enabled: Arc<AtomicBool>,
    shared_stats: Arc<RwLock<ShieldStats>>,
    shared_wallpaper_file: Arc<RwLock<Option<String>>>,
    wallpaper_version: u64,
    pending_stats: PendingStatsBatch,
    flush_notify_tx: mpsc::Sender<()>,
    window_icon: Option<Icon>,
    pool: WebViewProfilePool,
    proxy: EventLoopProxy<AppEvent>,
    windows: HashMap<WindowId, BrowserWindow>,
    tao_to_win: HashMap<tao::window::WindowId, WindowId>,
    downloads: Vec<DownloadItem>,
    unpacked_ext_paths: HashMap<String, String>,
    startup_extensions_restored: bool,
    instance_guard: Option<SingleInstanceGuard>,
    next_window_id: u64,
    next_tab_id: u64,
}

impl BrowserApp {
    fn new(
        config: AppConfig,
        proxy: EventLoopProxy<AppEvent>,
        flush_notify_tx: mpsc::Sender<()>,
    ) -> Result<Self, String> {
        config
            .ensure_dirs()
            .map_err(|e| format!("failed to initialize data directory: {e}"))?;

        let storage = Storage::open(&config.db_path())
            .map_err(|e| format!("failed to open SQLite database: {e}"))?;

        let mut settings = storage.get_settings().unwrap_or_default();
        settings.sanitize();
        let stats = storage.get_stats().unwrap_or_default();
        let disabled_domains = storage.list_disabled_shield_domains().unwrap_or_default();

        let shields = ShieldsEngine::load_or_bundled(&config.adblock_cache_path());
        shields.set_default_enabled(settings.shields_enabled_default);
        shields.set_exceptions(disabled_domains);

        let _ = shields::updater::spawn_background_update(
            config.adblock_cache_path(),
            shields.clone(),
        );

        let memory_saver = MemorySaver::from_settings(&settings);
        let https_upgrade_enabled = Arc::new(AtomicBool::new(settings.https_upgrade_enabled));
        let shared_stats = Arc::new(RwLock::new(stats));
        let shared_wallpaper_file = Arc::new(RwLock::new(settings.custom_wallpaper_file.clone()));
        let pool = WebViewProfilePool::new(config.webview_data_dir());

        let (icon_rgba, icon_w, icon_h) = config::app_icon_rgba();
        let window_icon = Icon::from_rgba(icon_rgba, icon_w, icon_h).ok();

        Ok(Self {
            config,
            storage,
            shields,
            memory_saver,
            settings,
            https_upgrade_enabled,
            shared_stats,
            shared_wallpaper_file,
            wallpaper_version: 1,
            pending_stats: PendingStatsBatch::default(),
            flush_notify_tx,
            window_icon,
            pool,
            proxy,
            windows: HashMap::new(),
            tao_to_win: HashMap::new(),
            downloads: Vec::new(),
            unpacked_ext_paths: HashMap::new(),
            startup_extensions_restored: false,
            instance_guard: None,
            next_window_id: 1,
            next_tab_id: 1,
        })
    }

    fn make_wallpaper_loader(&self) -> WallpaperLoader {
        let cfg = self.config.clone();
        let file_ref = Arc::clone(&self.shared_wallpaper_file);
        Arc::new(move || {
            let filename = file_ref.read().ok()?.clone()?;
            cfg.load_custom_wallpaper(&filename)
        })
    }

    fn custom_wallpaper_url(&self) -> Option<String> {
        self.settings
            .custom_wallpaper_file
            .as_ref()
            .filter(|f| !f.trim().is_empty())
            .map(|_| format!("/wallpaper?v={}", self.wallpaper_version))
    }

    fn alloc_window_id(&mut self) -> WindowId {
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;
        id
    }

    fn alloc_tab_id(&mut self) -> TabId {
        let id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        id
    }

    fn current_stats(&self) -> ShieldStats {
        self.shared_stats
            .read()
            .map(|s| *s)
            .unwrap_or_default()
    }

    fn is_url_bookmarked(&self, url: &str) -> bool {
        if webview::is_internal_or_chrome_url(url) {
            return false;
        }
        self.storage.is_bookmarked(url).unwrap_or(false)
    }

    fn schedule_stats_flush(&mut self) {
        if !self.pending_stats.flush_scheduled {
            self.pending_stats.flush_scheduled = true;
            let _ = self.flush_notify_tx.send(());
        }
    }

    fn flush_pending_stats(&mut self) {
        self.pending_stats.flush_scheduled = false;
        if !self.pending_stats.is_dirty() {
            return;
        }

        if self.pending_stats.has_db_deltas() {
            let ads = std::mem::take(&mut self.pending_stats.db_ads);
            let trackers = std::mem::take(&mut self.pending_stats.db_trackers);
            let https = std::mem::take(&mut self.pending_stats.db_https_upgrades);
            let _ = self.storage.increment_stats(ads, trackers, https);
        }

        let dirty_tabs: Vec<(WindowId, TabId)> = self.pending_stats.dirty_tabs.drain().collect();
        for (win_id, tab_id) in dirty_tabs {
            self.push_shields_update_for_tab(win_id, tab_id);
        }

        if self.pending_stats.ntp_stats_dirty {
            self.pending_stats.ntp_stats_dirty = false;
            self.broadcast_stats_to_ntps(self.current_stats());
        }
    }

    fn create_window(
        &mut self,
        target: &EventLoopWindowTarget<AppEvent>,
        is_private: bool,
        initial_url: Option<String>,
    ) -> Result<WindowId, String> {
        let window_id = self.alloc_window_id();
        let title = if is_private {
            "Brave Rust — Private"
        } else {
            "Brave Rust"
        };

        let mut builder = WindowBuilder::new()
            .with_title(title)
            .with_decorations(false)
            .with_resizable(true)
            .with_inner_size(LogicalSize::new(DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT))
            .with_min_inner_size(LogicalSize::new(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT));
        if let Some(icon) = self.window_icon.clone() {
            builder = builder.with_window_icon(Some(icon));
        }

        let window = builder
            .build(target)
            .map_err(|e| format!("failed to build window: {e}"))?;

        webview::apply_window_polish(&window, is_private);

        let tao_id = window.id();
        let scale = window.scale_factor().max(0.5);
        let logical: LogicalSize<f64> = window.inner_size().to_logical(scale);
        let chrome_rect = webview::make_logical_rect(0.0, 0.0, logical.width, logical.height);

        let wallpaper_loader = self.make_wallpaper_loader();
        let proxy_ipc = self.proxy.clone();
        let proxy_key = self.proxy.clone();
        let chrome = ChildWebView::create_chrome(
            &window,
            &mut self.pool,
            is_private,
            chrome_rect,
            wallpaper_loader,
            move |raw| {
                let _ = proxy_ipc.send_event(AppEvent::IpcCommand {
                    window_id,
                    from_ntp_tab: None,
                    raw,
                });
            },
            move |shortcut| {
                let _ = proxy_key.send_event(AppEvent::Shortcut {
                    window_id,
                    shortcut,
                });
            },
        )
        .map_err(|e| format!("failed to build Chrome WebView: {e}"))?;

        let is_maximized = window.is_maximized();
        let browser_win = BrowserWindow {
            tao_id,
            window,
            is_private,
            chrome,
            tabs: Vec::new(),
            active_tab: None,
            side_panel: SidePanelKind::None,
            autocomplete_height_px: 0,
            last_maximized: is_maximized,
            is_fullscreen: false,
            is_focused: true,
            modifiers: ModifiersState::empty(),
        };

        self.tao_to_win.insert(tao_id, window_id);
        self.windows.insert(window_id, browser_win);

        // Restore persisted unpacked Chromium extensions into the Normal profile once on startup.
        if !is_private && !self.startup_extensions_restored {
            self.startup_extensions_restored = true;
            self.restore_persisted_extensions(window_id);
        }

        let start_url = initial_url.unwrap_or_else(|| NEWTAB_URL.to_string());
        self.open_tab(window_id, Some(start_url), true);

        Ok(window_id)
    }

    fn restore_persisted_extensions(&mut self, window_id: WindowId) {
        let saved = self.storage.list_unpacked_extensions().unwrap_or_default();
        if saved.is_empty() {
            return;
        }
        let Some(win) = self.windows.get(&window_id) else {
            return;
        };
        if !win.chrome.supports_browser_extensions() {
            return;
        }

        for (folder_path, _enabled) in saved {
            if !std::path::Path::new(&folder_path).is_dir() {
                continue;
            }
            let proxy = self.proxy.clone();
            let path_clone = folder_path.clone();
            win.chrome.add_browser_extension(&folder_path, move |res| {
                let _ = proxy.send_event(AppEvent::ExtensionLoaded {
                    window_id,
                    folder_path: path_clone,
                    result: res,
                });
            });
        }
    }

    fn build_content_webview(
        &mut self,
        window_id: WindowId,
        tab_id: TabId,
        logical_url: &str,
        visible: bool,
    ) -> Option<ChildWebView> {
        let sidebar_visible = self.settings.sidebar_visible;
        let zoom_percent = self.settings.zoom_percent;
        let win = self.windows.get(&window_id)?;
        let bounds = win.content_rect(sidebar_visible).unwrap_or_else(|| {
            let (x, y, cw, ch) = compute_content_bounds(
                DEFAULT_WINDOW_WIDTH,
                DEFAULT_WINDOW_HEIGHT,
                0,
                sidebar_visible,
                false,
            );
            webview::make_logical_rect(x, y, cw, ch)
        });
        let is_private = win.is_private;

        let callbacks = self.make_content_callbacks(window_id, tab_id);
        let shields = self.shields.clone();
        let https_flag = self.https_upgrade_enabled.clone();
        let shared_stats = self.shared_stats.clone();

        let win_ref = self.windows.get(&window_id)?;
        match ChildWebView::create_content(
            &win_ref.window,
            &mut self.pool,
            is_private,
            logical_url,
            bounds,
            visible,
            zoom_percent,
            shields,
            https_flag,
            shared_stats,
            callbacks,
        ) {
            Ok(wv) => Some(wv),
            Err(err) => {
                eprintln!("[shell] failed to create content webview for tab {tab_id:?}: {err}");
                None
            }
        }
    }

    fn make_content_callbacks(&self, window_id: WindowId, tab_id: TabId) -> ContentCallbacks {
        let p_ipc = self.proxy.clone();
        let p_title = self.proxy.clone();
        let p_load = self.proxy.clone();
        let p_src = self.proxy.clone();
        let p_hist = self.proxy.clone();
        let p_aud = self.proxy.clone();
        let p_fav = self.proxy.clone();
        let p_zoom = self.proxy.clone();
        let p_dl = self.proxy.clone();
        let p_blk = self.proxy.clone();
        let p_https = self.proxy.clone();
        let p_new = self.proxy.clone();
        let p_key = self.proxy.clone();

        ContentCallbacks {
            on_ipc: Box::new(move |raw| {
                let _ = p_ipc.send_event(AppEvent::IpcCommand {
                    window_id,
                    from_ntp_tab: Some(tab_id),
                    raw,
                });
            }),
            on_title_changed: Box::new(move |title| {
                let _ = p_title.send_event(AppEvent::TabTitleChanged {
                    window_id,
                    tab_id,
                    title,
                });
            }),
            on_page_load: Box::new(move |event, url| {
                let _ = p_load.send_event(AppEvent::TabPageLoad {
                    window_id,
                    tab_id,
                    event,
                    url,
                });
            }),
            on_source_changed: Box::new(move |url| {
                let _ = p_src.send_event(AppEvent::TabSourceChanged {
                    window_id,
                    tab_id,
                    url,
                });
            }),
            on_history_changed: Box::new(move |can_go_back, can_go_forward| {
                let _ = p_hist.send_event(AppEvent::TabHistoryChanged {
                    window_id,
                    tab_id,
                    can_go_back,
                    can_go_forward,
                });
            }),
            on_audio_changed: Box::new(move |is_audible| {
                let _ = p_aud.send_event(AppEvent::TabAudioChanged {
                    window_id,
                    tab_id,
                    is_audible,
                });
            }),
            on_favicon_changed: Box::new(move |favicon| {
                let _ = p_fav.send_event(AppEvent::FaviconChanged {
                    window_id,
                    tab_id,
                    favicon,
                });
            }),
            on_zoom_changed: Box::new(move |zoom_percent| {
                let _ = p_zoom.send_event(AppEvent::ZoomFactorChanged {
                    window_id,
                    tab_id,
                    zoom_percent,
                });
            }),
            on_download_update: Box::new(move |item| {
                let _ = p_dl.send_event(AppEvent::DownloadUpdated { item });
            }),
            on_shield_blocked: Box::new(move |kind| {
                let _ = p_blk.send_event(AppEvent::ShieldBlocked {
                    window_id,
                    tab_id,
                    kind,
                });
            }),
            on_https_upgrade: Box::new(move |upgraded_url| {
                let _ = p_https.send_event(AppEvent::HttpsUpgrade {
                    window_id,
                    tab_id,
                    upgraded_url,
                });
            }),
            on_new_tab_requested: Box::new(move |url| {
                let _ = p_new.send_event(AppEvent::OpenUrlInNewTab { window_id, url });
            }),
            on_shortcut: Box::new(move |shortcut| {
                let _ = p_key.send_event(AppEvent::Shortcut {
                    window_id,
                    shortcut,
                });
            }),
        }
    }

    fn sync_all_window_layouts(&self) {
        let sidebar_visible = self.settings.sidebar_visible;
        for win in self.windows.values() {
            win.sync_layout(sidebar_visible);
        }
    }

    fn apply_builtin_extensions_to_tab(&self, tab: &TabState) {
        if webview::is_internal_or_chrome_url(&tab.url) {
            return;
        }
        if let Some(wv) = &tab.webview {
            let script = webview::builtin_extensions_sync_script(
                &self.settings.enabled_builtin_extensions,
                &tab.url,
            );
            let _ = wv.evaluate_script(&script);
        }
    }

    fn apply_builtin_extensions_to_all_tabs(&self) {
        for win in self.windows.values() {
            for tab in &win.tabs {
                self.apply_builtin_extensions_to_tab(tab);
            }
        }
    }

    fn open_tab(&mut self, window_id: WindowId, url: Option<String>, activate: bool) -> Option<TabId> {
        self.flush_pending_stats();

        let logical_url = match url {
            Some(raw) if !raw.trim().is_empty() => {
                config::normalize_omnibox_input(&raw, &self.settings.search_engine)
            }
            _ => NEWTAB_URL.to_string(),
        };

        let is_ntp = webview::is_newtab_url(&logical_url);
        let default_title = if is_ntp {
            "New Tab".to_string()
        } else {
            config::extract_domain(&logical_url).unwrap_or_else(|| logical_url.clone())
        };

        let tab_id = self.alloc_tab_id();

        if activate {
            if let Some(win) = self.windows.get_mut(&window_id) {
                if let Some(prev_id) = win.active_tab {
                    if let Some(prev) = win.tab_mut(prev_id) {
                        prev.last_active = Instant::now();
                        if let Some(wv) = &prev.webview {
                            let _ = wv.set_visible(false);
                            if !prev.is_audible && !wv.is_playing_audio() {
                                wv.set_memory_usage_low(true);
                            }
                        }
                    }
                }
            }
        }

        let webview = if is_ntp {
            None
        } else {
            self.build_content_webview(window_id, tab_id, &logical_url, activate)
        };

        let tab = TabState {
            id: tab_id,
            title: default_title,
            url: logical_url,
            favicon: None,
            is_loading: !is_ntp,
            is_audible: false,
            is_pinned: false,
            can_go_back: false,
            can_go_forward: false,
            sleep_state: TabSleepState::Active,
            last_active: Instant::now(),
            shields_blocked: 0,
            webview,
        };

        let sidebar_visible = self.settings.sidebar_visible;
        if let Some(win) = self.windows.get_mut(&window_id) {
            win.tabs.push(tab);
            if activate || win.active_tab.is_none() {
                win.active_tab = Some(tab_id);
                win.autocomplete_height_px = 0;
            }
            win.sync_layout(sidebar_visible);
            if is_ntp && activate {
                let _ = win.chrome.focus();
            }
        }

        if !is_ntp {
            self.run_memory_saver_tick_inner(false);
        }

        self.push_tabs_updated(window_id);
        self.push_active_shields_update(window_id);
        Some(tab_id)
    }

    fn select_tab(&mut self, window_id: WindowId, tab_id: TabId) {
        self.flush_pending_stats();

        let Some((prev_id, is_ntp, needs_recreate, recreate_url, was_suspended)) =
            self.windows.get(&window_id).and_then(|win| {
                let target = win.tabs.iter().find(|t| t.id == tab_id)?;
                let ntp = webview::is_newtab_url(&target.url);
                Some((
                    win.active_tab,
                    ntp,
                    !ntp && (target.webview.is_none() || target.sleep_state == TabSleepState::Unloaded),
                    target.url.clone(),
                    target.sleep_state == TabSleepState::Suspended,
                ))
            })
        else {
            return;
        };

        let sidebar_visible = self.settings.sidebar_visible;
        let zoom_percent = self.settings.zoom_percent;

        if prev_id == Some(tab_id) && !needs_recreate && !was_suspended {
            if let Some(win) = self.windows.get(&window_id) {
                win.sync_layout(sidebar_visible);
                if is_ntp {
                    let _ = win.chrome.focus();
                } else if let Some(active) = win.active_tab_ref() {
                    if let Some(wv) = &active.webview {
                        wv.set_memory_usage_low(false);
                        wv.set_zoom(zoom_percent);
                        let _ = wv.set_visible(true);
                        let _ = wv.focus();
                    }
                }
            }
            return;
        }

        if let Some(old_id) = prev_id {
            if old_id != tab_id {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(old) = win.tab_mut(old_id) {
                        old.last_active = Instant::now();
                        if let Some(wv) = &old.webview {
                            let _ = wv.set_visible(false);
                            if !old.is_audible && !wv.is_playing_audio() {
                                wv.set_memory_usage_low(true);
                            }
                        }
                    }
                }
            }
        }

        let recreated_wv = if needs_recreate {
            self.build_content_webview(window_id, tab_id, &recreate_url, true)
        } else {
            None
        };

        if let Some(win) = self.windows.get_mut(&window_id) {
            win.active_tab = Some(tab_id);
            win.autocomplete_height_px = 0;

            if let Some(tab) = win.tab_mut(tab_id) {
                tab.last_active = Instant::now();
                if is_ntp {
                    drop(tab.webview.take());
                    tab.sleep_state = TabSleepState::Active;
                } else if let Some(wv) = recreated_wv {
                    tab.webview = Some(wv);
                    tab.sleep_state = TabSleepState::Active;
                    tab.is_loading = true;
                    tab.shields_blocked = 0;
                } else if was_suspended {
                    if let Some(wv) = &tab.webview {
                        wv.resume();
                        wv.set_zoom(zoom_percent);
                    }
                    tab.sleep_state = TabSleepState::Active;
                } else if let Some(wv) = &tab.webview {
                    wv.set_memory_usage_low(false);
                    wv.set_zoom(zoom_percent);
                    let _ = wv.set_visible(true);
                }
            }

            win.sync_layout(sidebar_visible);
            if is_ntp {
                let _ = win.chrome.focus();
            } else if let Some(active) = win.active_tab_ref() {
                if let Some(wv) = &active.webview {
                    let _ = wv.focus();
                }
            }
        }

        if needs_recreate {
            self.run_memory_saver_tick_inner(false);
        }

        self.push_tabs_updated(window_id);
        self.push_active_shields_update(window_id);
    }

    fn close_tab(
        &mut self,
        window_id: WindowId,
        tab_id: TabId,
        control_flow: &mut ControlFlow,
    ) {
        self.flush_pending_stats();

        let (next_active, dropped_webview) = {
            let Some(win) = self.windows.get_mut(&window_id) else {
                return;
            };
            let Some(idx) = win.tabs.iter().position(|t| t.id == tab_id) else {
                return;
            };
            let was_active = win.active_tab == Some(tab_id);
            let removed = win.tabs.remove(idx);
            let had_wv = removed.webview.is_some();
            drop(removed);

            let next = if win.tabs.is_empty() {
                win.active_tab = None;
                None
            } else if was_active {
                let next_idx = idx.min(win.tabs.len() - 1);
                Some(win.tabs[next_idx].id)
            } else {
                win.active_tab
            };
            (next, had_wv)
        };

        let is_empty = self
            .windows
            .get(&window_id)
            .map(|w| w.tabs.is_empty())
            .unwrap_or(true);

        if is_empty {
            self.close_window(window_id, control_flow);
            return;
        }

        if let Some(next_id) = next_active {
            let currently_active = self.windows.get(&window_id).and_then(|w| w.active_tab);
            if currently_active != Some(next_id) {
                self.select_tab(window_id, next_id);
                if dropped_webview {
                    webview::trim_process_tree_memory();
                    self.push_memory_info();
                }
                return;
            }
        }

        if dropped_webview {
            webview::trim_process_tree_memory();
        }
        self.push_tabs_updated(window_id);
        self.push_active_shields_update(window_id);
        self.push_memory_info();
    }

    fn cleanup_instance_lock(&mut self) {
        self.instance_guard.take();
    }

    fn preferred_external_window(&self) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, w)| !w.is_private && w.is_focused)
            .or_else(|| self.windows.iter().find(|(_, w)| !w.is_private))
            .or_else(|| self.windows.iter().next())
            .map(|(&id, _)| id)
    }

    fn close_window(&mut self, window_id: WindowId, control_flow: &mut ControlFlow) {
        self.flush_pending_stats();

        if let Some(win) = self.windows.remove(&window_id) {
            self.tao_to_win.remove(&win.tao_id);
            drop(win);
        }
        if self.windows.is_empty() {
            self.cleanup_instance_lock();
            *control_flow = ControlFlow::Exit;
        } else {
            webview::trim_process_tree_memory();
            self.push_memory_info();
        }
    }

    fn cycle_tab(&mut self, window_id: WindowId, delta: isize) {
        let next_id = self.windows.get(&window_id).and_then(|win| {
            let len = win.tabs.len();
            if len <= 1 {
                return None;
            }
            let cur = win
                .active_tab
                .and_then(|id| win.tabs.iter().position(|t| t.id == id))
                .unwrap_or(0);
            let next = (cur as isize + delta).rem_euclid(len as isize) as usize;
            Some(win.tabs[next].id)
        });

        if let Some(tab_id) = next_id {
            self.select_tab(window_id, tab_id);
        }
    }

    fn navigate_active_tab(&mut self, window_id: WindowId, raw_input: &str) {
        self.flush_pending_stats();

        let Some(active_id) = self.windows.get(&window_id).and_then(|w| w.active_tab) else {
            self.open_tab(window_id, Some(raw_input.to_string()), true);
            return;
        };

        let mut target_url =
            config::normalize_omnibox_input(raw_input, &self.settings.search_engine);

        if !webview::is_internal_or_chrome_url(&target_url)
            && self.https_upgrade_enabled.load(Ordering::Relaxed)
            && self.shields.is_shields_enabled_for(&target_url)
        {
            if let Some(upgraded) = shields::maybe_upgrade_https(&target_url, true) {
                target_url = upgraded;
                self.buffer_https_upgrade(window_id, active_id);
            }
        }

        let is_ntp = webview::is_newtab_url(&target_url);
        let sidebar_visible = self.settings.sidebar_visible;

        if is_ntp {
            let mut dropped_wv = false;
            if let Some(win) = self.windows.get_mut(&window_id) {
                win.autocomplete_height_px = 0;
                if let Some(tab) = win.tab_mut(active_id) {
                    dropped_wv = tab.webview.take().is_some();
                    tab.url = NEWTAB_URL.to_string();
                    tab.title = "New Tab".to_string();
                    tab.favicon = None;
                    tab.shields_blocked = 0;
                    tab.is_loading = false;
                    tab.is_audible = false;
                    tab.can_go_back = false;
                    tab.can_go_forward = false;
                    tab.sleep_state = TabSleepState::Active;
                    tab.last_active = Instant::now();
                }
                win.sync_layout(sidebar_visible);
                let _ = win.chrome.focus();
            }
            if dropped_wv {
                webview::trim_process_tree_memory();
                self.push_memory_info();
            }
            self.push_tabs_updated(window_id);
            self.push_active_shields_update(window_id);
            return;
        }

        let needs_create = self
            .windows
            .get(&window_id)
            .and_then(|w| w.active_tab_ref())
            .map(|t| t.webview.is_none())
            .unwrap_or(false);

        let created = if needs_create {
            self.build_content_webview(window_id, active_id, &target_url, true)
        } else {
            None
        };

        if let Some(win) = self.windows.get_mut(&window_id) {
            win.autocomplete_height_px = 0;
            if let Some(tab) = win.tab_mut(active_id) {
                if config::extract_domain(&tab.url) != config::extract_domain(&target_url) {
                    tab.favicon = None;
                }
                tab.url = target_url.clone();
                tab.shields_blocked = 0;
                tab.is_loading = true;
                tab.sleep_state = TabSleepState::Active;
                tab.last_active = Instant::now();

                if let Some(wv) = created {
                    tab.webview = Some(wv);
                } else if let Some(wv) = &tab.webview {
                    wv.set_memory_usage_low(false);
                    let _ = wv.load_url(&target_url);
                }
            }
            win.sync_layout(sidebar_visible);
            if let Some(active) = win.active_tab_ref() {
                if let Some(wv) = &active.webview {
                    let _ = wv.focus();
                }
            }
        }

        if needs_create {
            self.run_memory_saver_tick_inner(false);
        }

        self.push_tabs_updated(window_id);
        self.push_active_shields_update(window_id);
    }

    fn set_zoom_delta(&mut self, window_id: WindowId, delta: i16) {
        let next = if delta == 0 {
            100u16
        } else {
            (self.settings.zoom_percent as i32 + delta as i32).clamp(50, 200) as u16
        };
        if next == self.settings.zoom_percent && delta != 0 {
            return;
        }
        self.apply_zoom_percent(window_id, next, true);
    }

    fn apply_zoom_percent(&mut self, window_id: WindowId, zoom_percent: u16, force_apply: bool) {
        let clamped = zoom_percent.clamp(50, 200);
        if !force_apply && clamped == self.settings.zoom_percent {
            return;
        }
        self.settings.zoom_percent = clamped;

        let is_private = self
            .windows
            .get(&window_id)
            .map(|w| w.is_private)
            .unwrap_or(false);
        if !is_private {
            let _ = self.storage.save_settings(&self.settings);
        }

        for win in self.windows.values() {
            for tab in &win.tabs {
                if let Some(wv) = &tab.webview {
                    wv.set_zoom(clamped);
                }
            }
            win.emit_chrome(&UiEvent::ZoomChanged {
                zoom_percent: clamped,
            });
        }
    }

    fn toggle_fullscreen(&mut self, window_id: WindowId) {
        let sidebar_visible = self.settings.sidebar_visible;
        if let Some(win) = self.windows.get_mut(&window_id) {
            let next = !win.is_fullscreen;
            win.is_fullscreen = next;
            if next {
                win.window
                    .set_fullscreen(Some(Fullscreen::Borderless(None)));
            } else {
                win.window.set_fullscreen(None);
            }
            webview::update_window_corners(&win.window, next || win.window.is_maximized());
            win.sync_layout(sidebar_visible);
            win.emit_chrome(&UiEvent::FullscreenChanged {
                is_fullscreen: next,
            });
        }
    }

    fn broadcast_wallpaper_updated(&self) {
        let event = UiEvent::WallpaperUpdated {
            preset: self.settings.wallpaper_preset.clone(),
            custom_url: self.custom_wallpaper_url(),
            dim: self.settings.wallpaper_dim,
            glass_style: self.settings.glass_style.clone(),
        };
        let settings_ev = UiEvent::SettingsUpdated {
            settings: self.settings.clone(),
        };
        for win in self.windows.values() {
            win.emit_chrome(&event);
            win.emit_chrome(&settings_ev);
        }
    }

    fn broadcast_downloads_list(&self) {
        let event = UiEvent::DownloadsList {
            downloads: self.downloads.clone(),
        };
        for win in self.windows.values() {
            win.emit_chrome(&event);
        }
    }

    fn request_extensions_list(&self, window_id: Option<WindowId>, notice: Option<String>) {
        let target_win = window_id
            .and_then(|id| self.windows.get(&id))
            .or_else(|| self.windows.values().find(|w| !w.is_private))
            .or_else(|| self.windows.values().next());

        let Some(win) = target_win else {
            return;
        };

        if !win.chrome.supports_browser_extensions() {
            self.emit_extensions_list(window_id, Vec::new(), false, notice);
            return;
        }

        let proxy = self.proxy.clone();
        win.chrome.get_browser_extensions(move |res| {
            let _ = proxy.send_event(AppEvent::ExtensionsFetched {
                window_id,
                result: res,
                notice,
            });
        });
    }

    fn emit_extensions_list(
        &self,
        window_id: Option<WindowId>,
        webview_exts: Vec<WebViewExtension>,
        supported: bool,
        error: Option<String>,
    ) {
        let mut extensions =
            webview::builtin_extensions_catalog(&self.settings.enabled_builtin_extensions);

        for ext in webview_exts {
            let path = self.unpacked_ext_paths.get(&ext.id).cloned();
            extensions.push(ExtensionInfo {
                id: ext.id,
                name: if ext.name.trim().is_empty() {
                    "Unpacked Extension".to_string()
                } else {
                    ext.name
                },
                version: "MV3".to_string(),
                description: path
                    .as_deref()
                    .map(|p| format!("Unpacked Chromium extension ({p})"))
                    .unwrap_or_else(|| "Unpacked Chromium extension".to_string()),
                enabled: ext.enabled,
                is_builtin: false,
                path,
            });
        }

        let event = UiEvent::ExtensionsList {
            extensions,
            webview_extensions_supported: supported,
            error,
        };

        if let Some(wid) = window_id {
            if let Some(win) = self.windows.get(&wid) {
                win.emit_chrome(&event);
            }
        } else {
            for win in self.windows.values() {
                win.emit_chrome(&event);
            }
        }
    }

    fn toggle_side_panel_to(&mut self, window_id: WindowId, panel: SidePanelKind, force_open: bool) {
        self.flush_pending_stats();

        let sidebar_visible = self.settings.sidebar_visible;
        let new_panel = if let Some(win) = self.windows.get_mut(&window_id) {
            win.side_panel = if !force_open && win.side_panel == panel {
                SidePanelKind::None
            } else {
                panel
            };
            win.sync_layout(sidebar_visible);
            win.emit_chrome(&UiEvent::SidePanelChanged {
                panel: win.side_panel,
            });
            win.side_panel
        } else {
            return;
        };

        match new_panel {
            SidePanelKind::Shields => self.push_active_shields_update(window_id),
            SidePanelKind::Bookmarks => self.push_bookmarks_list(window_id),
            SidePanelKind::History => self.push_history_list(window_id, None, 100),
            SidePanelKind::Downloads => {
                if let Some(win) = self.windows.get(&window_id) {
                    win.emit_chrome(&UiEvent::DownloadsList {
                        downloads: self.downloads.clone(),
                    });
                }
            }
            SidePanelKind::Extensions => self.request_extensions_list(Some(window_id), None),
            SidePanelKind::Settings => {
                if let Some(win) = self.windows.get(&window_id) {
                    win.emit_chrome(&UiEvent::SettingsUpdated {
                        settings: self.settings.clone(),
                    });
                    win.emit_chrome(&UiEvent::MemoryUpdated {
                        memory: self.compute_memory_info(),
                    });
                }
            }
            SidePanelKind::Menu => {
                if let Some(win) = self.windows.get(&window_id) {
                    win.emit_chrome(&UiEvent::ZoomChanged {
                        zoom_percent: self.settings.zoom_percent,
                    });
                    win.emit_chrome(&UiEvent::FullscreenChanged {
                        is_fullscreen: win.is_fullscreen,
                    });
                }
            }
            SidePanelKind::None => {}
        }
    }

    fn buffer_https_upgrade(&mut self, window_id: WindowId, tab_id: TabId) {
        let is_private = self
            .windows
            .get(&window_id)
            .map(|w| w.is_private)
            .unwrap_or(false);

        if let Ok(mut guard) = self.shared_stats.write() {
            guard.https_upgrades = guard.https_upgrades.saturating_add(1);
        }

        if !is_private {
            self.pending_stats.db_https_upgrades =
                self.pending_stats.db_https_upgrades.saturating_add(1);
        }
        self.pending_stats.dirty_tabs.insert((window_id, tab_id));
        self.pending_stats.ntp_stats_dirty = true;
        self.schedule_stats_flush();
    }

    fn handle_shield_blocked(&mut self, window_id: WindowId, tab_id: TabId, kind: BlockKind) {
        let is_private = match self.windows.get_mut(&window_id) {
            Some(win) => {
                if let Some(tab) = win.tab_mut(tab_id) {
                    tab.shields_blocked = tab.shields_blocked.saturating_add(1);
                }
                win.is_private
            }
            None => return,
        };

        let (ads_delta, trackers_delta) = match kind {
            BlockKind::Ad => (1u64, 0u64),
            BlockKind::Tracker => (0u64, 1u64),
        };

        if let Ok(mut guard) = self.shared_stats.write() {
            guard.ads_blocked = guard.ads_blocked.saturating_add(ads_delta);
            guard.trackers_blocked = guard.trackers_blocked.saturating_add(trackers_delta);
            guard.total_blocked = guard.total_blocked.saturating_add(ads_delta + trackers_delta);
        }

        if !is_private {
            self.pending_stats.db_ads = self.pending_stats.db_ads.saturating_add(ads_delta);
            self.pending_stats.db_trackers =
                self.pending_stats.db_trackers.saturating_add(trackers_delta);
        }

        self.pending_stats.dirty_tabs.insert((window_id, tab_id));
        self.pending_stats.ntp_stats_dirty = true;
        self.schedule_stats_flush();
    }

    fn collect_tab_activities(&mut self) -> (Vec<TabActivity>, HashMap<TabId, WindowId>) {
        let mut activities = Vec::new();
        let mut tab_owner: HashMap<TabId, WindowId> = HashMap::new();
        let now = Instant::now();

        for (&win_id, win) in &mut self.windows {
            for tab in &mut win.tabs {
                let is_active = win.active_tab == Some(tab.id);
                if let Some(wv) = &tab.webview {
                    tab.is_audible = wv.is_playing_audio();
                } else {
                    tab.is_audible = false;
                }
                if is_active {
                    tab.last_active = now;
                }

                activities.push(TabActivity {
                    id: tab.id,
                    url: tab.url.clone(),
                    state: tab.sleep_state,
                    last_active: tab.last_active,
                    is_active,
                    is_audible: tab.is_audible,
                    is_pinned: tab.is_pinned,
                });
                tab_owner.insert(tab.id, win_id);
            }
        }

        (activities, tab_owner)
    }

    fn apply_sleep_actions(
        &mut self,
        actions: Vec<SleepAction>,
        tab_owner: &HashMap<TabId, WindowId>,
    ) -> HashSet<WindowId> {
        let mut dirty_windows: HashSet<WindowId> = HashSet::new();
        for action in actions {
            match action {
                SleepAction::Suspend(tab_id) => {
                    if let Some(&win_id) = tab_owner.get(&tab_id) {
                        if let Some(win) = self.windows.get_mut(&win_id) {
                            if let Some(tab) = win.tab_mut(tab_id) {
                                if let Some(wv) = &tab.webview {
                                    wv.suspend();
                                }
                                tab.sleep_state = TabSleepState::Suspended;
                                dirty_windows.insert(win_id);
                            }
                        }
                    }
                }
                SleepAction::Unload(tab_id) => {
                    if let Some(&win_id) = tab_owner.get(&tab_id) {
                        if let Some(win) = self.windows.get_mut(&win_id) {
                            if let Some(tab) = win.tab_mut(tab_id) {
                                drop(tab.webview.take());
                                tab.sleep_state = TabSleepState::Unloaded;
                                tab.is_loading = false;
                                tab.is_audible = false;
                                dirty_windows.insert(win_id);
                            }
                        }
                    }
                }
            }
        }
        dirty_windows
    }

    fn any_settings_panel_open(&self) -> bool {
        self.windows
            .values()
            .any(|w| w.side_panel == SidePanelKind::Settings)
    }

    fn run_memory_saver_tick_inner(&mut self, flush_stats: bool) {
        if flush_stats {
            self.flush_pending_stats();
        }

        let (activities, tab_owner) = self.collect_tab_activities();
        let actions = self.memory_saver.evaluate(Instant::now(), &activities);
        let mut memory_changed = false;

        if !actions.is_empty() {
            let dirty_windows = self.apply_sleep_actions(actions, &tab_owner);
            if !dirty_windows.is_empty() {
                webview::trim_process_tree_memory();
                for win_id in dirty_windows {
                    self.push_tabs_updated(win_id);
                }
                memory_changed = true;
            }
        }

        if memory_changed || (flush_stats && self.any_settings_panel_open()) {
            self.push_memory_info();
        }
    }

    fn sleep_inactive_tabs_now(&mut self) {
        self.flush_pending_stats();

        let (activities, tab_owner) = self.collect_tab_activities();
        let actions = self.memory_saver.force_unload_inactive(&activities);
        let dirty_windows = self.apply_sleep_actions(actions, &tab_owner);

        webview::trim_process_tree_memory();

        for win_id in dirty_windows {
            self.push_tabs_updated(win_id);
        }
        self.push_memory_info();
    }

    fn compute_memory_info(&self) -> MemoryInfo {
        let mut active_tabs = 0u32;
        let mut suspended_tabs = 0u32;
        let mut unloaded_tabs = 0u32;
        for win in self.windows.values() {
            for tab in &win.tabs {
                match tab.sleep_state {
                    TabSleepState::Active => active_tabs += 1,
                    TabSleepState::Suspended => suspended_tabs += 1,
                    TabSleepState::Unloaded => unloaded_tabs += 1,
                }
            }
        }
        let (process_count, total_working_set_mb, total_private_mb) =
            webview::sample_process_tree_memory();
        MemoryInfo {
            total_working_set_mb,
            total_private_mb,
            process_count,
            active_tabs,
            suspended_tabs,
            unloaded_tabs,
        }
    }

    fn push_memory_info(&self) {
        if self.windows.is_empty() {
            return;
        }
        let memory = self.compute_memory_info();
        let event = UiEvent::MemoryUpdated { memory };
        for win in self.windows.values() {
            win.emit_chrome(&event);
        }
    }

    fn update_eco_qos(&self) {
        let any_focused = self.windows.values().any(|w| w.is_focused);
        webview::set_process_eco_qos(!any_focused);
        if !any_focused {
            let all_minimized = self
                .windows
                .values()
                .all(|w| w.window.is_minimized() || w.window.inner_size().width == 0);
            if all_minimized {
                webview::trim_process_tree_memory();
            }
        }
    }

    fn push_init_state(&self, window_id: WindowId) {
        let Some(win) = self.windows.get(&window_id) else {
            return;
        };
        let active_url = win
            .active_tab_ref()
            .map(|t| t.url.as_str())
            .unwrap_or(NEWTAB_URL);
        let event = UiEvent::InitState {
            window_id,
            is_private: win.is_private,
            is_maximized: win.window.is_maximized(),
            tabs: win.summaries(&self.shields),
            active_tab_id: win.active_tab,
            side_panel: win.side_panel,
            stats: self.current_stats(),
            settings: self.settings.clone(),
            is_portable: self.config.portable,
            data_dir: self.config.data_dir.display().to_string(),
            is_current_bookmarked: self.is_url_bookmarked(active_url),
        };
        win.emit_chrome(&event);
        win.emit_chrome(&UiEvent::WallpaperUpdated {
            preset: self.settings.wallpaper_preset.clone(),
            custom_url: self.custom_wallpaper_url(),
            dim: self.settings.wallpaper_dim,
            glass_style: self.settings.glass_style.clone(),
        });
        win.emit_chrome(&UiEvent::ZoomChanged {
            zoom_percent: self.settings.zoom_percent,
        });
        win.emit_chrome(&UiEvent::FullscreenChanged {
            is_fullscreen: win.is_fullscreen,
        });
        win.emit_chrome(&UiEvent::MemoryUpdated {
            memory: self.compute_memory_info(),
        });
    }

    fn push_tabs_updated(&self, window_id: WindowId) {
        let Some(win) = self.windows.get(&window_id) else {
            return;
        };
        let active_url = win
            .active_tab_ref()
            .map(|t| t.url.as_str())
            .unwrap_or(NEWTAB_URL);
        let event = UiEvent::TabsUpdated {
            tabs: win.summaries(&self.shields),
            active_tab_id: win.active_tab,
            is_current_bookmarked: self.is_url_bookmarked(active_url),
        };
        win.emit_chrome(&event);
    }

    fn push_single_tab_updated(&self, window_id: WindowId, tab_id: TabId) {
        let Some(win) = self.windows.get(&window_id) else {
            return;
        };
        let Some(tab) = win.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let summary = tab.to_summary(win.active_tab == Some(tab_id), &self.shields);
        win.emit_chrome(&UiEvent::TabUpdated { tab: summary });
    }

    fn push_active_shields_update(&self, window_id: WindowId) {
        let active_id = self.windows.get(&window_id).and_then(|w| w.active_tab);
        if let Some(tab_id) = active_id {
            self.push_shields_update_for_tab(window_id, tab_id);
        }
    }

    fn push_shields_update_for_tab(&self, window_id: WindowId, tab_id: TabId) {
        let Some(win) = self.windows.get(&window_id) else {
            return;
        };
        let Some(tab) = win.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };

        let domain = if webview::is_internal_or_chrome_url(&tab.url) {
            String::new()
        } else {
            config::extract_domain(&tab.url).unwrap_or_default()
        };
        let site_enabled = if domain.is_empty() {
            self.shields.default_enabled()
        } else {
            self.shields.is_shields_enabled_for(&domain)
        };

        win.emit_chrome(&UiEvent::ShieldsUpdated {
            tab_id,
            domain,
            site_enabled,
            tab_blocked: tab.shields_blocked,
            stats: self.current_stats(),
        });
    }

    fn push_bookmarks_list(&self, window_id: WindowId) {
        let Some(win) = self.windows.get(&window_id) else {
            return;
        };
        let bookmarks = self.storage.list_bookmarks().unwrap_or_default();
        let active_url = win
            .active_tab_ref()
            .map(|t| t.url.as_str())
            .unwrap_or(NEWTAB_URL);
        win.emit_chrome(&UiEvent::BookmarksList {
            bookmarks,
            is_current_bookmarked: self.is_url_bookmarked(active_url),
        });
    }

    fn push_history_list(&self, window_id: WindowId, query: Option<&str>, limit: usize) {
        let Some(win) = self.windows.get(&window_id) else {
            return;
        };
        let entries = self.storage.list_history(query, limit).unwrap_or_default();
        win.emit_chrome(&UiEvent::HistoryList { entries });
    }

    fn broadcast_stats_to_ntps(&self, stats: ShieldStats) {
        let event = UiEvent::StatsUpdated { stats };
        for win in self.windows.values() {
            win.emit_to_ntp_tabs(&event);
        }
    }

    fn handle_shortcut(
        &mut self,
        window_id: WindowId,
        shortcut: BrowserShortcut,
        target: &EventLoopWindowTarget<AppEvent>,
        control_flow: &mut ControlFlow,
    ) {
        match shortcut {
            BrowserShortcut::NewTab => {
                self.open_tab(window_id, None, true);
            }
            BrowserShortcut::CloseTab => {
                if let Some(active_id) = self.windows.get(&window_id).and_then(|w| w.active_tab) {
                    self.close_tab(window_id, active_id, control_flow);
                }
            }
            BrowserShortcut::NewWindow => {
                let _ = self.create_window(target, false, None);
            }
            BrowserShortcut::NewPrivateWindow => {
                let _ = self.create_window(target, true, None);
            }
            BrowserShortcut::FocusOmnibox => {
                if let Some(win) = self.windows.get(&window_id) {
                    let _ = win.chrome.focus();
                    win.emit_chrome(&UiEvent::FocusOmnibox);
                }
            }
            BrowserShortcut::NextTab => self.cycle_tab(window_id, 1),
            BrowserShortcut::PrevTab => self.cycle_tab(window_id, -1),
            BrowserShortcut::Reload => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            let _ = wv.reload();
                        }
                    }
                }
            }
            BrowserShortcut::GoBack => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            let _ = wv.go_back();
                        }
                    }
                }
            }
            BrowserShortcut::GoForward => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            let _ = wv.go_forward();
                        }
                    }
                }
            }
            BrowserShortcut::ZoomIn => self.set_zoom_delta(window_id, 10),
            BrowserShortcut::ZoomOut => self.set_zoom_delta(window_id, -10),
            BrowserShortcut::ZoomReset => self.set_zoom_delta(window_id, 0),
            BrowserShortcut::ToggleFullscreen => self.toggle_fullscreen(window_id),
            BrowserShortcut::Print => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            wv.show_print_ui();
                        }
                    }
                }
            }
            BrowserShortcut::FindInPage => {
                if let Some(win) = self.windows.get(&window_id) {
                    let _ = win.chrome.focus();
                    win.emit_chrome(&UiEvent::OpenFindBar);
                }
            }
            BrowserShortcut::ToggleDownloads => {
                self.toggle_side_panel_to(window_id, SidePanelKind::Downloads, false);
            }
            BrowserShortcut::OpenDevTools => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            wv.open_devtools();
                        }
                    }
                }
            }
            BrowserShortcut::OpenClearBrowsingData => {
                self.toggle_side_panel_to(window_id, SidePanelKind::Settings, true);
            }
        }
    }

    fn handle_ipc_command(
        &mut self,
        window_id: WindowId,
        from_ntp_tab: Option<TabId>,
        raw: &str,
        target: &EventLoopWindowTarget<AppEvent>,
        control_flow: &mut ControlFlow,
    ) {
        let Ok(cmd) = serde_json::from_str::<IpcCommand>(raw) else {
            return;
        };

        if from_ntp_tab.is_some()
            && !matches!(cmd, IpcCommand::Navigate { .. } | IpcCommand::NtpReady)
        {
            return;
        }

        match cmd {
            IpcCommand::StartWindowDrag => {
                if let Some(win) = self.windows.get(&window_id) {
                    let _ = win.window.drag_window();
                }
            }
            IpcCommand::MinimizeWindow => {
                if let Some(win) = self.windows.get(&window_id) {
                    win.window.set_minimized(true);
                }
            }
            IpcCommand::ToggleMaximizeWindow => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    let next = !win.window.is_maximized();
                    win.window.set_maximized(next);
                    win.last_maximized = next;
                    webview::update_window_corners(&win.window, next);
                    win.emit_chrome(&UiEvent::WindowStateChanged { is_maximized: next });
                }
            }
            IpcCommand::CloseWindow => {
                self.close_window(window_id, control_flow);
            }
            IpcCommand::NewWindow => {
                let _ = self.create_window(target, false, None);
            }
            IpcCommand::NewPrivateWindow => {
                let _ = self.create_window(target, true, None);
            }
            IpcCommand::NewTab { url } => {
                self.open_tab(window_id, url, true);
            }
            IpcCommand::CloseTab { tab_id } => {
                self.close_tab(window_id, tab_id, control_flow);
            }
            IpcCommand::SelectTab { tab_id } => {
                self.select_tab(window_id, tab_id);
            }
            IpcCommand::TogglePinTab { tab_id } => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(tab) = win.tab_mut(tab_id) {
                        tab.is_pinned = !tab.is_pinned;
                    }
                }
                self.push_tabs_updated(window_id);
            }
            IpcCommand::Navigate { input } => {
                self.navigate_active_tab(window_id, &input);
            }
            IpcCommand::GoBack => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            let _ = wv.go_back();
                        }
                    }
                }
            }
            IpcCommand::GoForward => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            let _ = wv.go_forward();
                        }
                    }
                }
            }
            IpcCommand::Reload => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(active_id) = win.active_tab {
                        if let Some(tab) = win.tab_mut(active_id) {
                            tab.shields_blocked = 0;
                            if let Some(wv) = &tab.webview {
                                let _ = wv.reload();
                            }
                        }
                    }
                }
            }
            IpcCommand::StopLoading => {
                let active_id = if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(active_id) = win.active_tab {
                        if let Some(tab) = win.tab_mut(active_id) {
                            tab.is_loading = false;
                            if let Some(wv) = &tab.webview {
                                wv.stop();
                            }
                        }
                        Some(active_id)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(tab_id) = active_id {
                    self.push_single_tab_updated(window_id, tab_id);
                }
            }
            IpcCommand::AutocompleteQuery { query } => {
                let suggestions = self.storage.autocomplete(&query, 8).unwrap_or_default();
                if let Some(win) = self.windows.get(&window_id) {
                    win.emit_chrome(&UiEvent::AutocompleteResults { query, suggestions });
                }
            }
            IpcCommand::AutocompleteExpanded { height_px } => {
                let sidebar_visible = self.settings.sidebar_visible;
                if let Some(win) = self.windows.get_mut(&window_id) {
                    let clamped = height_px.min(MAX_AUTOCOMPLETE_HEIGHT);
                    if win.autocomplete_height_px != clamped {
                        win.autocomplete_height_px = clamped;
                        win.sync_layout(sidebar_visible);
                    }
                }
            }
            IpcCommand::ToggleSidePanel { panel } => {
                self.toggle_side_panel_to(window_id, panel, false);
            }
            IpcCommand::ToggleSiteShields { domain, enabled } => {
                self.flush_pending_stats();

                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);

                self.shields.set_site_shields(&domain, enabled);
                if !is_private {
                    let _ = self.storage.set_site_shields(&domain, enabled);
                }

                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(active_id) = win.active_tab {
                        if let Some(tab) = win.tab_mut(active_id) {
                            let tab_domain = config::extract_domain(&tab.url).unwrap_or_default();
                            if tab_domain.eq_ignore_ascii_case(&domain) {
                                tab.shields_blocked = 0;
                                if let Some(wv) = &tab.webview {
                                    let _ = wv.reload();
                                }
                            }
                        }
                    }
                }

                let all_ids: Vec<WindowId> = self.windows.keys().copied().collect();
                for wid in all_ids {
                    self.push_tabs_updated(wid);
                    self.push_active_shields_update(wid);
                }
            }
            IpcCommand::AddBookmark { title, url, folder } => {
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);
                if !is_private && !webview::is_internal_or_chrome_url(&url) {
                    let _ = self.storage.add_bookmark(&title, &url, folder.as_deref());
                }
                self.push_bookmarks_list(window_id);
                self.push_tabs_updated(window_id);
            }
            IpcCommand::RemoveBookmark { id } => {
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);
                if !is_private {
                    let _ = self.storage.remove_bookmark(id);
                }
                self.push_bookmarks_list(window_id);
                self.push_tabs_updated(window_id);
            }
            IpcCommand::ToggleCurrentBookmark => {
                let info = self.windows.get(&window_id).and_then(|win| {
                    let tab = win.active_tab_ref()?;
                    Some((win.is_private, tab.title.clone(), tab.url.clone()))
                });
                if let Some((is_private, title, url)) = info {
                    if !is_private && !webview::is_internal_or_chrome_url(&url) {
                        if self.is_url_bookmarked(&url) {
                            let _ = self.storage.remove_bookmark_by_url(&url);
                        } else {
                            let _ = self.storage.add_bookmark(&title, &url, None);
                        }
                    }
                    self.push_bookmarks_list(window_id);
                    self.push_tabs_updated(window_id);
                }
            }
            IpcCommand::ListBookmarks => {
                self.push_bookmarks_list(window_id);
            }
            IpcCommand::ListHistory { query, limit } => {
                self.push_history_list(window_id, query.as_deref(), limit.unwrap_or(100));
            }
            IpcCommand::ClearHistory => {
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);
                if !is_private {
                    let _ = self.storage.clear_history();
                }
                self.push_history_list(window_id, None, 100);
            }
            IpcCommand::UpdateSettings { mut settings } => {
                settings.sanitize();
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);

                let sidebar_changed = settings.sidebar_visible != self.settings.sidebar_visible;
                let zoom_changed = settings.zoom_percent != self.settings.zoom_percent;
                let wallpaper_changed = settings.wallpaper_preset != self.settings.wallpaper_preset
                    || settings.wallpaper_dim != self.settings.wallpaper_dim
                    || settings.glass_style != self.settings.glass_style
                    || settings.custom_wallpaper_file != self.settings.custom_wallpaper_file;
                let builtin_ext_changed =
                    settings.enabled_builtin_extensions != self.settings.enabled_builtin_extensions;

                self.settings = settings.clone();
                if let Ok(mut guard) = self.shared_wallpaper_file.write() {
                    *guard = settings.custom_wallpaper_file.clone();
                }
                self.shields
                    .set_default_enabled(settings.shields_enabled_default);
                self.https_upgrade_enabled
                    .store(settings.https_upgrade_enabled, Ordering::Relaxed);
                self.memory_saver.apply_settings(&settings);

                if !is_private {
                    let _ = self.storage.save_settings(&settings);
                }

                if sidebar_changed {
                    self.sync_all_window_layouts();
                }
                if zoom_changed {
                    for win in self.windows.values() {
                        for tab in &win.tabs {
                            if let Some(wv) = &tab.webview {
                                wv.set_zoom(self.settings.zoom_percent);
                            }
                        }
                    }
                }
                if builtin_ext_changed {
                    self.apply_builtin_extensions_to_all_tabs();
                }

                let event = UiEvent::SettingsUpdated {
                    settings: self.settings.clone(),
                };
                let all_ids: Vec<WindowId> = self.windows.keys().copied().collect();
                for wid in all_ids {
                    if let Some(win) = self.windows.get(&wid) {
                        win.emit_chrome(&event);
                    }
                    self.push_tabs_updated(wid);
                    self.push_active_shields_update(wid);
                }
                if wallpaper_changed {
                    self.broadcast_wallpaper_updated();
                }
            }
            IpcCommand::SleepInactiveTabs => {
                self.sleep_inactive_tabs_now();
            }
            IpcCommand::SetWallpaperPreset { preset } => {
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);
                self.settings.wallpaper_preset = preset;
                self.settings.sanitize();
                if !is_private {
                    let _ = self.storage.save_settings(&self.settings);
                }
                self.broadcast_wallpaper_updated();
            }
            IpcCommand::UploadCustomWallpaper {
                filename: _,
                data_base64,
            } => {
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);
                match self.config.save_custom_wallpaper(&data_base64) {
                    Ok(saved_name) => {
                        self.wallpaper_version = self.wallpaper_version.saturating_add(1);
                        self.settings.custom_wallpaper_file = Some(saved_name.clone());
                        self.settings.wallpaper_preset = "custom".to_string();
                        self.settings.sanitize();
                        if let Ok(mut guard) = self.shared_wallpaper_file.write() {
                            *guard = Some(saved_name);
                        }
                        if !is_private {
                            let _ = self.storage.save_settings(&self.settings);
                        }
                        self.broadcast_wallpaper_updated();
                    }
                    Err(err) => {
                        eprintln!("[shell] custom wallpaper upload rejected: {err}");
                        self.broadcast_wallpaper_updated();
                    }
                }
            }
            IpcCommand::ResetWallpaper => {
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);
                self.settings.wallpaper_preset = "aurora".to_string();
                self.settings.custom_wallpaper_file = None;
                self.settings.wallpaper_dim = 30;
                self.settings.sanitize();
                if let Ok(mut guard) = self.shared_wallpaper_file.write() {
                    *guard = None;
                }
                if !is_private {
                    let _ = self.storage.save_settings(&self.settings);
                }
                self.broadcast_wallpaper_updated();
            }
            IpcCommand::SetZoom { delta } => {
                self.set_zoom_delta(window_id, delta);
            }
            IpcCommand::ToggleFullscreen => {
                self.toggle_fullscreen(window_id);
            }
            IpcCommand::PrintPage => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            wv.show_print_ui();
                        }
                    }
                }
            }
            IpcCommand::FindInPage { query, forward } => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            if let Ok(escaped) = serde_json::to_string(&query) {
                                let backwards = !forward;
                                let js = format!("window.find({escaped}, false, {backwards}, true);");
                                let _ = wv.evaluate_script(&js);
                            }
                        }
                    }
                }
            }
            IpcCommand::StopFindInPage => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            let _ = wv.evaluate_script(
                                "window.getSelection && window.getSelection().removeAllRanges();",
                            );
                        }
                    }
                }
            }
            IpcCommand::OpenDevTools => {
                if let Some(win) = self.windows.get(&window_id) {
                    if let Some(active) = win.active_tab_ref() {
                        if let Some(wv) = &active.webview {
                            wv.open_devtools();
                        }
                    }
                }
            }
            IpcCommand::DeleteBrowsingData {
                clear_history,
                clear_cache,
                clear_cookies,
            } => {
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);

                if clear_history && !is_private {
                    let _ = self.storage.clear_history();
                    self.push_history_list(window_id, None, 100);
                }

                let mut parts = Vec::new();
                if clear_history {
                    parts.push("history");
                }
                if clear_cache {
                    parts.push("cache");
                }
                if clear_cookies {
                    parts.push("cookies");
                }
                let summary = if parts.is_empty() {
                    "Nothing selected to clear.".to_string()
                } else {
                    format!("Cleared {}.", parts.join(", "))
                };

                if let Some(win) = self.windows.get(&window_id) {
                    let proxy = self.proxy.clone();
                    win.chrome.clear_browsing_data(
                        clear_history,
                        clear_cache,
                        clear_cookies,
                        move |res| {
                            let message = match res {
                                Ok(()) => summary,
                                Err(err) => format!("Partially cleared ({err})"),
                            };
                            let _ = proxy.send_event(AppEvent::BrowsingDataCleared {
                                window_id,
                                message,
                            });
                        },
                    );
                }
            }
            IpcCommand::ExitApp => {
                self.flush_pending_stats();
                self.cleanup_instance_lock();
                *control_flow = ControlFlow::Exit;
            }
            IpcCommand::ListDownloads => {
                if let Some(win) = self.windows.get(&window_id) {
                    win.emit_chrome(&UiEvent::DownloadsList {
                        downloads: self.downloads.clone(),
                    });
                }
            }
            IpcCommand::OpenDownloadFolder { path } => {
                webview::open_download_folder(&path);
            }
            IpcCommand::ListExtensions => {
                self.request_extensions_list(Some(window_id), None);
            }
            IpcCommand::LoadUnpackedExtension { path } => {
                let chosen = match path.filter(|p| !p.trim().is_empty()) {
                    Some(p) => Some(p),
                    None => self
                        .windows
                        .get(&window_id)
                        .and_then(|win| webview::pick_extension_folder(&win.window)),
                };
                let Some(folder_path) = chosen else {
                    return;
                };

                if let Some(win) = self.windows.get(&window_id) {
                    if !win.chrome.supports_browser_extensions() {
                        self.emit_extensions_list(
                            Some(window_id),
                            Vec::new(),
                            false,
                            Some("WebView2 runtime on this system does not support unpacked Chromium extensions.".to_string()),
                        );
                        return;
                    }
                    let proxy = self.proxy.clone();
                    let folder_clone = folder_path.clone();
                    win.chrome.add_browser_extension(&folder_path, move |res| {
                        let _ = proxy.send_event(AppEvent::ExtensionLoaded {
                            window_id,
                            folder_path: folder_clone,
                            result: res,
                        });
                    });
                }
            }
            IpcCommand::ToggleExtension { id, enabled } => {
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);

                if webview::is_builtin_extension_id(&id) {
                    if enabled {
                        if !self
                            .settings
                            .enabled_builtin_extensions
                            .iter()
                            .any(|e| e == &id)
                        {
                            self.settings.enabled_builtin_extensions.push(id);
                        }
                    } else {
                        self.settings
                            .enabled_builtin_extensions
                            .retain(|e| e != &id);
                    }
                    if !is_private {
                        let _ = self.storage.save_settings(&self.settings);
                    }
                    self.apply_builtin_extensions_to_all_tabs();
                    self.request_extensions_list(None, None);
                } else {
                    if let Some(folder_path) = self.unpacked_ext_paths.get(&id).cloned() {
                        if !is_private {
                            let _ = self
                                .storage
                                .set_unpacked_extension_enabled(&folder_path, enabled);
                        }
                    }
                    if let Some(win) = self.windows.get(&window_id) {
                        let proxy = self.proxy.clone();
                        win.chrome.set_browser_extension_enabled(&id, enabled, move |res| {
                            let notice = res.err();
                            let _ = proxy.send_event(AppEvent::IpcCommand {
                                window_id,
                                from_ntp_tab: None,
                                raw: r#"{"cmd":"list_extensions"}"#.to_string(),
                            });
                            if let Some(err) = notice {
                                eprintln!("[shell] toggle extension failed: {err}");
                            }
                        });
                    }
                }
            }
            IpcCommand::RemoveExtension { id } => {
                if webview::is_builtin_extension_id(&id) {
                    return;
                }
                let is_private = self
                    .windows
                    .get(&window_id)
                    .map(|w| w.is_private)
                    .unwrap_or(false);

                if let Some(folder_path) = self.unpacked_ext_paths.remove(&id) {
                    if !is_private {
                        let _ = self.storage.remove_unpacked_extension(&folder_path);
                    }
                }

                if let Some(win) = self.windows.get(&window_id) {
                    let proxy = self.proxy.clone();
                    win.chrome.remove_browser_extension(&id, move |res| {
                        if let Err(err) = res {
                            eprintln!("[shell] remove extension failed: {err}");
                        }
                        let _ = proxy.send_event(AppEvent::IpcCommand {
                            window_id,
                            from_ntp_tab: None,
                            raw: r#"{"cmd":"list_extensions"}"#.to_string(),
                        });
                    });
                }
            }
            IpcCommand::UiReady => {
                self.flush_pending_stats();
                self.push_init_state(window_id);
            }
            IpcCommand::NtpReady => {
                self.flush_pending_stats();
                let stats = self.current_stats();
                if let Some(win) = self.windows.get(&window_id) {
                    win.emit_to_ntp_tabs(&UiEvent::StatsUpdated { stats });
                }
            }
        }
    }

    fn handle_app_event(
        &mut self,
        event: AppEvent,
        target: &EventLoopWindowTarget<AppEvent>,
        control_flow: &mut ControlFlow,
    ) {
        match event {
            AppEvent::IpcCommand {
                window_id,
                from_ntp_tab,
                raw,
            } => {
                self.handle_ipc_command(window_id, from_ntp_tab, &raw, target, control_flow);
            }
            AppEvent::TabTitleChanged {
                window_id,
                tab_id,
                title,
            } => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(tab) = win.tab_mut(tab_id) {
                        if !title.trim().is_empty() {
                            tab.title = title;
                        }
                    }
                }
                self.push_single_tab_updated(window_id, tab_id);
            }
            AppEvent::TabPageLoad {
                window_id,
                tab_id,
                event,
                url,
            } => {
                let mut record_history_info: Option<(String, String)> = None;
                let mut is_active_tab = false;
                let mut inject_script: Option<String> = None;

                if let Some(win) = self.windows.get_mut(&window_id) {
                    let is_private = win.is_private;
                    is_active_tab = win.active_tab == Some(tab_id);
                    if let Some(tab) = win.tab_mut(tab_id) {
                        let domain_changed =
                            config::extract_domain(&tab.url) != config::extract_domain(&url);

                        match event {
                            PageLoadEvent::Started => {
                                tab.is_loading = !webview::is_newtab_url(&url);
                                if domain_changed {
                                    tab.shields_blocked = 0;
                                    tab.favicon = None;
                                }
                                tab.url = url;
                                if self.settings.zoom_percent != 100 {
                                    if let Some(wv) = &tab.webview {
                                        wv.set_zoom(self.settings.zoom_percent);
                                    }
                                }
                            }
                            PageLoadEvent::Finished => {
                                tab.is_loading = false;
                                tab.url = url.clone();
                                if let Some(wv) = &tab.webview {
                                    if self.settings.zoom_percent != 100 {
                                        wv.set_zoom(self.settings.zoom_percent);
                                    }
                                    tab.can_go_back = wv.can_go_back();
                                    tab.can_go_forward = wv.can_go_forward();
                                    if !webview::is_internal_or_chrome_url(&url) {
                                        if let Some(fav) = wv.favicon_uri() {
                                            tab.favicon = Some(fav);
                                        } else if tab.favicon.is_none() {
                                            tab.favicon = fallback_favicon_url(&url);
                                        }
                                        if !self.settings.enabled_builtin_extensions.is_empty() {
                                            inject_script = Some(
                                                webview::builtin_extensions_sync_script(
                                                    &self.settings.enabled_builtin_extensions,
                                                    &url,
                                                ),
                                            );
                                        }
                                    }
                                }
                                if webview::is_newtab_url(&url) {
                                    tab.title = "New Tab".to_string();
                                    tab.favicon = None;
                                } else if !is_private && !webview::is_internal_or_chrome_url(&url) {
                                    let title = if tab.title.is_empty() || tab.title == "New Tab" {
                                        config::extract_domain(&url).unwrap_or_else(|| url.clone())
                                    } else {
                                        tab.title.clone()
                                    };
                                    record_history_info = Some((title, url));
                                }
                            }
                        }
                    }
                }

                if let Some(script) = inject_script {
                    if let Some(win) = self.windows.get(&window_id) {
                        if let Some(tab) = win.tabs.iter().find(|t| t.id == tab_id) {
                            if let Some(wv) = &tab.webview {
                                let _ = wv.evaluate_script(&script);
                            }
                        }
                    }
                }

                if let Some((t, u)) = record_history_info {
                    let _ = self.storage.record_visit(&t, &u);
                }

                if matches!(event, PageLoadEvent::Finished) {
                    self.flush_pending_stats();
                }

                if is_active_tab {
                    self.push_tabs_updated(window_id);
                    self.push_active_shields_update(window_id);
                } else {
                    self.push_single_tab_updated(window_id, tab_id);
                }
            }
            AppEvent::TabSourceChanged {
                window_id,
                tab_id,
                url,
            } => {
                let mut is_active_tab = false;
                if let Some(win) = self.windows.get_mut(&window_id) {
                    is_active_tab = win.active_tab == Some(tab_id);
                    if let Some(tab) = win.tab_mut(tab_id) {
                        if tab.url != url {
                            if config::extract_domain(&tab.url) != config::extract_domain(&url) {
                                tab.shields_blocked = 0;
                                tab.favicon = None;
                            }
                            tab.url = url;
                        }
                        if self.settings.zoom_percent != 100 {
                            if let Some(wv) = &tab.webview {
                                wv.set_zoom(self.settings.zoom_percent);
                            }
                        }
                    }
                }
                if is_active_tab {
                    self.push_tabs_updated(window_id);
                    self.push_active_shields_update(window_id);
                } else {
                    self.push_single_tab_updated(window_id, tab_id);
                }
            }
            AppEvent::TabHistoryChanged {
                window_id,
                tab_id,
                can_go_back,
                can_go_forward,
            } => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(tab) = win.tab_mut(tab_id) {
                        tab.can_go_back = can_go_back;
                        tab.can_go_forward = can_go_forward;
                    }
                }
                self.push_single_tab_updated(window_id, tab_id);
            }
            AppEvent::TabAudioChanged {
                window_id,
                tab_id,
                is_audible,
            } => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(tab) = win.tab_mut(tab_id) {
                        tab.is_audible = is_audible;
                    }
                }
                self.push_single_tab_updated(window_id, tab_id);
            }
            AppEvent::FaviconChanged {
                window_id,
                tab_id,
                favicon,
            } => {
                let mut changed = false;
                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(tab) = win.tab_mut(tab_id) {
                        if !webview::is_internal_or_chrome_url(&tab.url) {
                            let next = favicon
                                .filter(|u| is_valid_favicon_url(u))
                                .or_else(|| tab.favicon.clone());
                            if tab.favicon != next {
                                tab.favicon = next;
                                changed = true;
                            }
                        }
                    }
                }
                if changed {
                    self.push_single_tab_updated(window_id, tab_id);
                }
            }
            AppEvent::ZoomFactorChanged {
                window_id,
                tab_id,
                zoom_percent,
            } => {
                let desired = self.settings.zoom_percent;
                let (is_active, is_loading) = self
                    .windows
                    .get(&window_id)
                    .map(|w| {
                        let active = w.active_tab == Some(tab_id);
                        let loading = w
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| t.is_loading)
                            .unwrap_or(false);
                        (active, loading)
                    })
                    .unwrap_or((false, false));

                if !is_active {
                    return;
                }

                // WebView2 automatically resets ZoomFactor to 1.0 on cross-origin navigation;
                // restore our active zoom level instead of overwriting user preference.
                if is_loading && zoom_percent == 100 && desired != 100 {
                    if let Some(win) = self.windows.get(&window_id) {
                        if let Some(tab) = win.tabs.iter().find(|t| t.id == tab_id) {
                            if let Some(wv) = &tab.webview {
                                wv.set_zoom(desired);
                            }
                        }
                    }
                    return;
                }

                if zoom_percent != desired {
                    self.apply_zoom_percent(window_id, zoom_percent, false);
                }
            }
            AppEvent::DownloadUpdated { item } => {
                if let Some(existing) = self.downloads.iter_mut().find(|d| d.id == item.id) {
                    *existing = item;
                } else {
                    self.downloads.insert(0, item);
                    if self.downloads.len() > MAX_DOWNLOADS_HISTORY {
                        self.downloads.truncate(MAX_DOWNLOADS_HISTORY);
                    }
                }
                self.broadcast_downloads_list();
            }
            AppEvent::ExtensionsFetched {
                window_id,
                result,
                notice,
            } => match result {
                Ok(list) => self.emit_extensions_list(window_id, list, true, notice),
                Err(err) => self.emit_extensions_list(window_id, Vec::new(), false, Some(err)),
            },
            AppEvent::ExtensionLoaded {
                window_id,
                folder_path,
                result,
            } => match result {
                Ok(ext) => {
                    let is_private = self
                        .windows
                        .get(&window_id)
                        .map(|w| w.is_private)
                        .unwrap_or(false);
                    self.unpacked_ext_paths
                        .insert(ext.id.clone(), folder_path.clone());
                    if !is_private {
                        let _ = self
                            .storage
                            .upsert_unpacked_extension(&folder_path, ext.enabled);
                    }
                    self.request_extensions_list(None, None);
                }
                Err(err) => {
                    self.request_extensions_list(Some(window_id), Some(err));
                }
            },
            AppEvent::BrowsingDataCleared { window_id, message } => {
                if let Some(win) = self.windows.get(&window_id) {
                    win.emit_chrome(&UiEvent::BrowsingDataCleared { message });
                }
            }
            AppEvent::ShieldBlocked {
                window_id,
                tab_id,
                kind,
            } => {
                self.handle_shield_blocked(window_id, tab_id, kind);
            }
            AppEvent::HttpsUpgrade {
                window_id,
                tab_id,
                upgraded_url,
            } => {
                if let Some(win) = self.windows.get_mut(&window_id) {
                    if let Some(tab) = win.tab_mut(tab_id) {
                        tab.url = upgraded_url.clone();
                        if let Some(wv) = &tab.webview {
                            let _ = wv.load_url(&upgraded_url);
                        }
                    }
                }
                self.buffer_https_upgrade(window_id, tab_id);
            }
            AppEvent::OpenUrlInNewTab { window_id, url } => {
                self.open_tab(window_id, Some(url), true);
            }
            AppEvent::OpenExternalUrl(url) => {
                if let Some(win_id) = self.preferred_external_window() {
                    self.open_tab(win_id, Some(url), true);
                    if let Some(win) = self.windows.get(&win_id) {
                        webview::bring_window_to_foreground(&win.window);
                    }
                } else {
                    let _ = self.create_window(target, false, Some(url));
                }
            }
            AppEvent::Shortcut {
                window_id,
                shortcut,
            } => {
                self.handle_shortcut(window_id, shortcut, target, control_flow);
            }
            AppEvent::FlushShieldsStats => {
                self.flush_pending_stats();
            }
            AppEvent::MemorySaverTick => {
                self.run_memory_saver_tick_inner(true);
            }
        }
    }
}

/// Entry point launching the multi-window `tao` event loop.
pub fn run(config: AppConfig) -> Result<(), String> {
    // Fast single-instance URL forwarding: when invoked by the OS as the default
    // browser (`brave-rust.exe "https://..."`), forward the URL(s) to the already
    // running instance in this profile and exit cleanly without spawning WebView2.
    if !config.startup_urls.is_empty()
        && try_forward_to_existing_instance(&config.data_dir, &config.startup_urls)
    {
        return Ok(());
    }

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let (flush_tx, flush_rx) = mpsc::channel::<()>();

    let startup_urls = config.startup_urls.clone();
    let data_dir = config.data_dir.clone();
    let mut app = BrowserApp::new(config, proxy.clone(), flush_tx)?;
    app.instance_guard = start_single_instance_listener(&data_dir, proxy.clone());

    let first_url = startup_urls.first().cloned();
    let first_win_id = app.create_window(&event_loop, false, first_url)?;
    for extra_url in startup_urls.into_iter().skip(1) {
        app.open_tab(first_win_id, Some(extra_url), true);
    }

    let _ = std::thread::Builder::new()
        .name("brave-scheduler".to_string())
        .spawn(move || {
            let mut next_mem_tick = Instant::now() + MEMORY_SAVER_TICK_INTERVAL;
            let mut pending_flush: Option<Instant> = None;

            loop {
                let now = Instant::now();
                let next_deadline = match pending_flush {
                    Some(flush_at) => flush_at.min(next_mem_tick),
                    None => next_mem_tick,
                };
                let wait = next_deadline.saturating_duration_since(now);

                match flush_rx.recv_timeout(wait) {
                    Ok(()) => {
                        if pending_flush.is_none() {
                            pending_flush = Some(Instant::now() + STATS_FLUSH_COALESCE_INTERVAL);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }

                let now = Instant::now();
                if pending_flush.is_some_and(|deadline| now >= deadline) {
                    pending_flush = None;
                    if proxy.send_event(AppEvent::FlushShieldsStats).is_err() {
                        break;
                    }
                }
                if now >= next_mem_tick {
                    next_mem_tick = now + MEMORY_SAVER_TICK_INTERVAL;
                    if proxy.send_event(AppEvent::MemorySaverTick).is_err() {
                        break;
                    }
                }
            }
        });

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                window_id: tao_id,
                event: win_event,
                ..
            } => {
                let Some(&window_id) = app.tao_to_win.get(&tao_id) else {
                    return;
                };

                match win_event {
                    WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                        let sidebar_visible = app.settings.sidebar_visible;
                        if let Some(win) = app.windows.get_mut(&window_id) {
                            win.sync_layout(sidebar_visible);
                            let is_max = win.window.is_maximized();
                            if is_max != win.last_maximized {
                                win.last_maximized = is_max;
                                webview::update_window_corners(
                                    &win.window,
                                    is_max || win.is_fullscreen,
                                );
                                win.emit_chrome(&UiEvent::WindowStateChanged {
                                    is_maximized: is_max,
                                });
                            }
                        }
                    }
                    WindowEvent::Focused(focused) => {
                        if let Some(win) = app.windows.get_mut(&window_id) {
                            win.is_focused = focused;
                        }
                        app.update_eco_qos();
                    }
                    WindowEvent::CloseRequested => {
                        app.close_window(window_id, control_flow);
                    }
                    WindowEvent::ModifiersChanged(mods) => {
                        if let Some(win) = app.windows.get_mut(&window_id) {
                            win.modifiers = mods;
                        }
                    }
                    WindowEvent::KeyboardInput { event: key_ev, .. }
                        if key_ev.state == ElementState::Pressed =>
                    {
                        let mods = app
                            .windows
                            .get(&window_id)
                            .map(|w| w.modifiers)
                            .unwrap_or_default();
                        if let Some(shortcut) = match_tao_shortcut(key_ev.physical_key, mods) {
                            app.handle_shortcut(window_id, shortcut, target, control_flow);
                        }
                    }
                    _ => {}
                }
            }
            Event::UserEvent(app_event) => {
                app.handle_app_event(app_event, target, control_flow);
            }
            Event::LoopDestroyed => {
                app.flush_pending_stats();
                app.cleanup_instance_lock();
            }
            _ => {}
        }
    });
}

/// Removes `<data_dir>/instance.lock` on shutdown if it still belongs to this instance.
struct SingleInstanceGuard {
    lock_path: PathBuf,
    expected_content: String,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if let Ok(current) = std::fs::read_to_string(&self.lock_path) {
            if current.trim() == self.expected_content {
                let _ = std::fs::remove_file(&self.lock_path);
            }
        }
    }
}

fn generate_instance_token() -> String {
    let now_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();

    let mut h1 = RandomState::new().build_hasher();
    h1.write_u128(now_nanos);
    h1.write_u32(pid);
    let part1 = h1.finish();

    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(part1 ^ 0x9E37_79B9_7F4A_7C15);
    h2.write_usize(&part1 as *const u64 as usize);
    let part2 = h2.finish();

    format!("{part1:016x}{part2:016x}")
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn read_instance_lock(data_dir: &Path) -> Option<(u16, String)> {
    let raw = std::fs::read_to_string(data_dir.join(INSTANCE_LOCK_FILE)).ok()?;
    let trimmed = raw.trim();
    let (port_str, token) = trimmed.split_once(':')?;
    let port: u16 = port_str.parse().ok()?;
    if port == 0 || token.len() < 16 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((port, token.to_string()))
}

/// Attempt to forward startup URL(s) to an already-running instance for `data_dir`.
/// Returns `true` only after the running instance verifies the session token and replies `OK`.
fn try_forward_to_existing_instance(data_dir: &Path, urls: &[String]) -> bool {
    if urls.is_empty() {
        return false;
    }
    let Some((port, token)) = read_instance_lock(data_dir) else {
        return false;
    };

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(INSTANCE_IPC_TIMEOUT));
    let _ = stream.set_write_timeout(Some(INSTANCE_IPC_TIMEOUT));

    let mut payload = format!("TOKEN {token}\n");
    for url in urls {
        let clean = url.trim();
        if !clean.is_empty() && !clean.contains('\n') && !clean.contains('\r') {
            payload.push_str("OPEN ");
            payload.push_str(clean);
            payload.push('\n');
        }
    }
    payload.push_str("END\n");

    if stream.write_all(payload.as_bytes()).is_err() || stream.flush().is_err() {
        return false;
    }

    let mut reader = BufReader::new(stream.take(64));
    let mut reply = String::new();
    match reader.read_line(&mut reply) {
        Ok(n) if n > 0 => reply.trim() == "OK",
        _ => false,
    }
}

fn start_single_instance_listener(
    data_dir: &Path,
    proxy: EventLoopProxy<AppEvent>,
) -> Option<SingleInstanceGuard> {
    start_single_instance_listener_with(data_dir, move |url| {
        let _ = proxy.send_event(AppEvent::OpenExternalUrl(url));
    })
}

fn start_single_instance_listener_with<F>(data_dir: &Path, on_url: F) -> Option<SingleInstanceGuard>
where
    F: Fn(String) + Send + 'static,
{
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    let token = generate_instance_token();
    let content = format!("{port}:{token}");
    let lock_path = data_dir.join(INSTANCE_LOCK_FILE);

    if let Some(parent) = lock_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(&lock_path, &content).is_err() {
        return None;
    }

    let expected_token = token;
    let _ = std::thread::Builder::new()
        .name("brave-instance-ipc".to_string())
        .spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(INSTANCE_IPC_TIMEOUT));
                let _ = stream.set_write_timeout(Some(INSTANCE_IPC_TIMEOUT));

                let mut authed = false;
                let mut urls = Vec::new();
                {
                    let reader = BufReader::new((&stream).take(INSTANCE_IPC_MAX_BYTES));
                    for (idx, line_res) in reader.lines().enumerate() {
                        let Ok(line) = line_res else {
                            break;
                        };
                        if idx == 0 {
                            let Some(presented) = line.strip_prefix("TOKEN ") else {
                                break;
                            };
                            if !constant_time_eq(presented.as_bytes(), expected_token.as_bytes()) {
                                break;
                            }
                            authed = true;
                        } else if line == "END" {
                            break;
                        } else if let Some(raw_url) = line.strip_prefix("OPEN ") {
                            if let Some(valid) = config::parse_startup_url(raw_url) {
                                urls.push(valid);
                            }
                        }
                    }
                }

                if authed {
                    for url in urls {
                        on_url(url);
                    }
                    let _ = stream.write_all(b"OK\n");
                    let _ = stream.flush();
                }
            }
        });

    Some(SingleInstanceGuard {
        lock_path,
        expected_content: content,
    })
}

fn match_tao_shortcut(code: KeyCode, mods: ModifiersState) -> Option<BrowserShortcut> {
    let ctrl = mods.control_key();
    let shift = mods.shift_key();
    let alt = mods.alt_key();

    if ctrl && !alt {
        return match (code, shift) {
            (KeyCode::KeyT, false) => Some(BrowserShortcut::NewTab),
            (KeyCode::KeyW, false) => Some(BrowserShortcut::CloseTab),
            (KeyCode::KeyN, true) => Some(BrowserShortcut::NewPrivateWindow),
            (KeyCode::KeyN, false) => Some(BrowserShortcut::NewWindow),
            (KeyCode::KeyL, false) => Some(BrowserShortcut::FocusOmnibox),
            (KeyCode::KeyR, false) => Some(BrowserShortcut::Reload),
            (KeyCode::KeyP, false) => Some(BrowserShortcut::Print),
            (KeyCode::KeyF, false) => Some(BrowserShortcut::FindInPage),
            (KeyCode::KeyJ, false) => Some(BrowserShortcut::ToggleDownloads),
            (KeyCode::KeyI, true) => Some(BrowserShortcut::OpenDevTools),
            (KeyCode::Delete, true) => Some(BrowserShortcut::OpenClearBrowsingData),
            (KeyCode::Tab, false) => Some(BrowserShortcut::NextTab),
            (KeyCode::Tab, true) => Some(BrowserShortcut::PrevTab),
            (KeyCode::Equal | KeyCode::NumpadAdd, _) => Some(BrowserShortcut::ZoomIn),
            (KeyCode::Minus | KeyCode::NumpadSubtract, _) => Some(BrowserShortcut::ZoomOut),
            (KeyCode::Digit0 | KeyCode::Numpad0, false) => Some(BrowserShortcut::ZoomReset),
            _ => None,
        };
    }

    if !ctrl && !alt && !shift {
        return match code {
            KeyCode::F5 => Some(BrowserShortcut::Reload),
            KeyCode::F11 => Some(BrowserShortcut::ToggleFullscreen),
            KeyCode::F12 => Some(BrowserShortcut::OpenDevTools),
            _ => None,
        };
    }

    if alt && !ctrl && !shift {
        return match code {
            KeyCode::KeyD => Some(BrowserShortcut::FocusOmnibox),
            KeyCode::ArrowLeft => Some(BrowserShortcut::GoBack),
            KeyCode::ArrowRight => Some(BrowserShortcut::GoForward),
            _ => None,
        };
    }

    None
}

fn is_valid_favicon_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("data:")
}

fn fallback_favicon_url(page_url: &str) -> Option<String> {
    let parsed = url::Url::parse(page_url).ok()?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return None,
    }
    let host = parsed.host_str()?;
    match parsed.port() {
        Some(port) => Some(format!("{}://{}:{}/favicon.ico", parsed.scheme(), host, port)),
        None => Some(format!("{}://{}/favicon.ico", parsed.scheme(), host)),
    }
}

/// Compute exact logical Content WebView bounds `(x, y, width, height)` reserving:
/// - top: `CHROME_TOP_HEIGHT` (76px) + dynamic omnibox autocomplete / find bar
/// - right: `SIDEBAR_RAIL_WIDTH` (42px) when `sidebar_visible == true`, plus
///   `SIDE_PANEL_WIDTH` (320px) when a side panel is open.
fn compute_content_bounds(
    win_w: f64,
    win_h: f64,
    top_extra_px: u32,
    sidebar_visible: bool,
    side_panel_open: bool,
) -> (f64, f64, f64, f64) {
    let top_h = (CHROME_TOP_HEIGHT + top_extra_px) as f64;
    let rail_w = if sidebar_visible {
        SIDEBAR_RAIL_WIDTH as f64
    } else {
        0.0
    };
    let panel_w = if side_panel_open {
        SIDE_PANEL_WIDTH as f64
    } else {
        0.0
    };
    let content_w = (win_w - rail_w - panel_w).max(0.0);
    let content_h = (win_h - top_h).max(0.0);
    (0.0, top_h, content_w, content_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_bounds_reserve_dynamic_sidebar_and_optional_panel() {
        // Sidebar visible, panel closed -> reserves 42px right rail and 76px top chrome
        assert_eq!(
            compute_content_bounds(1280.0, 820.0, 0, true, false),
            (0.0, 76.0, 1238.0, 744.0)
        );
        // Sidebar hidden, panel closed -> full width 1280px!
        assert_eq!(
            compute_content_bounds(1280.0, 820.0, 0, false, false),
            (0.0, 76.0, 1280.0, 744.0)
        );
        // Sidebar visible, panel open -> reserves 42 + 320 = 362px right
        assert_eq!(
            compute_content_bounds(1280.0, 820.0, 0, true, true),
            (0.0, 76.0, 918.0, 744.0)
        );
        // Sidebar hidden, panel open -> reserves only 320px right
        assert_eq!(
            compute_content_bounds(1280.0, 820.0, 0, false, true),
            (0.0, 76.0, 960.0, 744.0)
        );
        // Find bar / autocomplete expanded -> pushes content down without overlap
        assert_eq!(
            compute_content_bounds(1280.0, 820.0, 40, true, false),
            (0.0, 116.0, 1238.0, 704.0)
        );
        // Very small window clamps cleanly to 0.0
        assert_eq!(
            compute_content_bounds(200.0, 50.0, 0, true, true),
            (0.0, 76.0, 0.0, 0.0)
        );
    }

    #[test]
    fn favicon_helpers_validate_and_fallback_cleanly() {
        assert!(is_valid_favicon_url("https://github.com/favicon.ico"));
        assert!(is_valid_favicon_url("data:image/png;base64,AAAA"));
        assert!(!is_valid_favicon_url("javascript:alert(1)"));
        assert!(!is_valid_favicon_url(""));

        assert_eq!(
            fallback_favicon_url("https://github.com/brave/adblock-rust"),
            Some("https://github.com/favicon.ico".to_string())
        );
        assert_eq!(
            fallback_favicon_url("http://localhost:3000/app"),
            Some("http://localhost:3000/favicon.ico".to_string())
        );
        assert_eq!(fallback_favicon_url("brave://newtab"), None);
    }

    #[test]
    fn single_instance_forwarding_and_token_validation() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "brave_rust_single_instance_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let lock_path = tmp_dir.join(INSTANCE_LOCK_FILE);
        let _ = std::fs::remove_file(&lock_path);

        let (tx, rx) = mpsc::channel::<String>();
        let guard = start_single_instance_listener_with(&tmp_dir, move |url| {
            let _ = tx.send(url);
        })
        .expect("listener should start");
        assert!(lock_path.exists(), "instance.lock must be created");

        // 1. Valid forwarding with matching token succeeds and delivers URLs.
        let forwarded = try_forward_to_existing_instance(
            &tmp_dir,
            &[
                "https://open.spotify.com/".to_string(),
                "https://example.com/docs".to_string(),
            ],
        );
        assert!(forwarded, "valid token forwarding should succeed");
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(1)).as_deref(),
            Ok("https://open.spotify.com/")
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(1)).as_deref(),
            Ok("https://example.com/docs")
        );

        // 2. Wrong token is rejected without forwarding.
        let (port, _token) = read_instance_lock(&tmp_dir).expect("lock readable");
        let mut bad_client = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        let _ = bad_client.set_read_timeout(Some(Duration::from_millis(300)));
        let _ = bad_client.write_all(b"TOKEN 00000000000000000000000000000000\nOPEN https://evil.example/\nEND\n");
        let _ = bad_client.flush();
        let mut reply = String::new();
        let _ = BufReader::new(bad_client).read_line(&mut reply);
        assert_ne!(reply.trim(), "OK", "wrong token must not receive OK");
        assert!(rx.try_recv().is_err(), "wrong token must not forward URL");

        // 3. Dropping guard cleans up instance.lock.
        drop(guard);
        assert!(!lock_path.exists(), "instance.lock must be cleaned up on drop");

        // 4. Stale/missing lock returns false cleanly.
        assert!(!try_forward_to_existing_instance(
            &tmp_dir,
            &["https://example.com/".to_string()]
        ));

        let _ = std::fs::remove_dir(&tmp_dir);
    }
}
