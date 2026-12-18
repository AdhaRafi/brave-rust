//! Windows-specific WebView2 COM integration (Shields network interception,
//! Hybrid Memory Saver TrySuspend/Resume/Audio detection, HWND z-order,
//! Chrome WebView hardening, DWM Windows 11 Acrylic/Glass polish, process-tree
//! RAM telemetry, working-set trimming, EcoQoS, real Chromium Manifest V3
//! extensions via `ICoreWebView2Profile7`, downloads, print UI, browsing data
//! clearing, native folder picker, and accelerator hooks).

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use tao::platform::windows::WindowExtWindows;
use tao::window::Window;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller2, ICoreWebView2DownloadOperation,
    ICoreWebView2Profile2, ICoreWebView2Profile7, ICoreWebView2Settings4, ICoreWebView2Settings5,
    ICoreWebView2Settings6, ICoreWebView2_13, ICoreWebView2_15, ICoreWebView2_16, ICoreWebView2_22,
    ICoreWebView2_3, ICoreWebView2_4, ICoreWebView2_8, COREWEBVIEW2_BROWSING_DATA_KINDS,
    COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY,
    COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE, COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES,
    COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY, COREWEBVIEW2_COLOR,
    COREWEBVIEW2_DOWNLOAD_STATE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS,
    COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PERMISSION_KIND,
    COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, BrowserExtensionEnableCompletedHandler,
    BrowserExtensionRemoveCompletedHandler, BytesReceivedChangedEventHandler,
    ClearBrowsingDataCompletedHandler, DownloadStartingEventHandler, FaviconChangedEventHandler,
    HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
    PermissionRequestedEventHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler,
    SourceChangedEventHandler, StateChangedEventHandler, TrySuspendCompletedHandler,
    WebResourceRequestedEventHandler, ZoomFactorChangedEventHandler,
};
use windows::Win32::Foundation::{CloseHandle, HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_MAINWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWMWCP_ROUND, DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, ProcessPowerThrottling,
    SetProcessInformation, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    PROCESS_SET_QUOTA, PROCESS_VM_READ,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_ADD, VK_CONTROL, VK_DELETE, VK_F11, VK_F12, VK_F5, VK_LEFT, VK_MENU,
    VK_NUMPAD0, VK_OEM_MINUS, VK_OEM_PLUS, VK_RIGHT, VK_SHIFT, VK_SUBTRACT, VK_TAB,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, IsIconic, LoadImageW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, GWL_STYLE, HWND_BOTTOM, HWND_TOP, ICON_BIG, ICON_SMALL, IMAGE_ICON,
    LR_DEFAULTCOLOR, LR_SHARED, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SW_RESTORE, WM_SETICON, WS_CLIPSIBLINGS,
};
use windows_core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR};
use wry::{MemoryUsageLevel, WebView, WebViewExtWindows};

use crate::shields::{BlockKind, ShieldsEngine};
use crate::types::DownloadItem;
use crate::webview::{is_internal_or_chrome_url, BrowserShortcut, ZOrder};

/// Normal Brave border color `#343440` as Win32 COLORREF (`0x00BBGGRR`).
const DWM_BORDER_NORMAL: u32 = 0x0040_3434;
/// Private Brave border color `#4b2f75` as Win32 COLORREF (`0x00BBGGRR`).
const DWM_BORDER_PRIVATE: u32 = 0x0075_2F4B;

const BYTES_PER_MIB: f32 = 1024.0 * 1024.0;

static NEXT_DOWNLOAD_ID: AtomicU64 = AtomicU64::new(1);

/// Snapshot of a real WebView2 Chromium extension loaded into `ICoreWebView2Profile7`.
#[derive(Debug, Clone)]
pub struct WebViewExtensionRecord {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

/// Apply native Windows 11 DWM glass & polish to the frameless browser window:
/// - Immersive dark mode (so Acrylic/Mica renders dark frosted glass)
/// - Full-client glass frame (`DwmExtendFrameIntoClientArea` with `-1` margins)
/// - Frosted Acrylic system backdrop (`DWMSBT_TRANSIENTWINDOW`, falling back to
///   `DWMSBT_MAINWINDOW` Mica on older Win11 builds, gracefully ignored on Win10)
/// - Rounded corners, crisp hairline border, and embedded EXE `WM_SETICON` binding
pub fn apply_window_polish(window: &Window, is_private: bool) {
    let hwnd = HWND(window.hwnd() as *mut c_void);
    unsafe {
        let dark = BOOL::from(true);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const BOOL).cast::<c_void>(),
            std::mem::size_of::<BOOL>() as u32,
        );

        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        // Prefer Windows 11 frosted Acrylic (`DWMSBT_TRANSIENTWINDOW`), falling back to Mica.
        let acrylic = DWMSBT_TRANSIENTWINDOW;
        if DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&acrylic as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
            std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
        .is_err()
        {
            let mica = DWMSBT_MAINWINDOW;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&mica as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
                std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            );
        }

        let border_color: u32 = if is_private {
            DWM_BORDER_PRIVATE
        } else {
            DWM_BORDER_NORMAL
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border_color as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );

        apply_embedded_window_icons(hwnd);
    }

    update_window_corners(window, window.is_maximized());
}

unsafe fn apply_embedded_window_icons(hwnd: HWND) {
    let Ok(hmodule) = GetModuleHandleW(None) else {
        return;
    };
    let hinst = Some(HINSTANCE(hmodule.0));
    // Win32 MAKEINTRESOURCEW(1) for the embedded EXE icon resource ID 1.
    let res_id = PCWSTR(std::ptr::without_provenance(1));

    if let Ok(hicon_sm) = LoadImageW(
        hinst,
        res_id,
        IMAGE_ICON,
        16,
        16,
        LR_DEFAULTCOLOR | LR_SHARED,
    ) {
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(ICON_SMALL as usize)),
            Some(LPARAM(hicon_sm.0 as isize)),
        );
    }

    if let Ok(hicon_lg) = LoadImageW(
        hinst,
        res_id,
        IMAGE_ICON,
        32,
        32,
        LR_DEFAULTCOLOR | LR_SHARED,
    ) {
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(ICON_BIG as usize)),
            Some(LPARAM(hicon_lg.0 as isize)),
        );
    }
}

/// Toggle Windows 11 rounded corners (`DWMWCP_ROUND` when restored,
/// `DWMWCP_DONOTROUND` when maximized so maximized edges sit flush).
pub fn update_window_corners(window: &Window, is_maximized: bool) {
    let hwnd = HWND(window.hwnd() as *mut c_void);
    let pref = if is_maximized {
        DWMWCP_DONOTROUND
    } else {
        DWMWCP_ROUND
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast::<c_void>(),
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Restore (if minimized) and bring an existing browser window to the foreground.
pub fn bring_window_to_foreground(window: &Window) {
    let hwnd = HWND(window.hwnd() as *mut c_void);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    window.set_focus();
}

/// Allow audio/media autoplay permissions when requested by WebView2 content
/// (ensuring Spotify/YouTube track playback and continuous queueing are never
/// silently blocked), while leaving camera/mic/location/notifications at
/// WebView2's standard user-prompt defaults.
pub fn attach_media_permission_hook(webview: &WebView) {
    let core = webview.webview();
    unsafe {
        let mut token: i64 = 0;
        let handler = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            if args.PermissionKind(&mut kind).is_ok() && kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY
            {
                let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
            }
            Ok(())
        }));
        let _ = core.add_PermissionRequested(&handler, &mut token);
    }
}

/// Open a native Windows folder picker (`IFileOpenDialog` with `FOS_PICKFOLDERS`)
/// for loading unpacked Chrome/Brave Manifest V3 extensions.
pub fn pick_extension_folder(owner: &Window) -> Option<String> {
    let hwnd = HWND(owner.hwnd() as *mut c_void);
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        let title = HSTRING::from("Select Unpacked Chrome / Brave Extension Folder");
        let _ = dialog.SetTitle(&title);
        if dialog.Show(Some(hwnd)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = take_pwstr(pwstr);
        if path.trim().is_empty() {
            None
        } else {
            Some(path)
        }
    }
}

/// Reveal a downloaded file in Windows Explorer (`/select,<path>`), validating
/// that the path exists on the local filesystem first.
pub fn open_download_folder(path_str: &str) {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return;
    }
    let path = Path::new(trimmed);
    if path.is_file() {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    } else if path.is_dir() {
        let _ = std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn();
    } else if let Some(parent) = path.parent() {
        if parent.is_dir() {
            let _ = std::process::Command::new("explorer.exe")
                .arg(parent)
                .spawn();
        }
    }
}

/// Set `ICoreWebView2Controller2::SetDefaultBackgroundColor` explicitly so new
/// tabs and window resizes never flash white.
pub fn set_default_background_color(webview: &WebView, rgba: (u8, u8, u8, u8)) {
    if let Ok(ctrl2) = webview.controller().cast::<ICoreWebView2Controller2>() {
        let color = COREWEBVIEW2_COLOR {
            R: rgba.0,
            G: rgba.1,
            B: rgba.2,
            A: rgba.3,
        };
        unsafe {
            let _ = ctrl2.SetDefaultBackgroundColor(color);
        }
    }
}

/// Toggle WebView2 `ICoreWebView2_19::SetMemoryUsageTargetLevel` (`Low` / `Normal`).
pub fn set_memory_usage_low(webview: &WebView, low: bool) {
    let level = if low {
        MemoryUsageLevel::Low
    } else {
        MemoryUsageLevel::Normal
    };
    let _ = webview.set_memory_usage_level(level);
}

/// Strip unnecessary browser chrome features from the Chrome UI WebView
/// (context menus, status bar, zoom control, built-in error pages, autofill,
/// pinch zoom, swipe navigation, and release-mode DevTools) and immediately
/// pin it to `MemoryUsageLevel::Low` so Chrome UI uses minimal RAM.
pub fn configure_chrome_settings(webview: &WebView) {
    set_memory_usage_low(webview, true);

    let core = webview.webview();
    unsafe {
        if let Ok(settings) = core.Settings() {
            let _ = settings.SetAreDefaultContextMenusEnabled(false);
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetIsZoomControlEnabled(false);
            let _ = settings.SetIsBuiltInErrorPageEnabled(false);
            let _ = settings.SetAreDevToolsEnabled(cfg!(debug_assertions));

            if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
                let _ = s4.SetIsGeneralAutofillEnabled(false);
                let _ = s4.SetIsPasswordAutosaveEnabled(false);
            }
            if let Ok(s5) = settings.cast::<ICoreWebView2Settings5>() {
                let _ = s5.SetIsPinchZoomEnabled(false);
            }
            if let Ok(s6) = settings.cast::<ICoreWebView2Settings6>() {
                let _ = s6.SetIsSwipeNavigationEnabled(false);
            }
        }
    }
}

/// Enable native WebView2 zoom controls (`Ctrl + Mouse Wheel`, pinch zoom, and
/// `ICoreWebView2Controller::SetZoomFactor`) on **Content WebViews** only.
/// (`wry` defaults `zoom_hotkeys_enabled` to `false`, which disables zoom controls!)
pub fn configure_content_zoom_settings(webview: &WebView) {
    let core = webview.webview();
    unsafe {
        if let Ok(settings) = core.Settings() {
            let _ = settings.SetIsZoomControlEnabled(true);
            if let Ok(s5) = settings.cast::<ICoreWebView2Settings5>() {
                let _ = s5.SetIsPinchZoomEnabled(true);
            }
        }
    }
}

/// Set `ICoreWebView2Controller::SetZoomFactor` directly on a Content WebView.
pub fn set_zoom_factor(webview: &WebView, factor: f64) {
    let clamped = factor.clamp(0.5, 2.0);
    let controller = webview.controller();
    unsafe {
        let _ = controller.SetZoomFactor(clamped);
    }
}

/// Read the current `ICoreWebView2Controller::ZoomFactor` (defaults to `1.0`).
pub fn zoom_factor(webview: &WebView) -> f64 {
    let controller = webview.controller();
    let mut factor = 1.0_f64;
    unsafe {
        if controller.ZoomFactor(&mut factor).is_ok() {
            return factor;
        }
    }
    1.0
}

/// Observe native WebView2 zoom changes (e.g. `Ctrl + Mouse Wheel` or pinch zoom)
/// via `ICoreWebView2Controller::add_ZoomFactorChanged`.
pub fn attach_zoom_changed_hook<F>(webview: &WebView, on_zoom_changed: F)
where
    F: Fn(u16) + 'static,
{
    let controller = webview.controller();
    unsafe {
        let mut token: i64 = 0;
        let handler = ZoomFactorChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(ctrl) = sender.as_ref() {
                let mut factor = 1.0_f64;
                if ctrl.ZoomFactor(&mut factor).is_ok() {
                    let pct = (factor * 100.0).round().clamp(50.0, 200.0) as u16;
                    on_zoom_changed(pct);
                }
            }
            Ok(())
        }));
        let _ = controller.add_ZoomFactorChanged(&handler, &mut token);
    }
}

/// Open WebView2's native browser print dialog (`ICoreWebView2_16::ShowPrintUI`),
/// falling back to `window.print()` on older WebView2 runtimes.
pub fn show_print_ui(webview: &WebView) {
    if let Ok(wv16) = webview.webview().cast::<ICoreWebView2_16>() {
        if unsafe { wv16.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER) }.is_ok() {
            return;
        }
    }
    let _ = webview.evaluate_script("window.print();");
}

/// Open Chromium DevTools for a Content WebView via `ICoreWebView2::OpenDevToolsWindow`.
pub fn open_devtools(webview: &WebView) {
    let core = webview.webview();
    unsafe {
        let _ = core.OpenDevToolsWindow();
    }
}

/// Clear selected WebView2 profile browsing data kinds (`ICoreWebView2Profile2::ClearBrowsingData`).
pub fn clear_browsing_data<F>(
    webview: &WebView,
    clear_history: bool,
    clear_cache: bool,
    clear_cookies: bool,
    on_done: F,
) where
    F: FnOnce(Result<(), String>) + 'static,
{
    let mut kinds_bits: i32 = 0;
    if clear_history {
        kinds_bits |= COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY.0;
    }
    if clear_cache {
        kinds_bits |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
    }
    if clear_cookies {
        kinds_bits |= COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE.0;
    }
    if kinds_bits == 0 {
        on_done(Ok(()));
        return;
    }

    let profile2 = (|| -> Result<ICoreWebView2Profile2, String> {
        let wv13 = webview
            .webview()
            .cast::<ICoreWebView2_13>()
            .map_err(|e| format!("ICoreWebView2_13 unavailable: {e}"))?;
        let profile = unsafe { wv13.Profile() }.map_err(|e| format!("Profile unavailable: {e}"))?;
        profile
            .cast::<ICoreWebView2Profile2>()
            .map_err(|e| format!("ICoreWebView2Profile2 unavailable: {e}"))
    })();

    let Ok(profile2) = profile2 else {
        on_done(Err(profile2.unwrap_err()));
        return;
    };

    let mut cb = Some(on_done);
    let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |res| {
        if let Some(done) = cb.take() {
            match res {
                Ok(()) => done(Ok(())),
                Err(e) => done(Err(format!("ClearBrowsingData failed: {e}"))),
            }
        }
        Ok(())
    }));

    if let Err(err) =
        unsafe { profile2.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS(kinds_bits), &handler) }
    {
        // Note: handler was not invoked on immediate error.
        eprintln!("[shell] ClearBrowsingData call failed: {err}");
    }
}

/// Returns `true` if the active WebView2 runtime exposes `ICoreWebView2Profile7`
/// for real unpacked Chromium Manifest V3 extensions.
pub fn supports_browser_extensions(webview: &WebView) -> bool {
    get_profile7(webview).is_ok()
}

fn get_profile7(webview: &WebView) -> Result<ICoreWebView2Profile7, String> {
    let wv13 = webview
        .webview()
        .cast::<ICoreWebView2_13>()
        .map_err(|e| format!("WebView2 Profile API unavailable: {e}"))?;
    let profile = unsafe { wv13.Profile() }.map_err(|e| format!("WebView2 Profile error: {e}"))?;
    profile
        .cast::<ICoreWebView2Profile7>()
        .map_err(|_| "WebView2 Runtime does not support Profile7 browser extensions".to_string())
}

/// Load an unpacked Chromium/Brave extension directory into the shared WebView2 profile.
pub fn add_browser_extension<F>(webview: &WebView, folder_path: &str, on_done: F)
where
    F: FnOnce(Result<WebViewExtensionRecord, String>) + 'static,
{
    let profile7 = match get_profile7(webview) {
        Ok(p) => p,
        Err(err) => {
            on_done(Err(err));
            return;
        }
    };

    let mut cb = Some(on_done);
    let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |res, ext| {
        let outcome = match (res, ext) {
            (Ok(()), Some(ext)) => unsafe {
                let mut id_pw = PWSTR::null();
                let mut name_pw = PWSTR::null();
                let mut enabled = BOOL::default();
                let _ = ext.Id(&mut id_pw);
                let _ = ext.Name(&mut name_pw);
                let _ = ext.IsEnabled(&mut enabled);
                Ok(WebViewExtensionRecord {
                    id: take_pwstr(id_pw),
                    name: take_pwstr(name_pw),
                    enabled: enabled.as_bool(),
                })
            },
            (Err(e), _) => Err(format!(
                "Failed to load extension (ensure folder contains a valid manifest.json): {e}"
            )),
            (Ok(()), None) => Err("Extension loaded without metadata".to_string()),
        };
        if let Some(done) = cb.take() {
            done(outcome);
        }
        Ok(())
    }));

    let path_h = HSTRING::from(folder_path);
    if let Err(err) = unsafe { profile7.AddBrowserExtension(&path_h, &handler) } {
        eprintln!("[shell] AddBrowserExtension failed: {err}");
    }
}

/// Enumerate all Chromium extensions currently registered in `ICoreWebView2Profile7`.
pub fn get_browser_extensions<F>(webview: &WebView, on_done: F)
where
    F: FnOnce(Result<Vec<WebViewExtensionRecord>, String>) + 'static,
{
    let profile7 = match get_profile7(webview) {
        Ok(p) => p,
        Err(err) => {
            on_done(Err(err));
            return;
        }
    };

    let mut cb = Some(on_done);
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |res, list| {
        let outcome = match (res, list) {
            (Ok(()), Some(list)) => unsafe {
                let mut count: u32 = 0;
                let _ = list.Count(&mut count);
                let mut out = Vec::with_capacity(count as usize);
                for idx in 0..count {
                    if let Ok(ext) = list.GetValueAtIndex(idx) {
                        let mut id_pw = PWSTR::null();
                        let mut name_pw = PWSTR::null();
                        let mut enabled = BOOL::default();
                        let _ = ext.Id(&mut id_pw);
                        let _ = ext.Name(&mut name_pw);
                        let _ = ext.IsEnabled(&mut enabled);
                        out.push(WebViewExtensionRecord {
                            id: take_pwstr(id_pw),
                            name: take_pwstr(name_pw),
                            enabled: enabled.as_bool(),
                        });
                    }
                }
                Ok(out)
            },
            (Err(e), _) => Err(format!("Failed to list browser extensions: {e}")),
            (Ok(()), None) => Ok(Vec::new()),
        };
        if let Some(done) = cb.take() {
            done(outcome);
        }
        Ok(())
    }));

    if let Err(err) = unsafe { profile7.GetBrowserExtensions(&handler) } {
        eprintln!("[shell] GetBrowserExtensions failed: {err}");
    }
}

/// Enable or disable an installed WebView2 extension by ID.
pub fn set_browser_extension_enabled<F>(webview: &WebView, ext_id: &str, enabled: bool, on_done: F)
where
    F: FnOnce(Result<(), String>) + 'static,
{
    let profile7 = match get_profile7(webview) {
        Ok(p) => p,
        Err(err) => {
            on_done(Err(err));
            return;
        }
    };

    let target_id = ext_id.to_string();
    let mut cb = Some(on_done);
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |res, list| {
        if let Err(e) = res {
            if let Some(done) = cb.take() {
                done(Err(format!("Failed to locate extension: {e}")));
            }
            return Ok(());
        }
        let Some(list) = list else {
            if let Some(done) = cb.take() {
                done(Err("Extension list unavailable".to_string()));
            }
            return Ok(());
        };
        unsafe {
            let mut count: u32 = 0;
            let _ = list.Count(&mut count);
            for idx in 0..count {
                if let Ok(ext) = list.GetValueAtIndex(idx) {
                    let mut id_pw = PWSTR::null();
                    let _ = ext.Id(&mut id_pw);
                    if take_pwstr(id_pw) == target_id {
                        let mut inner_cb = cb.take();
                        let enable_handler =
                            BrowserExtensionEnableCompletedHandler::create(Box::new(move |hr| {
                                if let Some(done) = inner_cb.take() {
                                    done(hr.map_err(|e| format!("Extension toggle failed: {e}")));
                                }
                                Ok(())
                            }));
                        let _ = ext.Enable(enabled, &enable_handler);
                        return Ok(());
                    }
                }
            }
        }
        if let Some(done) = cb.take() {
            done(Err("Extension not found in profile".to_string()));
        }
        Ok(())
    }));

    if let Err(err) = unsafe { profile7.GetBrowserExtensions(&handler) } {
        eprintln!("[shell] GetBrowserExtensions (toggle) failed: {err}");
    }
}

/// Remove an installed WebView2 extension by ID.
pub fn remove_browser_extension<F>(webview: &WebView, ext_id: &str, on_done: F)
where
    F: FnOnce(Result<(), String>) + 'static,
{
    let profile7 = match get_profile7(webview) {
        Ok(p) => p,
        Err(err) => {
            on_done(Err(err));
            return;
        }
    };

    let target_id = ext_id.to_string();
    let mut cb = Some(on_done);
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |res, list| {
        if let Err(e) = res {
            if let Some(done) = cb.take() {
                done(Err(format!("Failed to locate extension: {e}")));
            }
            return Ok(());
        }
        let Some(list) = list else {
            if let Some(done) = cb.take() {
                done(Err("Extension list unavailable".to_string()));
            }
            return Ok(());
        };
        unsafe {
            let mut count: u32 = 0;
            let _ = list.Count(&mut count);
            for idx in 0..count {
                if let Ok(ext) = list.GetValueAtIndex(idx) {
                    let mut id_pw = PWSTR::null();
                    let _ = ext.Id(&mut id_pw);
                    if take_pwstr(id_pw) == target_id {
                        let mut inner_cb = cb.take();
                        let rm_handler =
                            BrowserExtensionRemoveCompletedHandler::create(Box::new(move |hr| {
                                if let Some(done) = inner_cb.take() {
                                    done(hr.map_err(|e| format!("Extension remove failed: {e}")));
                                }
                                Ok(())
                            }));
                        let _ = ext.Remove(&rm_handler);
                        return Ok(());
                    }
                }
            }
        }
        if let Some(done) = cb.take() {
            done(Ok(()));
        }
        Ok(())
    }));

    if let Err(err) = unsafe { profile7.GetBrowserExtensions(&handler) } {
        eprintln!("[shell] GetBrowserExtensions (remove) failed: {err}");
    }
}

/// Attach `ICoreWebView2_4::add_DownloadStarting` to track download progress and
/// completion in real time while suppressing WebView2's default Edge download popup.
pub fn attach_download_hook<F>(webview: &WebView, on_download_update: F)
where
    F: Fn(DownloadItem) + 'static,
{
    let Ok(wv4) = webview.webview().cast::<ICoreWebView2_4>() else {
        return;
    };

    let on_update = Rc::new(on_download_update);
    unsafe {
        let mut token: i64 = 0;
        let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let op = args.DownloadOperation()?;
            let _ = args.SetHandled(true);

            let id = NEXT_DOWNLOAD_ID.fetch_add(1, Ordering::Relaxed);
            let save_path = {
                let mut pw = PWSTR::null();
                if args.ResultFilePath(&mut pw).is_ok() {
                    take_pwstr(pw)
                } else {
                    read_download_path(&op)
                }
            };
            let initial = snapshot_download(id, &op, &save_path);
            on_update(initial);

            let cb_bytes = Rc::clone(&on_update);
            let path_bytes = save_path.clone();
            let mut bytes_token: i64 = 0;
            let bytes_handler = BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                if let Some(op) = op.as_ref() {
                    cb_bytes(snapshot_download(id, op, &path_bytes));
                }
                Ok(())
            }));
            let _ = op.add_BytesReceivedChanged(&bytes_handler, &mut bytes_token);

            let cb_state = Rc::clone(&on_update);
            let path_state = save_path;
            let mut state_token: i64 = 0;
            let state_handler = StateChangedEventHandler::create(Box::new(move |op, _| {
                if let Some(op) = op.as_ref() {
                    cb_state(snapshot_download(id, op, &path_state));
                }
                Ok(())
            }));
            let _ = op.add_StateChanged(&state_handler, &mut state_token);

            Ok(())
        }));
        let _ = wv4.add_DownloadStarting(&handler, &mut token);
    }
}

unsafe fn read_download_path(op: &ICoreWebView2DownloadOperation) -> String {
    let mut pw = PWSTR::null();
    if op.ResultFilePath(&mut pw).is_ok() {
        take_pwstr(pw)
    } else {
        String::new()
    }
}

unsafe fn snapshot_download(
    id: u64,
    op: &ICoreWebView2DownloadOperation,
    fallback_path: &str,
) -> DownloadItem {
    let url = {
        let mut pw = PWSTR::null();
        if op.Uri(&mut pw).is_ok() {
            take_pwstr(pw)
        } else {
            String::new()
        }
    };
    let live_path = read_download_path(op);
    let save_path = if live_path.is_empty() {
        fallback_path.to_string()
    } else {
        live_path
    };
    let filename = Path::new(&save_path)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "download".to_string());

    let mut received: i64 = 0;
    let mut total: i64 = 0;
    let _ = op.BytesReceived(&mut received);
    let _ = op.TotalBytesToReceive(&mut total);

    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
    let _ = op.State(&mut state);
    let state_str = match state {
        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => "completed",
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => "interrupted",
        COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS => "in_progress",
        _ => "in_progress",
    };

    DownloadItem {
        id,
        filename,
        url,
        save_path,
        received_bytes: received.max(0) as u64,
        total_bytes: total.max(0) as u64,
        state: state_str.to_string(),
    }
}

/// Collect our host PID plus every descendant child PID (all spawned
/// `msedgewebview2.exe` browser/GPU/network/renderer processes) via a single
/// `CreateToolhelp32Snapshot` pass.
fn collect_process_tree_pids() -> Vec<u32> {
    let root_pid = unsafe { GetCurrentProcessId() };
    let mut tree = vec![root_pid];

    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return tree;
    };

    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    unsafe {
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                children_map
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push(entry.th32ProcessID);
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }

    let mut queue = VecDeque::new();
    queue.push_back(root_pid);
    while let Some(pid) = queue.pop_front() {
        if let Some(kids) = children_map.get(&pid) {
            for &child in kids {
                if !tree.contains(&child) {
                    tree.push(child);
                    queue.push_back(child);
                }
            }
        }
    }

    tree
}

/// Measure `(process_count, total_working_set_mb, total_private_mb)` across
/// `brave-rust.exe` and all descendant WebView2 processes.
pub fn sample_process_tree_memory() -> (u32, f32, f32) {
    let pids = collect_process_tree_pids();
    let mut counted: u32 = 0;
    let mut total_ws: u64 = 0;
    let mut total_private: u64 = 0;

    for pid in pids {
        unsafe {
            let handle = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                false,
                pid,
            )
            .or_else(|_| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid));

            let Ok(handle) = handle else {
                continue;
            };

            let mut counters = PROCESS_MEMORY_COUNTERS_EX {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                ..Default::default()
            };

            let ok = K32GetProcessMemoryInfo(
                handle,
                (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX)
                    .cast::<PROCESS_MEMORY_COUNTERS>(),
                counters.cb,
            );
            let _ = CloseHandle(handle);

            if ok.as_bool() {
                counted += 1;
                total_ws = total_ws.saturating_add(counters.WorkingSetSize as u64);
                total_private = total_private.saturating_add(counters.PrivateUsage as u64);
            }
        }
    }

    (
        counted.max(1),
        (total_ws as f32) / BYTES_PER_MIB,
        (total_private as f32) / BYTES_PER_MIB,
    )
}

/// Release unused working-set pages back to Windows across `brave-rust.exe`
/// and all descendant WebView2 processes via `K32EmptyWorkingSet`.
pub fn trim_process_tree_memory() {
    let pids = collect_process_tree_pids();
    let current_pid = unsafe { GetCurrentProcessId() };

    for pid in pids {
        unsafe {
            if pid == current_pid {
                let _ = K32EmptyWorkingSet(GetCurrentProcess());
                continue;
            }
            if let Ok(handle) = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                let _ = K32EmptyWorkingSet(handle);
                let _ = CloseHandle(handle);
            }
        }
    }
}

/// Enable or disable Windows EcoQoS (`ProcessPowerThrottling` execution speed
/// and timer resolution throttling) across the host process and descendant
/// WebView2 processes when unfocused/minimized. Safely ignored on older Windows
/// builds or protected child processes.
pub fn set_process_eco_qos(enabled: bool) {
    let mask =
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: mask,
        StateMask: if enabled { mask } else { 0 },
    };
    let state_ptr = (&state as *const PROCESS_POWER_THROTTLING_STATE).cast::<c_void>();
    let state_size = std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;

    let current_pid = unsafe { GetCurrentProcessId() };
    let pids = collect_process_tree_pids();
    for pid in pids {
        unsafe {
            if pid == current_pid {
                let _ = SetProcessInformation(
                    GetCurrentProcess(),
                    ProcessPowerThrottling,
                    state_ptr,
                    state_size,
                );
                continue;
            }
            if let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
                let _ = SetProcessInformation(
                    handle,
                    ProcessPowerThrottling,
                    state_ptr,
                    state_size,
                );
                let _ = CloseHandle(handle);
            }
        }
    }
}

/// Enforce `WS_CLIPSIBLINGS` and deterministic sibling z-order (`HWND_BOTTOM` for
/// Chrome UI, `HWND_TOP` for the active Content WebView) so child HWNDs never
/// bleed or clip into each other.
pub fn configure_z_order(webview: &WebView, z: ZOrder) {
    let hwnd = webview.hwnd();
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let clip_flag = WS_CLIPSIBLINGS.0 as isize;
        if (style & clip_flag) == 0 {
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style | clip_flag);
        }

        let insert_after = match z {
            ZOrder::Bottom => HWND_BOTTOM,
            ZOrder::Top => HWND_TOP,
        };
        let _ = SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOOWNERZORDER | SWP_NOSIZE,
        );
    }
}

/// Abort an in-flight navigation/load cleanly via `ICoreWebView2::Stop`.
pub fn stop_loading(webview: &WebView) {
    let core = webview.webview();
    unsafe {
        let _ = core.Stop();
    }
}

/// Soft-suspend a background tab using WebView2's `ICoreWebView2_3::TrySuspend`
/// + `MemoryUsageLevel::Low` after hiding the child HWND.
pub fn suspend(webview: &WebView) {
    let _ = webview.set_visible(false);
    set_memory_usage_low(webview, true);

    if let Ok(wv3) = webview.webview().cast::<ICoreWebView2_3>() {
        let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            let _ = wv3.TrySuspend(&handler);
        }
    }
}

/// Resume a suspended WebView2 tab via `ICoreWebView2_3::Resume` and restore
/// normal memory usage + visibility.
pub fn resume(webview: &WebView) {
    if let Ok(wv3) = webview.webview().cast::<ICoreWebView2_3>() {
        unsafe {
            let _ = wv3.Resume();
        }
    }
    set_memory_usage_low(webview, false);
    let _ = webview.set_visible(true);
}

/// Query `ICoreWebView2_8::IsDocumentPlayingAudio`, gracefully returning `false`
/// on older WebView2 runtimes or COM errors.
pub fn is_playing_audio(webview: &WebView) -> bool {
    let Ok(wv8) = webview.webview().cast::<ICoreWebView2_8>() else {
        return false;
    };
    let mut playing = BOOL::default();
    unsafe {
        if wv8.IsDocumentPlayingAudio(&mut playing).is_ok() {
            return playing.as_bool();
        }
    }
    false
}

/// Wire Brave Shields (`adblock-rust`) into WebView2's `WebResourceRequested`
/// pipeline so blocked ad/tracker requests receive an empty `204 No Content`
/// response and update UI counters in real time.
pub fn attach_shields_hook<F>(webview: &WebView, shields: ShieldsEngine, on_blocked: F)
where
    F: Fn(BlockKind) + 'static,
{
    let core = webview.webview();
    let env = webview.environment();

    unsafe {
        let star = HSTRING::from("*");
        let filter_ok = match core.cast::<ICoreWebView2_22>() {
            Ok(wv22) => wv22
                .AddWebResourceRequestedFilterWithRequestSourceKinds(
                    &star,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )
                .is_ok(),
            Err(_) => false,
        };
        if !filter_ok {
            let _ = core.AddWebResourceRequestedFilter(
                &star,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            );
        }

        let mut token: i64 = 0;
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let Some(args) = args else {
                return Ok(());
            };

            let request = args.Request()?;
            let uri = {
                let mut pwstr = PWSTR::null();
                request.Uri(&mut pwstr)?;
                take_pwstr(pwstr)
            };

            if is_internal_or_chrome_url(&uri) {
                return Ok(());
            }

            let method = {
                let mut pwstr = PWSTR::null();
                if request.Method(&mut pwstr).is_ok() {
                    take_pwstr(pwstr).to_ascii_lowercase()
                } else {
                    "get".to_string()
                }
            };

            // Never intercept CORS preflight requests — returning a bare 204
            // without Access-Control-Allow-Origin breaks XHR/fetch & DRM license
            // flows (e.g. Spotify `spclient.wg.spotify.com` Widevine requests).
            if method == "options" {
                return Ok(());
            }

            let source_url = sender
                .as_ref()
                .and_then(|wv| read_source_url(wv))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| uri.clone());

            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            let _ = args.ResourceContext(&mut ctx);
            let request_type = map_resource_context(ctx);

            let decision =
                shields.check_request_with_method(&uri, &source_url, request_type, &method);
            if decision.blocked {
                let reason = HSTRING::from("No Content");
                let headers = HSTRING::from("Content-Type: text/plain\r\n");
                if let Ok(resp) = env.CreateWebResourceResponse(None, 204, &reason, &headers) {
                    let _ = args.SetResponse(&resp);
                }
                on_blocked(decision.kind.unwrap_or(BlockKind::Ad));
            }

            Ok(())
        }));

        let _ = core.add_WebResourceRequested(&handler, &mut token);
    }
}

/// Read the current tab's favicon URI from `ICoreWebView2_15::FaviconUri`,
/// returning `None` if unavailable or empty.
pub fn favicon_uri(webview: &WebView) -> Option<String> {
    let core = webview.webview();
    unsafe { read_favicon_uri(&core) }
}

/// Attach WebView2 navigation/state observers (`SourceChanged`, `HistoryChanged`,
/// `IsDocumentPlayingAudioChanged`, and `FaviconChanged`) so SPA URL updates,
/// Back/Forward buttons, tab audio indicators, and real website favicons stay
/// synchronized in real time.
pub fn attach_content_state_hooks<FSrc, FHist, FAud, FFav>(
    webview: &WebView,
    on_source_changed: FSrc,
    on_history_changed: FHist,
    on_audio_changed: FAud,
    on_favicon_changed: FFav,
) where
    FSrc: Fn(String) + 'static,
    FHist: Fn(bool, bool) + 'static,
    FAud: Fn(bool) + 'static,
    FFav: Fn(Option<String>) + 'static,
{
    let core = webview.webview();
    let on_favicon = Rc::new(on_favicon_changed);

    unsafe {
        let on_favicon_src = Rc::clone(&on_favicon);
        let mut src_token: i64 = 0;
        let src_handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender.as_ref() {
                if let Some(url) = read_source_url(wv) {
                    on_source_changed(url);
                }
                if let Some(fav) = read_favicon_uri(wv) {
                    on_favicon_src(Some(fav));
                }
            }
            Ok(())
        }));
        let _ = core.add_SourceChanged(&src_handler, &mut src_token);

        let mut hist_token: i64 = 0;
        let hist_handler = HistoryChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender.as_ref() {
                let mut back = BOOL::default();
                let mut fwd = BOOL::default();
                let _ = wv.CanGoBack(&mut back);
                let _ = wv.CanGoForward(&mut fwd);
                on_history_changed(back.as_bool(), fwd.as_bool());
            }
            Ok(())
        }));
        let _ = core.add_HistoryChanged(&hist_handler, &mut hist_token);

        if let Ok(wv8) = core.cast::<ICoreWebView2_8>() {
            let mut audio_token: i64 = 0;
            let audio_handler =
                IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(wv) = sender.as_ref() {
                        if let Ok(inner8) = wv.cast::<ICoreWebView2_8>() {
                            let mut playing = BOOL::default();
                            if inner8.IsDocumentPlayingAudio(&mut playing).is_ok() {
                                on_audio_changed(playing.as_bool());
                            }
                        }
                    }
                    Ok(())
                }));
            let _ = wv8.add_IsDocumentPlayingAudioChanged(&audio_handler, &mut audio_token);
        }

        if let Ok(wv15) = core.cast::<ICoreWebView2_15>() {
            let mut fav_token: i64 = 0;
            let fav_handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                let uri = sender.as_ref().and_then(|wv| read_favicon_uri(wv));
                on_favicon(uri);
                Ok(())
            }));
            let _ = wv15.add_FaviconChanged(&fav_handler, &mut fav_token);
        }
    }
}

/// Intercept browser-level keyboard shortcuts directly from WebView2 controllers
/// so hotkeys work identically whether focus is inside Chrome UI or web content.
pub fn attach_accelerator_hook<F>(webview: &WebView, on_shortcut: F)
where
    F: Fn(BrowserShortcut) + 'static,
{
    let controller = webview.controller();
    unsafe {
        let mut token: i64 = 0;
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };

            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            args.KeyEventKind(&mut kind)?;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }

            let mut vk: u32 = 0;
            args.VirtualKey(&mut vk)?;

            let ctrl = key_down(VK_CONTROL.0 as i32);
            let shift = key_down(VK_SHIFT.0 as i32);
            let alt = key_down(VK_MENU.0 as i32);

            if let Some(shortcut) = match_shortcut(vk, ctrl, shift, alt) {
                let _ = args.SetHandled(true);
                on_shortcut(shortcut);
            }

            Ok(())
        }));
        let _ = controller.add_AcceleratorKeyPressed(&handler, &mut token);
    }
}

#[inline]
unsafe fn key_down(vk: i32) -> bool {
    (GetKeyState(vk) as u16 & 0x8000) != 0
}

fn match_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<BrowserShortcut> {
    if ctrl && !alt {
        match (vk, shift) {
            (0x54, false) => return Some(BrowserShortcut::NewTab),          // Ctrl+T
            (0x57, false) => return Some(BrowserShortcut::CloseTab),        // Ctrl+W
            (0x4E, true) => return Some(BrowserShortcut::NewPrivateWindow), // Ctrl+Shift+N
            (0x4E, false) => return Some(BrowserShortcut::NewWindow),       // Ctrl+N
            (0x4C, false) => return Some(BrowserShortcut::FocusOmnibox),    // Ctrl+L
            (0x52, false) => return Some(BrowserShortcut::Reload),          // Ctrl+R
            (0x50, false) => return Some(BrowserShortcut::Print),           // Ctrl+P
            (0x46, false) => return Some(BrowserShortcut::FindInPage),      // Ctrl+F
            (0x4A, false) => return Some(BrowserShortcut::ToggleDownloads), // Ctrl+J
            (0x49, true) => return Some(BrowserShortcut::OpenDevTools),     // Ctrl+Shift+I
            (k, true) if k == VK_DELETE.0 as u32 => {
                return Some(BrowserShortcut::OpenClearBrowsingData); // Ctrl+Shift+Del
            }
            (k, false) if k == VK_TAB.0 as u32 => return Some(BrowserShortcut::NextTab),
            (k, true) if k == VK_TAB.0 as u32 => return Some(BrowserShortcut::PrevTab),
            (k, _) if k == VK_OEM_PLUS.0 as u32 || k == VK_ADD.0 as u32 => {
                return Some(BrowserShortcut::ZoomIn); // Ctrl+= / Ctrl++
            }
            (k, _) if k == VK_OEM_MINUS.0 as u32 || k == VK_SUBTRACT.0 as u32 => {
                return Some(BrowserShortcut::ZoomOut); // Ctrl+-
            }
            (0x30, false) => return Some(BrowserShortcut::ZoomReset), // Ctrl+0
            (k, false) if k == VK_NUMPAD0.0 as u32 => return Some(BrowserShortcut::ZoomReset),
            _ => {}
        }
    }

    if !ctrl && !alt && !shift {
        if vk == VK_F5.0 as u32 {
            return Some(BrowserShortcut::Reload);
        }
        if vk == VK_F11.0 as u32 {
            return Some(BrowserShortcut::ToggleFullscreen);
        }
        if vk == VK_F12.0 as u32 {
            return Some(BrowserShortcut::OpenDevTools);
        }
    }

    if alt && !ctrl && !shift {
        if vk == 0x44 {
            return Some(BrowserShortcut::FocusOmnibox); // Alt+D
        }
        if vk == VK_LEFT.0 as u32 {
            return Some(BrowserShortcut::GoBack);
        }
        if vk == VK_RIGHT.0 as u32 {
            return Some(BrowserShortcut::GoForward);
        }
    }

    None
}

unsafe fn read_source_url(webview: &ICoreWebView2) -> Option<String> {
    let mut pwstr = PWSTR::null();
    webview.Source(&mut pwstr).ok()?;
    Some(take_pwstr(pwstr))
}

unsafe fn read_favicon_uri(webview: &ICoreWebView2) -> Option<String> {
    let wv15 = webview.cast::<ICoreWebView2_15>().ok()?;
    let mut pwstr = PWSTR::null();
    wv15.FaviconUri(&mut pwstr).ok()?;
    let uri = take_pwstr(pwstr);
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn map_resource_context(ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match ctx {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "document",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "fetch",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "csp",
        _ => "other",
    }
}
