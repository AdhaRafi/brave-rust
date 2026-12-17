//! Windows-specific WebView2 COM integration (Shields network interception,
//! Hybrid Memory Saver TrySuspend/Resume/Audio detection, HWND z-order,
//! Chrome WebView hardening, DWM Windows 11 polish, process-tree RAM telemetry,
//! working-set trimming, EcoQoS, and accelerator hooks).

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::rc::Rc;

use tao::platform::windows::WindowExtWindows;
use tao::window::Window;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller2, ICoreWebView2Settings4, ICoreWebView2Settings5,
    ICoreWebView2Settings6, ICoreWebView2_15, ICoreWebView2_22, ICoreWebView2_3, ICoreWebView2_8,
    COREWEBVIEW2_COLOR, COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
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
    take_pwstr, AcceleratorKeyPressedEventHandler, FaviconChangedEventHandler,
    HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
    SourceChangedEventHandler, TrySuspendCompletedHandler, WebResourceRequestedEventHandler,
};
use windows::Win32::Foundation::{CloseHandle, HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_MAINWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWMWCP_ROUND, DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE,
};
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
    GetKeyState, VK_CONTROL, VK_F5, VK_LEFT, VK_MENU, VK_RIGHT, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, LoadImageW, SendMessageW, SetWindowLongPtrW, SetWindowPos, GWL_STYLE,
    HWND_BOTTOM, HWND_TOP, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, WM_SETICON,
    WS_CLIPSIBLINGS,
};
use windows_core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR};
use wry::{MemoryUsageLevel, WebView, WebViewExtWindows};

use crate::shields::{BlockKind, ShieldsEngine};
use crate::webview::{is_internal_or_chrome_url, BrowserShortcut, ZOrder};

/// Normal Brave border color `#343440` as Win32 COLORREF (`0x00BBGGRR`).
const DWM_BORDER_NORMAL: u32 = 0x0040_3434;
/// Private Brave border color `#4b2f75` as Win32 COLORREF (`0x00BBGGRR`).
const DWM_BORDER_PRIVATE: u32 = 0x0075_2F4B;

const BYTES_PER_MIB: f32 = 1024.0 * 1024.0;

/// Apply native Windows 11 DWM glass & polish to the frameless browser window:
/// - Immersive dark mode (so Acrylic/Mica renders dark frosted glass)
/// - Full-client glass frame (`DwmExtendFrameIntoClientArea` with `-1` margins)
/// - Frosted Acrylic system backdrop (`DWMSBT_TRANSIENTWINDOW`, falling back to
///   `DWMSBT_MAINWINDOW` Mica on older Win11 builds, gracefully ignored on Win10)
/// - Rounded corners and a crisp hairline border matching Brave Dark/Private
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

        // Bind embedded EXE icon resource ID 1 explicitly to both ICON_SMALL (16x16)
        // and ICON_BIG (32x32) so Windows 11 Task Manager & Taskbar never fall back
        // to the blank default icon on frameless windows.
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

            // Fast-path skip for embedded UI, New Tab Page, data/blob/about URLs.
            if is_internal_or_chrome_url(&uri) {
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

            let method = {
                let mut pwstr = PWSTR::null();
                if request.Method(&mut pwstr).is_ok() {
                    take_pwstr(pwstr).to_ascii_lowercase()
                } else {
                    "get".to_string()
                }
            };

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
            (k, false) if k == VK_TAB.0 as u32 => return Some(BrowserShortcut::NextTab),
            (k, true) if k == VK_TAB.0 as u32 => return Some(BrowserShortcut::PrevTab),
            _ => {}
        }
    }

    if !ctrl && !alt && !shift && vk == VK_F5.0 as u32 {
        return Some(BrowserShortcut::Reload);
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
