use serde::{Deserialize, Serialize};

/// Shared layout constants so Chrome UI and native WebView2 child bounds never overlap.
pub const CHROME_TOP_HEIGHT: u32 = 76;
pub const SIDE_PANEL_WIDTH: u32 = 320;
pub const SIDEBAR_RAIL_WIDTH: u32 = 42;
pub const NEWTAB_URL: &str = "brave://newtab";
pub const CHROME_UI_ORIGIN: &str = "chrome-ui://app/index.html";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TabSleepState {
    #[default]
    Active,
    Suspended,
    Unloaded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSummary {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub favicon: Option<String>,
    pub is_active: bool,
    pub is_loading: bool,
    pub is_audible: bool,
    pub is_pinned: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub sleep_state: TabSleepState,
    pub shields_blocked: u64,
    pub shields_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub folder: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub visit_count: i64,
    pub last_visited_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutocompleteSource {
    Bookmark,
    History,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutocompleteSuggestion {
    pub title: String,
    pub url: String,
    pub source: AutocompleteSource,
    pub score: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", content = "url_template", rename_all = "snake_case")]
pub enum SearchEngine {
    Brave,
    DuckDuckGo,
    #[default]
    Google,
    Custom(String),
}

impl SearchEngine {
    pub fn display_name(&self) -> &str {
        match self {
            SearchEngine::Brave => "Brave Search",
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Google => "Google",
            SearchEngine::Custom(_) => "Custom",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub search_engine: SearchEngine,
    pub https_upgrade_enabled: bool,
    pub shields_enabled_default: bool,
    pub memory_saver_enabled: bool,
    pub suspend_after_secs: u64,
    pub unload_after_secs: u64,
    #[serde(alias = "max_live_tabs")]
    pub max_loaded_tabs: usize,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            search_engine: SearchEngine::Google,
            https_upgrade_enabled: true,
            shields_enabled_default: true,
            memory_saver_enabled: true,
            suspend_after_secs: 60,
            unload_after_secs: 300,
            max_loaded_tabs: 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total_working_set_mb: f32,
    pub total_private_mb: f32,
    pub process_count: u32,
    pub active_tabs: u32,
    pub suspended_tabs: u32,
    pub unloaded_tabs: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShieldStats {
    pub total_blocked: u64,
    pub ads_blocked: u64,
    pub trackers_blocked: u64,
    pub https_upgrades: u64,
}

impl ShieldStats {
    /// Conservative Brave-style estimate: ~40 KB saved per blocked ad/tracker request.
    pub fn estimated_bandwidth_saved_bytes(&self) -> u64 {
        self.total_blocked.saturating_mul(40 * 1024)
    }

    /// Conservative Brave-style estimate: ~50 ms saved per blocked ad/tracker request.
    pub fn estimated_time_saved_ms(&self) -> u64 {
        self.total_blocked.saturating_mul(50)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidePanelKind {
    #[default]
    None,
    Shields,
    Bookmarks,
    History,
    Settings,
}

/// Commands sent from Chrome UI / New Tab Page to Rust via `window.ipc.postMessage(JSON.stringify(cmd))`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    // Window controls
    StartWindowDrag,
    MinimizeWindow,
    ToggleMaximizeWindow,
    CloseWindow,
    NewWindow,
    NewPrivateWindow,

    // Tab management
    NewTab {
        #[serde(default)]
        url: Option<String>,
    },
    CloseTab {
        tab_id: TabId,
    },
    SelectTab {
        tab_id: TabId,
    },
    TogglePinTab {
        tab_id: TabId,
    },

    // Navigation
    Navigate {
        input: String,
    },
    GoBack,
    GoForward,
    Reload,
    StopLoading,

    // Omnibox & layout
    AutocompleteQuery {
        query: String,
    },
    AutocompleteExpanded {
        height_px: u32,
    },
    ToggleSidePanel {
        panel: SidePanelKind,
    },

    // Brave Shields
    ToggleSiteShields {
        domain: String,
        enabled: bool,
    },

    // Bookmarks
    AddBookmark {
        title: String,
        url: String,
        #[serde(default)]
        folder: Option<String>,
    },
    RemoveBookmark {
        id: i64,
    },
    ToggleCurrentBookmark,
    ListBookmarks,

    // History
    ListHistory {
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        limit: Option<usize>,
    },
    ClearHistory,

    // Settings & Memory Saver
    UpdateSettings {
        settings: AppSettings,
    },
    SleepInactiveTabs,

    // Bootstrap / handshake
    UiReady,
    NtpReady,
}

/// Events pushed from Rust to Chrome UI / New Tab Page via `window.__BRAVE_EVENT__(event)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum UiEvent {
    InitState {
        window_id: WindowId,
        is_private: bool,
        is_maximized: bool,
        tabs: Vec<TabSummary>,
        active_tab_id: Option<TabId>,
        side_panel: SidePanelKind,
        stats: ShieldStats,
        settings: AppSettings,
        is_portable: bool,
        data_dir: String,
        is_current_bookmarked: bool,
    },
    TabsUpdated {
        tabs: Vec<TabSummary>,
        active_tab_id: Option<TabId>,
        is_current_bookmarked: bool,
    },
    TabUpdated {
        tab: TabSummary,
    },
    ShieldsUpdated {
        tab_id: TabId,
        domain: String,
        site_enabled: bool,
        tab_blocked: u64,
        stats: ShieldStats,
    },
    StatsUpdated {
        stats: ShieldStats,
    },
    AutocompleteResults {
        query: String,
        suggestions: Vec<AutocompleteSuggestion>,
    },
    BookmarksList {
        bookmarks: Vec<Bookmark>,
        is_current_bookmarked: bool,
    },
    HistoryList {
        entries: Vec<HistoryEntry>,
    },
    SidePanelChanged {
        panel: SidePanelKind,
    },
    SettingsUpdated {
        settings: AppSettings,
    },
    WindowStateChanged {
        is_maximized: bool,
    },
    MemoryUpdated {
        memory: MemoryInfo,
    },
    FocusOmnibox,
}
