use std::borrow::Cow;

use serde::Serialize;

use crate::types::{ShieldStats, UiEvent};
pub use crate::types::{
    CHROME_TOP_HEIGHT, CHROME_UI_ORIGIN, NEWTAB_URL, SIDEBAR_RAIL_WIDTH, SIDE_PANEL_WIDTH,
};

/// Custom protocol entry URL for the embedded New Tab Page.
pub const NEWTAB_PROTOCOL_ORIGIN: &str = "brave-ntp://newtab/index.html";

pub const CHROME_HTML: &str = include_str!("chrome.html");
pub const CHROME_CSS: &str = include_str!("chrome.css");
pub const CHROME_JS: &str = include_str!("chrome.js");

pub const NEWTAB_HTML: &str = include_str!("newtab.html");
pub const NEWTAB_CSS: &str = include_str!("newtab.css");
pub const NEWTAB_JS: &str = include_str!("newtab.js");

/// Embedded UI asset payload ready for a custom protocol HTTP response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiAsset {
    pub mime: &'static str,
    pub bytes: Cow<'static, [u8]>,
}

impl UiAsset {
    const fn static_text(mime: &'static str, text: &'static str) -> Self {
        Self {
            mime,
            bytes: Cow::Borrowed(text.as_bytes()),
        }
    }

    fn owned_html(html: String) -> Self {
        Self {
            mime: "text/html; charset=utf-8",
            bytes: Cow::Owned(html.into_bytes()),
        }
    }
}

/// Extract normalized filename/path segment from custom protocol URIs such as:
/// - `chrome-ui://app/index.html`
/// - `http://chrome-ui.localhost/chrome.css`
/// - `brave-ntp://newtab/newtab.js?v=1`
/// - `/index.html` or `/`
fn normalized_asset_name(uri_or_path: &str) -> &str {
    let without_query = uri_or_path
        .split(['?', '#'])
        .next()
        .unwrap_or(uri_or_path);

    let path = if let Some(idx) = without_query.find("://") {
        let after_scheme = &without_query[idx + 3..];
        match after_scheme.find('/') {
            Some(slash) => &after_scheme[slash..],
            None => "/",
        }
    } else {
        without_query
    };

    path.trim_start_matches('/')
}

/// Resolve an embedded asset for the `chrome-ui` custom protocol.
pub fn resolve_chrome_asset(uri_or_path: &str) -> Option<UiAsset> {
    let name = normalized_asset_name(uri_or_path);
    let name = name.strip_prefix("app/").unwrap_or(name);
    match name {
        "" | "index.html" | "chrome.html" => {
            Some(UiAsset::static_text("text/html; charset=utf-8", CHROME_HTML))
        }
        "chrome.css" => Some(UiAsset::static_text("text/css; charset=utf-8", CHROME_CSS)),
        "chrome.js" => Some(UiAsset::static_text(
            "application/javascript; charset=utf-8",
            CHROME_JS,
        )),
        _ => None,
    }
}

#[derive(Serialize)]
struct NewTabInit<'a> {
    stats: ShieldStats,
    is_private: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    search_engine: Option<&'a str>,
}

/// Escape characters that are unsafe inside inline `<script>` tags or JS strings.
fn sanitize_json_for_inline_script(json: &str) -> String {
    json.replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

/// Render the embedded New Tab Page HTML with optional initial Shields stats & Private Mode theme
/// injected so the first paint has zero flicker.
pub fn render_newtab_html(stats: Option<&ShieldStats>, is_private: bool) -> String {
    let payload = NewTabInit {
        stats: stats.copied().unwrap_or_default(),
        is_private,
        search_engine: None,
    };
    let json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    let safe_json = sanitize_json_for_inline_script(&json);
    let bootstrap = format!("<script>window.__NEWTAB_INIT__ = {safe_json};</script>\n</head>");

    if NEWTAB_HTML.contains("</head>") {
        NEWTAB_HTML.replacen("</head>", &bootstrap, 1)
    } else {
        format!("{bootstrap}{NEWTAB_HTML}")
    }
}

/// Resolve an embedded asset for the `brave-ntp` (or `brave://newtab`) custom protocol.
pub fn resolve_newtab_asset(
    uri_or_path: &str,
    stats: Option<&ShieldStats>,
    is_private: bool,
) -> Option<UiAsset> {
    let name = normalized_asset_name(uri_or_path);
    let name = name.strip_prefix("newtab/").unwrap_or(name);
    match name {
        "" | "index.html" | "newtab.html" | "newtab" => {
            Some(UiAsset::owned_html(render_newtab_html(stats, is_private)))
        }
        "newtab.css" => Some(UiAsset::static_text("text/css; charset=utf-8", NEWTAB_CSS)),
        "newtab.js" => Some(UiAsset::static_text(
            "application/javascript; charset=utf-8",
            NEWTAB_JS,
        )),
        _ => None,
    }
}

/// Format a JS snippet that delivers a serialized `UiEvent` to `window.__BRAVE_EVENT__`.
pub fn ui_event_script(event: &UiEvent) -> Result<String, serde_json::Error> {
    let json = serde_json::to_string(event)?;
    let safe = sanitize_json_for_inline_script(&json);
    Ok(format!(
        "window.__BRAVE_EVENT__ && window.__BRAVE_EVENT__({safe});"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_chrome_assets_across_uri_variants() {
        let html = resolve_chrome_asset("chrome-ui://app/index.html").expect("index.html");
        assert_eq!(html.mime, "text/html; charset=utf-8");
        assert!(std::str::from_utf8(&html.bytes).unwrap().contains("chrome.js"));

        let win_css = resolve_chrome_asset("http://chrome-ui.localhost/chrome.css").expect("css");
        assert_eq!(win_css.mime, "text/css; charset=utf-8");
        assert!(std::str::from_utf8(&win_css.bytes).unwrap().contains("--chrome-top-height"));

        let js = resolve_chrome_asset("/chrome.js?v=1").expect("js");
        assert_eq!(js.mime, "application/javascript; charset=utf-8");
        assert!(std::str::from_utf8(&js.bytes).unwrap().contains("__BRAVE_EVENT__"));

        assert!(resolve_chrome_asset("http://chrome-ui.localhost/app/chrome.css").is_some());
        assert!(resolve_chrome_asset("chrome-ui://app/missing.png").is_none());
    }

    #[test]
    fn resolves_newtab_assets_and_injects_initial_state() {
        let stats = ShieldStats {
            total_blocked: 42,
            ads_blocked: 30,
            trackers_blocked: 12,
            https_upgrades: 7,
        };
        let page = resolve_newtab_asset("brave-ntp://newtab/index.html", Some(&stats), true)
            .expect("newtab html");
        assert_eq!(page.mime, "text/html; charset=utf-8");
        let html = std::str::from_utf8(&page.bytes).unwrap();
        assert!(html.contains("window.__NEWTAB_INIT__"));
        assert!(html.contains("\"total_blocked\":42"));
        assert!(html.contains("\"is_private\":true"));

        let css = resolve_newtab_asset("http://brave-ntp.localhost/newtab.css", None, false)
            .expect("newtab.css");
        assert_eq!(css.mime, "text/css; charset=utf-8");

        let js = resolve_newtab_asset("brave-ntp://newtab/newtab.js", None, false)
            .expect("newtab.js");
        assert_eq!(js.mime, "application/javascript; charset=utf-8");
    }

    #[test]
    fn formats_ui_event_script_safely() {
        let script = ui_event_script(&UiEvent::FocusOmnibox).expect("serialize");
        assert!(script.contains("window.__BRAVE_EVENT__"));
        assert!(script.contains("\"focus_omnibox\""));

        let mem_script = ui_event_script(&UiEvent::MemoryUpdated {
            memory: crate::types::MemoryInfo {
                total_working_set_mb: 142.5,
                total_private_mb: 98.0,
                process_count: 5,
                active_tabs: 1,
                suspended_tabs: 2,
                unloaded_tabs: 3,
            },
        })
        .expect("serialize memory");
        assert!(mem_script.contains("\"memory_updated\""));
        assert!(mem_script.contains("\"process_count\":5"));
    }

    #[test]
    fn chrome_html_contains_zero_webview_ntp_and_eco_controls() {
        assert!(CHROME_HTML.contains("id=\"ntp-view\""));
        assert!(CHROME_HTML.contains("id=\"btn-eco-ram\""));
        assert!(CHROME_HTML.contains("id=\"btn-free-ram\""));
        assert!(CHROME_HTML.contains("id=\"sidebar-rail\""));
        assert!(CHROME_HTML.contains("id=\"btn-ntp-engine-switch\""));
        assert!(CHROME_HTML.contains("Search Google or type a URL"));
        assert!(CHROME_CSS.contains("--sidebar-rail-width: 42px"));
        assert!(CHROME_JS.contains("sleep_inactive_tabs"));
        assert!(CHROME_JS.contains("memory_updated"));
        assert_eq!(SIDEBAR_RAIL_WIDTH, 42);
    }

    #[test]
    fn chrome_ui_contains_round9_panels_wallpapers_find_and_menu() {
        assert!(CHROME_HTML.contains("id=\"view-menu\""));
        assert!(CHROME_HTML.contains("id=\"view-downloads\""));
        assert!(CHROME_HTML.contains("id=\"view-extensions\""));
        assert!(CHROME_HTML.contains("id=\"find-bar\""));
        assert!(CHROME_HTML.contains("id=\"wallpaper-grid\""));
        assert!(CHROME_HTML.contains("id=\"wallpaper-custom-bg\""));
        assert!(CHROME_HTML.contains("id=\"btn-load-unpacked\""));
        assert!(CHROME_HTML.contains("id=\"btn-delete-browsing-data\""));
        assert!(CHROME_HTML.contains("id=\"menu-zoom-reset\""));
        assert!(CHROME_CSS.contains("body.sidebar-hidden"));
        assert!(CHROME_CSS.contains("body.wp-sunset"));
        assert!(CHROME_CSS.contains("body.glass-solid"));
        assert!(CHROME_JS.contains("upload_custom_wallpaper"));
        assert!(CHROME_JS.contains("load_unpacked_extension"));
        assert!(CHROME_JS.contains("delete_browsing_data"));
        assert!(CHROME_JS.contains("find_in_page"));
        assert!(CHROME_JS.contains("isSafeWallpaperUrl"));

        let wp_script = ui_event_script(&UiEvent::WallpaperUpdated {
            preset: "custom".to_string(),
            custom_url: Some("/wallpaper?v=1".to_string()),
            dim: 35,
            glass_style: "liquid".to_string(),
        })
        .expect("serialize wallpaper_updated");
        assert!(wp_script.contains("\"wallpaper_updated\""));
        assert!(wp_script.contains("\"/wallpaper?v=1\""));

        let find_script = ui_event_script(&UiEvent::OpenFindBar).expect("serialize open_find_bar");
        assert!(find_script.contains("\"open_find_bar\""));

        let ext_script = ui_event_script(&UiEvent::ExtensionsList {
            extensions: vec![],
            webview_extensions_supported: true,
            error: None,
        })
        .expect("serialize extensions_list");
        assert!(ext_script.contains("\"extensions_list\""));
        assert!(ext_script.contains("\"webview_extensions_supported\":true"));

        let dl_script = ui_event_script(&UiEvent::DownloadsList { downloads: vec![] })
            .expect("serialize downloads_list");
        assert!(dl_script.contains("\"downloads_list\""));
    }

    #[test]
    fn chrome_ui_contains_smooth_transitions_and_loading_bar() {
        assert!(CHROME_HTML.contains("id=\"nav-progress-bar\""));
        assert!(CHROME_CSS.contains(".nav-progress.is-loading"));
        assert!(CHROME_CSS.contains("top: 74px"));
        assert!(CHROME_CSS.contains("@keyframes panelSlideOut"));
        assert!(CHROME_CSS.contains("@keyframes barSlideOut"));
        assert!(CHROME_CSS.contains("@keyframes tabExit"));
        assert!(CHROME_CSS.contains(".ntp-view.is-leaving"));
        assert!(CHROME_CSS.contains("scroll-behavior: smooth"));
        assert!(CHROME_JS.contains("hideAnimated"));
        assert!(CHROME_JS.contains("setNavProgress"));
        assert!(CHROME_JS.contains("removeTabNode"));
        assert_eq!(CHROME_TOP_HEIGHT, 76);
        assert_eq!(SIDE_PANEL_WIDTH, 320);
    }

    #[test]
    fn chrome_ui_contains_omnibox_zoom_pill_and_popover_bar() {
        assert!(CHROME_HTML.contains("id=\"btn-omnibox-zoom\""));
        assert!(CHROME_HTML.contains("id=\"omnibox-zoom-label\""));
        assert!(CHROME_HTML.contains("id=\"zoom-bar\""));
        assert!(CHROME_HTML.contains("id=\"btn-zoom-bar-out\""));
        assert!(CHROME_HTML.contains("id=\"btn-zoom-bar-in\""));
        assert!(CHROME_HTML.contains("id=\"btn-zoom-bar-reset\""));
        assert!(CHROME_HTML.contains("id=\"ntp-shell\""));
        assert!(CHROME_CSS.contains(".omnibox-zoom-pill"));
        assert!(CHROME_CSS.contains(".zoom-bar"));
        assert!(CHROME_CSS.contains("body.top-strip-bar-open .ntp-view"));
        assert!(CHROME_JS.contains("openZoomBar"));
        assert!(CHROME_JS.contains("closeZoomBar"));
        assert!(CHROME_JS.contains("els.ntpShell.style.zoom"));

        let zoom_script = ui_event_script(&UiEvent::ZoomChanged { zoom_percent: 180 })
            .expect("serialize zoom_changed");
        assert!(zoom_script.contains("\"zoom_changed\""));
        assert!(zoom_script.contains("\"zoom_percent\":180"));
    }
}
