(() => {
  'use strict';

  const NEWTAB_URL = 'brave://newtab';
  const NTP_STORAGE_KEY = 'brave_rust_ntp_shortcuts_v2';

  const DEFAULT_SHORTCUTS = [
    { name: 'Google', url: 'https://www.google.com', icon: 'google' },
    { name: 'YouTube', url: 'https://www.youtube.com', icon: 'youtube' },
    { name: 'GitHub', url: 'https://github.com', icon: 'github' },
    { name: 'Brave Search', url: 'https://search.brave.com', icon: 'brave' },
    { name: 'Wikipedia', url: 'https://www.wikipedia.org', icon: 'wikipedia' },
    { name: 'Rust Docs', url: 'https://doc.rust-lang.org', icon: 'rust' },
  ];

  const ENGINE_CYCLE = ['google', 'brave', 'duck_duck_go'];

  const WALLPAPER_PRESETS = ['aurora', 'sunset', 'midnight', 'emerald', 'sakura', 'minimal', 'custom'];
  const GLASS_STYLES = ['liquid', 'subtle', 'solid'];
  const MAX_WALLPAPER_UPLOAD_BYTES = 8 * 1024 * 1024;

  const state = {
    windowId: null,
    isPrivate: false,
    isMaximized: false,
    isFullscreen: false,
    isPortable: false,
    dataDir: '',
    tabs: [],
    activeTabId: null,
    isCurrentBookmarked: false,
    sidePanel: 'none',
    settingsTab: 'appearance',
    customWallpaperUrl: null,
    stats: {
      total_blocked: 0,
      ads_blocked: 0,
      trackers_blocked: 0,
      https_upgrades: 0,
    },
    memory: null,
    settings: {
      search_engine: { kind: 'google' },
      https_upgrade_enabled: true,
      shields_enabled_default: true,
      memory_saver_enabled: true,
      suspend_after_secs: 60,
      unload_after_secs: 300,
      max_loaded_tabs: 4,
      wallpaper_preset: 'aurora',
      custom_wallpaper_file: null,
      wallpaper_dim: 30,
      sidebar_visible: true,
      glass_style: 'liquid',
      zoom_percent: 100,
      enabled_builtin_extensions: ['cookie-blocker'],
    },
    bookmarks: [],
    history: [],
    downloads: [],
    extensions: [],
    webviewExtensionsSupported: false,
    extensionsError: null,
    ntpShortcuts: [],
    ntpVisible: false,
    findBarOpen: false,
    zoomBarOpen: false,
    autocomplete: {
      query: '',
      suggestions: [],
      selectedIndex: -1,
      open: false,
      lastHeightPx: 0,
    },
    clearHistoryArmed: false,
    deleteDataArmed: false,
  };

  // DOM node cache for zero-rebuild tab diffing
  const tabNodes = new Map();
  let lastFormattedUrl = null;
  let lastIsMaximized = null;
  let lastMemCounts = '';
  let lastActiveTabBlocked = null;
  let lastActiveTabIdForBadge = null;
  let lastBookmarkedState = null;
  let lastRenderedPanel = 'none';
  let hasInitialTabsRendered = false;

  let acDebounceTimer = null;
  let historyDebounceTimer = null;
  let clearConfirmTimer = null;
  let deleteDataTimer = null;
  let freeRamFeedbackTimer = null;
  let ntpClockTimer = null;
  let wpStatusTimer = null;
  let browsingDataStatusTimer = null;
  let zoomBarStepPending = false;

  const $ = (id) => document.getElementById(id);

  const els = {
    wallpaperCustomBg: $('wallpaper-custom-bg'),
    navProgress: $('nav-progress-bar'),
    privatePill: $('private-pill'),
    tabStrip: $('tab-strip'),
    btnNewTab: $('btn-new-tab'),
    btnWinMin: $('btn-win-min'),
    btnWinMax: $('btn-win-max'),
    iconWinMax: $('icon-win-max'),
    btnWinClose: $('btn-win-close'),
    btnBack: $('btn-back'),
    btnForward: $('btn-forward'),
    btnReload: $('btn-reload'),
    iconReload: $('icon-reload'),
    iconStop: $('icon-stop'),
    omniboxSecurity: $('omnibox-security'),
    iconSecHttps: $('icon-sec-https'),
    iconSecHttp: $('icon-sec-http'),
    iconSecSearch: $('icon-sec-search'),
    omniboxDisplay: $('omnibox-display'),
    omnibox: $('omnibox'),
    btnOmniboxZoom: $('btn-omnibox-zoom'),
    omniboxZoomPlusV: $('omnibox-zoom-plus-v'),
    omniboxZoomLabel: $('omnibox-zoom-label'),
    btnBookmarkStar: $('btn-bookmark-star'),
    btnShields: $('btn-shields'),
    shieldsBadge: $('shields-badge'),
    btnEcoRam: $('btn-eco-ram'),
    btnPrivateWin: $('btn-private-win'),
    panelToggles: Array.from(document.querySelectorAll('.panel-toggle')),
    railPanelToggles: Array.from(document.querySelectorAll('.rail-panel-toggle')),
    railBtnEco: $('rail-btn-eco'),
    railBtnNewTab: $('rail-btn-newtab'),
    railShortcuts: Array.from(document.querySelectorAll('.rail-shortcut')),
    autocompleteStrip: $('autocomplete-strip'),
    autocompleteList: $('autocomplete-list'),
    // Find-in-page bar
    findBar: $('find-bar'),
    findInput: $('find-input'),
    btnFindPrev: $('btn-find-prev'),
    btnFindNext: $('btn-find-next'),
    btnFindClose: $('btn-find-close'),
    // Zoom popover bar
    zoomBar: $('zoom-bar'),
    zoomBarPlusV: $('zoom-bar-plus-v'),
    zoomBarVal: $('zoom-bar-val'),
    btnZoomBarOut: $('btn-zoom-bar-out'),
    btnZoomBarIn: $('btn-zoom-bar-in'),
    btnZoomBarReset: $('btn-zoom-bar-reset'),
    btnZoomBarClose: $('btn-zoom-bar-close'),
    // Integrated Zero-WebView NTP
    ntpView: $('ntp-view'),
    ntpShell: $('ntp-shell'),
    ntpBlocked: $('ntp-blocked'),
    ntpBandwidth: $('ntp-bandwidth'),
    ntpTimeSaved: $('ntp-time-saved'),
    ntpClock: $('ntp-clock'),
    ntpPrivateBanner: $('ntp-private-banner'),
    ntpSearchForm: $('ntp-search-form'),
    btnNtpEngineSwitch: $('btn-ntp-engine-switch'),
    ntpEngineIcon: $('ntp-engine-icon'),
    ntpSearchInput: $('ntp-search-input'),
    ntpShortcutsGrid: $('ntp-shortcuts-grid'),
    btnNtpCustomize: $('btn-ntp-customize'),
    ntpShortcutModal: $('ntp-shortcut-modal'),
    ntpShortcutForm: $('ntp-shortcut-form'),
    ntpScName: $('ntp-sc-name'),
    ntpScUrl: $('ntp-sc-url'),
    ntpScCancel: $('ntp-sc-cancel'),
    // Side panel & views
    sidePanel: $('side-panel'),
    panelIcon: $('panel-icon'),
    panelTitle: $('panel-title'),
    btnPanelClose: $('btn-panel-close'),
    viewMenu: $('view-menu'),
    viewShields: $('view-shields'),
    viewBookmarks: $('view-bookmarks'),
    viewHistory: $('view-history'),
    viewDownloads: $('view-downloads'),
    viewExtensions: $('view-extensions'),
    viewSettings: $('view-settings'),
    // Brave Menu controls
    menuNewTab: $('menu-new-tab'),
    menuNewWindow: $('menu-new-window'),
    menuNewPrivate: $('menu-new-private'),
    menuSidebarOn: $('menu-sidebar-on'),
    menuSidebarOff: $('menu-sidebar-off'),
    menuHistory: $('menu-history'),
    menuBookmarks: $('menu-bookmarks'),
    menuDownloads: $('menu-downloads'),
    menuExtensions: $('menu-extensions'),
    menuDeleteData: $('menu-delete-data'),
    menuZoomOut: $('menu-zoom-out'),
    menuZoomReset: $('menu-zoom-reset'),
    menuZoomIn: $('menu-zoom-in'),
    menuFullscreen: $('menu-fullscreen'),
    menuPrint: $('menu-print'),
    menuFind: $('menu-find'),
    menuDevtools: $('menu-devtools'),
    menuSettings: $('menu-settings'),
    menuExit: $('menu-exit'),
    // Shields
    shieldsHeroCard: $('shields-hero-card'),
    shieldsDomain: $('shields-domain'),
    btnShieldsToggle: $('btn-shields-toggle'),
    shieldsStatusText: $('shields-status-text'),
    shieldsTabCount: $('shields-tab-count'),
    shieldsFilterPill: $('shields-filter-pill'),
    shieldsHttpsPill: $('shields-https-pill'),
    statTotalBlocked: $('stat-total-blocked'),
    statBandwidthSaved: $('stat-bandwidth-saved'),
    statHttpsUpgrades: $('stat-https-upgrades'),
    statAdsBlocked: $('stat-ads-blocked'),
    statTrackersBlocked: $('stat-trackers-blocked'),
    // Bookmarks & History
    bookmarkAddTitle: $('bookmark-add-title'),
    btnBookmarkAdd: $('btn-bookmark-add'),
    bookmarkFilter: $('bookmark-filter'),
    bookmarksList: $('bookmarks-list'),
    bookmarksEmpty: $('bookmarks-empty'),
    historyPrivateBanner: $('history-private-banner'),
    historyFilter: $('history-filter'),
    btnHistoryClear: $('btn-history-clear'),
    historyList: $('history-list'),
    historyEmpty: $('history-empty'),
    // Downloads
    downloadsList: $('downloads-list'),
    downloadsEmpty: $('downloads-empty'),
    // Extensions
    extMv3Badge: $('ext-mv3-badge'),
    btnLoadUnpacked: $('btn-load-unpacked'),
    extErrorBanner: $('ext-error-banner'),
    extUnpackedHeading: $('ext-unpacked-heading'),
    extUnpackedList: $('ext-unpacked-list'),
    extBuiltinList: $('ext-builtin-list'),
    // Categorized Settings
    settingsTabBtns: Array.from(document.querySelectorAll('.settings-tab-btn')),
    stabAppearance: $('stab-appearance'),
    stabSearch: $('stab-search'),
    stabPrivacy: $('stab-privacy'),
    stabMemory: $('stab-memory'),
    wpSwatches: Array.from(document.querySelectorAll('.wp-swatch')),
    wpFileInput: $('wp-file-input'),
    btnWpUpload: $('btn-wp-upload'),
    btnWpReset: $('btn-wp-reset'),
    wpStatusMsg: $('wp-status-msg'),
    settingWpDim: $('setting-wp-dim'),
    settingWpDimVal: $('setting-wp-dim-val'),
    glassStyleBtns: Array.from(document.querySelectorAll('.glass-style-btn')),
    settingSidebarToggle: $('setting-sidebar-toggle'),
    settingSearchEngine: $('setting-search-engine'),
    customSearchWrap: $('custom-search-wrap'),
    settingCustomSearch: $('setting-custom-search'),
    btnSaveCustomSearch: $('btn-save-custom-search'),
    settingShieldsDefault: $('setting-shields-default'),
    settingHttpsUpgrade: $('setting-https-upgrade'),
    chkClearHistory: $('chk-clear-history'),
    chkClearCache: $('chk-clear-cache'),
    chkClearCookies: $('chk-clear-cookies'),
    btnDeleteBrowsingData: $('btn-delete-browsing-data'),
    browsingDataStatus: $('browsing-data-status'),
    settingMemorySaver: $('setting-memory-saver'),
    settingMemoryDesc: $('setting-memory-desc'),
    memWorkingSet: $('mem-working-set'),
    memPrivateMb: $('mem-private-mb'),
    memProcCount: $('mem-proc-count'),
    memActiveCount: $('mem-active-count'),
    memSuspendedCount: $('mem-suspended-count'),
    memUnloadedCount: $('mem-unloaded-count'),
    btnFreeRam: $('btn-free-ram'),
    btnFreeRamLabel: $('btn-free-ram-label'),
    settingModeBadge: $('setting-mode-badge'),
    settingDataDir: $('setting-data-dir'),
  };

  function setTextIfChanged(el, value) {
    const str = String(value);
    if (el && el.textContent !== str) {
      el.textContent = str;
    }
  }

  function setHidden(el, hide) {
    if (el) {
      el.toggleAttribute('hidden', Boolean(hide));
    }
  }

  function triggerAnimClass(el, className) {
    if (!el) return;
    el.classList.remove(className);
    void el.offsetWidth;
    el.classList.add(className);
    el.addEventListener(
      'animationend',
      () => {
        el.classList.remove(className);
      },
      { once: true }
    );
  }

  /* ==================== SMOOTH SHOW / HIDE + NAV PROGRESS ==================== */

  const reduceMotionQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
  const closingTimers = new WeakMap();
  let navActive = false;
  let navGraceUntil = 0;
  let navTimer = null;

  // Cancel a pending exit animation and show the element (fast re-open never glitches).
  function showAnimated(el) {
    const t = closingTimers.get(el);
    if (t) {
      clearTimeout(t);
      closingTimers.delete(el);
    }
    el.classList.remove('is-closing');
    el.hidden = false;
  }

  // Play the CSS exit animation (.is-closing), then set [hidden]. One-shot timer, no idle cost.
  function hideAnimated(el, ms, done) {
    if (el.hidden || closingTimers.has(el)) return;
    el.classList.add('is-closing');
    closingTimers.set(
      el,
      setTimeout(
        () => {
          closingTimers.delete(el);
          el.classList.remove('is-closing');
          el.hidden = true;
          if (done) done();
        },
        reduceMotionQuery.matches ? 0 : ms
      )
    );
  }

  function hideNow(el) {
    const t = closingTimers.get(el);
    if (t) {
      clearTimeout(t);
      closingTimers.delete(el);
    }
    el.classList.remove('is-closing');
    el.hidden = true;
  }

  // Orange loading bar: CSS transitions only, so nothing runs while idle.
  function setNavProgress(loading) {
    const bar = els.navProgress;
    if (!bar || loading === navActive) return;
    clearTimeout(navTimer);
    navActive = loading;
    if (loading) {
      bar.className = 'nav-progress is-reset';
      void bar.offsetWidth;
      bar.className = 'nav-progress is-loading';
    } else {
      bar.className = 'nav-progress is-done';
      els.ntpView.classList.remove('is-leaving');
      navTimer = setTimeout(() => {
        bar.className = 'nav-progress';
      }, 460);
    }
  }

  // Every user-initiated navigation: start the bar now and dim the NTP while the page loads.
  function sendNavigate(input) {
    sendIpc({ cmd: 'navigate', input });
    setNavProgress(true);
    if (state.ntpVisible) els.ntpView.classList.add('is-leaving');
    navGraceUntil = performance.now() + 1200;
    setTimeout(() => {
      const tab = getActiveTab();
      if (!(tab && tab.is_loading)) setNavProgress(false);
    }, 1250);
  }

  function sendIpc(cmd) {
    try {
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage(JSON.stringify(cmd));
      }
    } catch (err) {
      console.error('IPC postMessage failed:', err);
    }
  }

  function getActiveTab() {
    if (state.activeTabId != null) {
      const found = state.tabs.find((t) => t.id === state.activeTabId);
      if (found) return found;
    }
    return state.tabs.find((t) => t.is_active) || state.tabs[0] || null;
  }

  function isNewTabUrl(url) {
    return !url || url === NEWTAB_URL || url.startsWith('brave-ntp://');
  }

  function extractDomain(url) {
    if (!url || url.startsWith('brave://') || url.startsWith('brave-ntp://')) {
      return '';
    }
    try {
      return new URL(url).hostname || '';
    } catch (_) {
      return '';
    }
  }

  function formatNumber(n) {
    const val = Number(n) || 0;
    if (val >= 1_000_000) return `${(val / 1_000_000).toFixed(1)}M`;
    if (val >= 10_000) return `${(val / 1_000).toFixed(1)}K`;
    return val.toLocaleString();
  }

  function formatBandwidth(totalBlocked) {
    const bytes = (Number(totalBlocked) || 0) * 40 * 1024;
    if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
    if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
    return `${bytes} B`;
  }

  function formatTimeSaved(totalBlocked) {
    const ms = (Number(totalBlocked) || 0) * 50;
    const secs = Math.floor(ms / 1000);
    if (secs >= 3600) {
      const hrs = Math.floor(secs / 3600);
      const mins = Math.floor((secs % 3600) / 60);
      return `${hrs}h ${mins}m`;
    }
    if (secs >= 60) {
      const mins = Math.floor(secs / 60);
      const rem = secs % 60;
      return rem > 0 ? `${mins}m ${rem}s` : `${mins} min`;
    }
    return `${secs} sec`;
  }

  function formatMb(mb) {
    const val = Number(mb);
    if (!Number.isFinite(val) || val <= 0) return '0 MB';
    if (val >= 1024) return `${(val / 1024).toFixed(2)} GB`;
    return `${Math.round(val)} MB`;
  }

  function formatRelativeTime(unixSecs) {
    if (!unixSecs) return '';
    const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSecs);
    if (diff < 60) return 'just now';
    if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
    if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
    const days = Math.floor(diff / 86400);
    if (days < 7) return `${days}d ago`;
    return new Date(unixSecs * 1000).toLocaleDateString();
  }

  function createSvg(svgHtml) {
    const template = document.createElement('template');
    template.innerHTML = svgHtml.trim();
    return template.content.firstChild;
  }

  const SVGS = {
    globe: '<svg class="icon icon-14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><line x1="3" y1="12" x2="21" y2="12"/><path d="M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg>',
    lion: '<svg class="icon icon-15" viewBox="0 0 256 300"><use href="#brave-lion-symbol"/></svg>',
    moon: '<svg class="icon icon-12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
    audioWave: '<svg class="icon icon-12" viewBox="0 0 16 16" fill="currentColor"><rect x="2" y="6" width="2" height="5" rx="1"/><rect x="6" y="3" width="2" height="10" rx="1"/><rect x="10" y="5" width="2" height="6" rx="1"/><rect x="14" y="7" width="1.6" height="3" rx="0.8"/></svg>',
    close: '<svg class="icon icon-12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><line x1="6" y1="6" x2="18" y2="18"/><line x1="18" y1="6" x2="6" y2="18"/></svg>',
    bookmarkIcon: '<svg class="icon icon-13" viewBox="0 0 24 24" fill="currentColor"><path d="M19 21l-7-4.6L5 21V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z"/></svg>',
    clock: '<svg class="icon icon-13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><polyline points="12 7 12 12 15 14"/></svg>',
    bookmarkPanel: '<svg class="icon icon-15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z"/></svg>',
    historyPanel: '<svg class="icon icon-15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><polyline points="3 3 3 8 8 8"/><polyline points="12 7 12 12 15.5 14"/></svg>',
    downloadsPanel: '<svg class="icon icon-15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>',
    extensionsPanel: '<svg class="icon icon-15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14.7 6.3a2.2 2.2 0 1 0-4.4 0H6.5A1.5 1.5 0 0 0 5 7.8v3.5a2.2 2.2 0 1 1 0 4.4v2.8A1.5 1.5 0 0 0 6.5 20h3.8a2.2 2.2 0 1 0 4.4 0h3.8a1.5 1.5 0 0 0 1.5-1.5v-3.8a2.2 2.2 0 1 0 0-4.4V7.8a1.5 1.5 0 0 0-1.5-1.5h-3.8z"/></svg>',
    menuPanel: '<svg class="icon icon-15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><line x1="4" y1="7" x2="20" y2="7"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="17" x2="20" y2="17"/></svg>',
    settingsPanel: '<svg class="icon icon-15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.08a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>',
  };

  // Real crisp brand SVG icons for NTP Top Sites (zero 2-letter colored boxes)
  const BRAND_ICONS = {
    google: '<svg class="ntp-tile-icon" viewBox="0 0 24 24" aria-hidden="true"><use href="#google-g-symbol"/></svg>',
    brave: '<svg class="ntp-tile-icon ntp-tile-icon-lion" viewBox="0 0 256 300" aria-hidden="true"><use href="#brave-lion-symbol"/></svg>',
    github: '<svg class="ntp-tile-icon" viewBox="0 0 24 24" fill="#f0f6fc" aria-hidden="true"><path d="M12 1.8A10.2 10.2 0 0 0 8.77 21.7c.51.09.7-.22.7-.49v-1.73c-2.84.62-3.44-1.37-3.44-1.37-.46-1.18-1.13-1.49-1.13-1.49-.93-.63.07-.62.07-.62 1.03.07 1.57 1.05 1.57 1.05.91 1.56 2.39 1.11 2.97.85.09-.66.36-1.11.65-1.37-2.27-.26-4.65-1.13-4.65-5.04 0-1.11.4-2.02 1.05-2.73-.11-.26-.46-1.3.1-2.7 0 0 .86-.27 2.81 1.05a9.7 9.7 0 0 1 5.12 0c1.95-1.32 2.81-1.05 2.81-1.05.56 1.4.21 2.44.1 2.7.65.71 1.05 1.62 1.05 2.73 0 3.92-2.39 4.78-4.66 5.03.37.32.7.94.7 1.9v2.82c0 .27.19.59.71.49A10.2 10.2 0 0 0 12 1.8z"/></svg>',
    wikipedia: '<span class="ntp-tile-wiki" aria-hidden="true">W</span>',
    youtube: '<svg class="ntp-tile-icon" viewBox="0 0 28 20" aria-hidden="true"><rect width="28" height="20" rx="5.5" fill="#FF0000"/><polygon points="11.2,5.6 19.2,10 11.2,14.4" fill="#FFFFFF"/></svg>',
    rust: '<svg class="ntp-tile-icon" viewBox="0 0 24 24" fill="none" stroke="#f97316" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="7.5"/><circle cx="12" cy="12" r="2.8" fill="#f97316" stroke="none"/><path d="M12 1.8v2.4M12 19.8v2.4M1.8 12h2.4M19.8 12h2.4M4.8 4.8l1.7 1.7M17.5 17.5l1.7 1.7M19.2 4.8l-1.7 1.7M6.5 17.5l-1.7 1.7"/></svg>',
    mdn: '<svg class="ntp-tile-icon" viewBox="0 0 24 24" fill="none" stroke="#60a5fa" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 5.5A2.5 2.5 0 0 1 4.5 3H11a2 2 0 0 1 2 2v15.5a1.5 1.5 0 0 0-1.5-1.5H4.5A2.5 2.5 0 0 0 2 21V5.5z"/><path d="M22 5.5A2.5 2.5 0 0 0 19.5 3H13a2 2 0 0 0-2 2v15.5a1.5 1.5 0 0 1 1.5-1.5h7a2.5 2.5 0 0 1 2.5 2V5.5z"/></svg>',
    default: '<svg class="ntp-tile-icon" viewBox="0 0 24 24" fill="none" stroke="#a1a4b3" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><line x1="3" y1="12" x2="21" y2="12"/><path d="M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg>',
  };

  const ENGINE_SVGS = {
    google: '<svg class="icon icon-18" viewBox="0 0 24 24"><use href="#google-g-symbol"/></svg>',
    brave: '<svg class="icon" style="width:16px;height:19px" viewBox="0 0 256 300"><use href="#brave-lion-symbol"/></svg>',
    duck_duck_go: '<svg class="icon icon-18" viewBox="0 0 24 24"><use href="#ddg-symbol"/></svg>',
    custom: '<svg class="icon icon-16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><circle cx="11" cy="11" r="7"/><line x1="20" y1="20" x2="16.2" y2="16.2"/></svg>',
  };

  function getSearchEngineMeta() {
    const kind = state.settings.search_engine ? state.settings.search_engine.kind : 'google';
    if (kind === 'brave') {
      return { kind: 'brave', label: 'Brave', placeholder: 'Search Brave or type a URL' };
    }
    if (kind === 'duck_duck_go') {
      return { kind: 'duck_duck_go', label: 'DuckDuckGo', placeholder: 'Search DuckDuckGo or type a URL' };
    }
    if (kind === 'custom') {
      return { kind: 'custom', label: 'Custom', placeholder: 'Search the web or type a URL' };
    }
    return { kind: 'google', label: 'Google', placeholder: 'Search Google or type a URL' };
  }

  function renderSearchEngineUi() {
    const meta = getSearchEngineMeta();
    if (els.omnibox.placeholder !== meta.placeholder) {
      els.omnibox.placeholder = meta.placeholder;
    }
    if (els.ntpSearchInput && els.ntpSearchInput.placeholder !== meta.placeholder) {
      els.ntpSearchInput.placeholder = meta.placeholder;
    }
    if (els.ntpEngineIcon) {
      const svg = ENGINE_SVGS[meta.kind] || ENGINE_SVGS.google;
      if (els.ntpEngineIcon.dataset.engine !== meta.kind) {
        els.ntpEngineIcon.dataset.engine = meta.kind;
        els.ntpEngineIcon.replaceChildren(createSvg(svg));
      }
    }
    if (els.btnNtpEngineSwitch) {
      els.btnNtpEngineSwitch.title = `Search engine: ${meta.label} (click to switch Google → Brave → DuckDuckGo)`;
    }
  }

  function detectShortcutIcon(sc) {
    if (sc.icon && BRAND_ICONS[sc.icon]) return sc.icon;
    const u = (sc.url || '').toLowerCase();
    if (u.includes('google.com')) return 'google';
    if (u.includes('brave.com')) return 'brave';
    if (u.includes('github.com')) return 'github';
    if (u.includes('wikipedia.org')) return 'wikipedia';
    if (u.includes('youtube.com') || u.includes('youtu.be')) return 'youtube';
    if (u.includes('rust-lang.org') || u.includes('docs.rs')) return 'rust';
    if (u.includes('mozilla.org')) return 'mdn';
    return 'default';
  }

  /* ==================== INTEGRATED ZERO-WEBVIEW NTP ==================== */

  function isSafeHttpUrl(url) {
    if (!url || typeof url !== 'string') return false;
    try {
      const parsed = new URL(url.trim());
      return parsed.protocol === 'https:' || parsed.protocol === 'http:';
    } catch (_) {
      return false;
    }
  }

  function sanitizeShortcuts(list) {
    if (!Array.isArray(list)) return [];
    const cleaned = [];
    for (const item of list) {
      if (!item || typeof item !== 'object') continue;
      const name = typeof item.name === 'string' ? item.name.trim().slice(0, 32) : '';
      const url = typeof item.url === 'string' ? item.url.trim() : '';
      if (!name || !isSafeHttpUrl(url)) continue;
      const entry = { name, url };
      if (typeof item.icon === 'string' && BRAND_ICONS[item.icon]) {
        entry.icon = item.icon;
      }
      cleaned.push(entry);
      if (cleaned.length >= 12) break;
    }
    return cleaned;
  }

  function loadNtpShortcuts() {
    if (state.isPrivate) {
      state.ntpShortcuts = DEFAULT_SHORTCUTS.slice();
      return;
    }
    try {
      const raw = localStorage.getItem(NTP_STORAGE_KEY);
      if (raw) {
        const cleaned = sanitizeShortcuts(JSON.parse(raw));
        if (cleaned.length) {
          state.ntpShortcuts = cleaned;
          return;
        }
      }
    } catch (_) {
      // Ignore storage restrictions
    }
    state.ntpShortcuts = DEFAULT_SHORTCUTS.slice();
  }

  function saveNtpShortcuts() {
    if (state.isPrivate) return;
    try {
      localStorage.setItem(NTP_STORAGE_KEY, JSON.stringify(state.ntpShortcuts));
    } catch (_) {
      // Ignore storage restrictions
    }
  }

  function renderNtpClock() {
    if (!state.ntpVisible) return;
    const now = new Date();
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    setTextIfChanged(els.ntpClock, `${hh}:${mm}`);
  }

  function renderNtpStats() {
    const total = Number(state.stats.total_blocked) || 0;
    setTextIfChanged(els.ntpBlocked, formatNumber(total));
    setTextIfChanged(els.ntpBandwidth, formatBandwidth(total));
    setTextIfChanged(els.ntpTimeSaved, formatTimeSaved(total));
  }

  function renderNtpShortcuts() {
    const frag = document.createDocumentFragment();

    state.ntpShortcuts.forEach((sc, idx) => {
      const tile = document.createElement('a');
      tile.className = 'ntp-tile';
      tile.href = sc.url;
      tile.title = sc.url;

      const box = document.createElement('div');
      box.className = 'ntp-tile-box glass-sheen';
      const iconKey = detectShortcutIcon(sc);
      box.appendChild(createSvg(BRAND_ICONS[iconKey] || BRAND_ICONS.default));

      const label = document.createElement('span');
      label.className = 'ntp-tile-name';
      label.textContent = sc.name;

      tile.append(box, label);

      if (!state.isPrivate) {
        const rm = document.createElement('button');
        rm.type = 'button';
        rm.className = 'ntp-tile-remove';
        rm.title = 'Remove shortcut';
        rm.setAttribute('aria-label', `Remove ${sc.name}`);
        rm.textContent = '×';
        rm.addEventListener('click', (e) => {
          e.preventDefault();
          e.stopPropagation();
          state.ntpShortcuts.splice(idx, 1);
          saveNtpShortcuts();
          renderNtpShortcuts();
        });
        tile.appendChild(rm);
      }

      tile.addEventListener('click', (e) => {
        e.preventDefault();
        if (isSafeHttpUrl(sc.url)) {
          sendNavigate(sc.url);
        }
      });

      frag.appendChild(tile);
    });

    if (!state.isPrivate && state.ntpShortcuts.length < 12) {
      const addTile = document.createElement('button');
      addTile.type = 'button';
      addTile.className = 'ntp-tile ntp-tile-add';
      addTile.setAttribute('aria-label', 'Add top site');

      const box = document.createElement('div');
      box.className = 'ntp-tile-box glass-sheen';
      box.textContent = '+';

      const label = document.createElement('span');
      label.className = 'ntp-tile-name';
      label.textContent = 'Add site';

      addTile.append(box, label);
      addTile.addEventListener('click', openNtpModal);
      frag.appendChild(addTile);
    }

    els.ntpShortcutsGrid.replaceChildren(frag);
  }

  function openNtpModal() {
    els.ntpScName.value = '';
    els.ntpScUrl.value = '';
    els.ntpShortcutModal.hidden = false;
    els.ntpScName.focus();
  }

  function closeNtpModal() {
    els.ntpShortcutModal.hidden = true;
  }

  const SAFE_FAVICON_DATA_RE = /^data:image\/(png|jpeg|jpg|gif|webp|x-icon|vnd\.microsoft\.icon)(;charset=[a-z0-9-]+)?(;base64)?,/i;

  function isValidFaviconUrl(url) {
    if (!url || typeof url !== 'string') return false;
    const trimmed = url.trim();
    if (SAFE_FAVICON_DATA_RE.test(trimmed)) return true;
    return isSafeHttpUrl(trimmed);
  }

  function syncNtpVisibility() {
    const tab = getActiveTab();
    const shouldShow = !tab || isNewTabUrl(tab.url);

    document.body.classList.toggle('ntp-active', shouldShow);
    if (shouldShow !== state.ntpVisible) {
      state.ntpVisible = shouldShow;
      els.ntpView.hidden = !shouldShow;
      els.ntpView.classList.remove('is-leaving');

      if (shouldShow) {
        triggerAnimClass(els.ntpView, 'ntp-reveal');
        renderNtpStats();
        renderNtpClock();
        if (!ntpClockTimer) {
          ntpClockTimer = setInterval(renderNtpClock, 15_000);
        }
      } else if (ntpClockTimer) {
        clearInterval(ntpClockTimer);
        ntpClockTimer = null;
      }
    }
  }

  /* ==================== MEMORY / ECO METER ==================== */

  function renderMemoryInfo() {
    const m = state.memory;
    if (!m) return;

    const ws = formatMb(m.total_working_set_mb);
    const priv = formatMb(m.total_private_mb);
    const procs = Number(m.process_count) || 0;

    const tip =
      `Memory Saver: ${ws} RAM (${priv} private · ${procs} processes · ` +
      `${m.active_tabs} active, ${m.suspended_tabs} suspended, ${m.unloaded_tabs} unloaded) — Click to Free RAM Now`;
    els.btnEcoRam.title = tip;
    if (els.railBtnEco) els.railBtnEco.title = tip;

    setTextIfChanged(els.memWorkingSet, ws);
    setTextIfChanged(els.memPrivateMb, priv);
    setTextIfChanged(els.memProcCount, procs);
    setTextIfChanged(els.memActiveCount, m.active_tabs);
    setTextIfChanged(els.memSuspendedCount, m.suspended_tabs);
    setTextIfChanged(els.memUnloadedCount, m.unloaded_tabs);
  }

  function triggerSleepInactiveTabs() {
    sendIpc({ cmd: 'sleep_inactive_tabs' });

    els.btnEcoRam.classList.add('freed');
    if (els.railBtnEco) els.railBtnEco.classList.add('freed');
    setTextIfChanged(els.btnFreeRamLabel, 'RAM Freed!');

    if (freeRamFeedbackTimer) clearTimeout(freeRamFeedbackTimer);
    freeRamFeedbackTimer = setTimeout(() => {
      els.btnEcoRam.classList.remove('freed');
      if (els.railBtnEco) els.railBtnEco.classList.remove('freed');
      setTextIfChanged(els.btnFreeRamLabel, 'Free RAM Now');
    }, 1400);
  }

  /* ==================== WALLPAPER, GLASS, SIDEBAR, ZOOM ==================== */

  function formatBytes(bytes) {
    const b = Number(bytes) || 0;
    if (b >= 1024 * 1024 * 1024) return `${(b / (1024 * 1024 * 1024)).toFixed(2)} GB`;
    if (b >= 1024 * 1024) return `${(b / (1024 * 1024)).toFixed(1)} MB`;
    if (b >= 1024) return `${Math.round(b / 1024)} KB`;
    return `${b} B`;
  }

  const SAFE_WALLPAPER_URL_RE = /^(?:\/wallpaper(?:\?[a-zA-Z0-9._=&%-]*)?|(?:chrome-ui:\/\/app|https?:\/\/chrome-ui\.localhost)\/wallpaper(?:\?[a-zA-Z0-9._=&%-]*)?)$/;

  function isSafeWallpaperUrl(url) {
    if (!url || typeof url !== 'string') return false;
    const trimmed = url.trim();
    if (!trimmed || /["'()\\\r\n]/.test(trimmed)) return false;
    return SAFE_WALLPAPER_URL_RE.test(trimmed);
  }

  function showWpStatus(msg, durationMs) {
    if (!els.wpStatusMsg) return;
    if (wpStatusTimer) {
      clearTimeout(wpStatusTimer);
      wpStatusTimer = null;
    }
    if (!msg) {
      els.wpStatusMsg.hidden = true;
      return;
    }
    els.wpStatusMsg.hidden = false;
    setTextIfChanged(els.wpStatusMsg, msg);
    if (durationMs > 0) {
      wpStatusTimer = setTimeout(() => {
        els.wpStatusMsg.hidden = true;
        wpStatusTimer = null;
      }, durationMs);
    }
  }

  function applyAppearance() {
    const s = state.settings;
    const preset = WALLPAPER_PRESETS.includes(s.wallpaper_preset) ? s.wallpaper_preset : 'aurora';
    const glass = GLASS_STYLES.includes(s.glass_style) ? s.glass_style : 'liquid';
    const dim = Math.max(0, Math.min(80, Number(s.wallpaper_dim ?? 30)));
    const sidebarVisible = s.sidebar_visible !== false;

    for (const p of WALLPAPER_PRESETS) {
      document.body.classList.toggle(`wp-${p}`, p === preset);
    }
    for (const g of GLASS_STYLES) {
      document.body.classList.toggle(`glass-${g}`, g === glass);
    }
    document.body.classList.toggle('sidebar-hidden', !sidebarVisible);
    document.documentElement.style.setProperty('--wp-dim', (dim / 100).toFixed(2));

    // Custom photo wallpaper (strictly allowlisted to local chrome-ui /wallpaper route)
    const candidateUrl =
      state.customWallpaperUrl ||
      (s.custom_wallpaper_file ? `/wallpaper?f=${encodeURIComponent(s.custom_wallpaper_file)}` : '');
    const showCustom = !state.isPrivate && preset === 'custom' && isSafeWallpaperUrl(candidateUrl);
    if (showCustom) {
      els.wallpaperCustomBg.style.backgroundImage = `url("${candidateUrl.trim()}")`;
      els.wallpaperCustomBg.hidden = false;
    } else {
      els.wallpaperCustomBg.hidden = true;
      els.wallpaperCustomBg.style.backgroundImage = '';
    }

    // Sync Sidebar segmented buttons & Settings Appearance controls
    if (els.menuSidebarOn && els.menuSidebarOff) {
      els.menuSidebarOn.classList.toggle('active', sidebarVisible);
      els.menuSidebarOff.classList.toggle('active', !sidebarVisible);
    }
    if (els.settingSidebarToggle) {
      els.settingSidebarToggle.setAttribute('aria-checked', String(sidebarVisible));
    }
    if (els.settingWpDim && document.activeElement !== els.settingWpDim) {
      els.settingWpDim.value = String(dim);
    }
    setTextIfChanged(els.settingWpDimVal, `${dim}%`);

    for (const btn of els.wpSwatches) {
      btn.classList.toggle('active', btn.dataset.preset === preset);
    }
    for (const btn of els.glassStyleBtns) {
      btn.classList.toggle('active', btn.dataset.glass === glass);
    }

    renderZoomUi();
  }

  function renderZoomUi(animate) {
    const pct = Math.max(25, Math.min(500, Math.round(Number(state.settings.zoom_percent) || 100)));
    const isZoomed = pct !== 100;
    const isZoomOut = pct < 100;

    setTextIfChanged(els.menuZoomReset, `${pct}%`);
    if (els.menuZoomReset) {
      els.menuZoomReset.classList.toggle('is-zoomed', isZoomed);
    }
    if (els.menuFullscreen) {
      els.menuFullscreen.classList.toggle('active', Boolean(state.isFullscreen));
    }

    if (els.btnOmniboxZoom) {
      const wasHidden = els.btnOmniboxZoom.hidden;
      els.btnOmniboxZoom.hidden = !isZoomed;
      setTextIfChanged(els.omniboxZoomLabel, `${pct}%`);
      setHidden(els.omniboxZoomPlusV, isZoomOut);
      els.btnOmniboxZoom.title = `Page zoom: ${pct}% — Click to adjust or reset`;
      els.btnOmniboxZoom.setAttribute('aria-label', `Page zoom ${pct}%`);
      if (isZoomed && (animate || wasHidden)) {
        triggerAnimClass(els.btnOmniboxZoom, 'zoom-pop');
      }
    }

    if (els.zoomBarVal) {
      setTextIfChanged(els.zoomBarVal, `${pct}%`);
      setHidden(els.zoomBarPlusV, isZoomOut);
    }
    if (els.btnZoomBarReset) {
      els.btnZoomBarReset.disabled = !isZoomed;
    }

    // Visually zoom Zero-WebView NTP content without touching Chrome UI chrome/panels
    if (els.ntpShell) {
      els.ntpShell.style.zoom = isZoomed ? `${pct}%` : '';
    }
  }

  function syncTopStripBarClass() {
    document.body.classList.toggle('top-strip-bar-open', state.findBarOpen || state.zoomBarOpen);
  }

  function setSettingsTab(tabName) {
    state.settingsTab = tabName;
    for (const btn of els.settingsTabBtns) {
      const active = btn.dataset.stab === tabName;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-selected', String(active));
    }
    els.stabAppearance.hidden = tabName !== 'appearance';
    els.stabSearch.hidden = tabName !== 'search';
    els.stabPrivacy.hidden = tabName !== 'privacy';
    els.stabMemory.hidden = tabName !== 'memory';
  }

  /* ==================== FIND IN PAGE & ZOOM BARS (40px) ==================== */

  function openFindBar() {
    if (state.zoomBarOpen) {
      state.zoomBarOpen = false;
      hideNow(els.zoomBar);
      els.btnOmniboxZoom.classList.remove('active');
      els.btnOmniboxZoom.setAttribute('aria-expanded', 'false');
    }
    closeAutocomplete();
    state.findBarOpen = true;
    showAnimated(els.findBar);
    syncTopStripBarClass();
    emitTopStripHeight(40);
    els.findInput.focus();
    els.findInput.select();
  }

  function closeFindBar() {
    if (!state.findBarOpen) return;
    state.findBarOpen = false;
    hideAnimated(els.findBar, 130);
    syncTopStripBarClass();
    emitTopStripHeight(state.zoomBarOpen ? 40 : 0);
    sendIpc({ cmd: 'stop_find_in_page' });
  }

  function openZoomBar() {
    if (state.findBarOpen) {
      state.findBarOpen = false;
      hideNow(els.findBar);
      sendIpc({ cmd: 'stop_find_in_page' });
    }
    closeAutocomplete();
    state.zoomBarOpen = true;
    showAnimated(els.zoomBar);
    els.btnOmniboxZoom.classList.add('active');
    els.btnOmniboxZoom.setAttribute('aria-expanded', 'true');
    syncTopStripBarClass();
    renderZoomUi(false);
    emitTopStripHeight(40);
  }

  function closeZoomBar() {
    zoomBarStepPending = false;
    if (!state.zoomBarOpen) return;
    state.zoomBarOpen = false;
    hideAnimated(els.zoomBar, 130);
    els.btnOmniboxZoom.classList.remove('active');
    els.btnOmniboxZoom.setAttribute('aria-expanded', 'false');
    syncTopStripBarClass();
    emitTopStripHeight(state.findBarOpen ? 40 : 0);
  }

  /* ==================== CHROME RENDERING (IN-PLACE PATCHING) ==================== */

  function renderThemeAndWindow() {
    document.body.classList.toggle('private-mode', state.isPrivate);
    els.privatePill.hidden = !state.isPrivate;
    els.historyPrivateBanner.hidden = !state.isPrivate;
    els.ntpPrivateBanner.hidden = !state.isPrivate;

    if (lastIsMaximized !== state.isMaximized) {
      lastIsMaximized = state.isMaximized;
      const label = state.isMaximized ? 'Restore' : 'Maximize';
      els.btnWinMax.title = label;
      els.btnWinMax.setAttribute('aria-label', label);
      els.iconWinMax.innerHTML = state.isMaximized
        ? '<rect x="2.2" y="3.8" width="6.2" height="6.2" rx="0.6"/><path d="M4.2 3.8V2.2h5.8v5.8H8.4"/>'
        : '<rect x="2.2" y="2.2" width="7.6" height="7.6" rx="0.8"/>';
    }
  }

  function createTabNode(tab) {
    const el = document.createElement('div');
    el.className = 'tab';
    el.setAttribute('role', 'tab');
    el.dataset.tabId = String(tab.id);

    const favWrap = document.createElement('span');
    favWrap.className = 'tab-favicon';

    const titleEl = document.createElement('span');
    titleEl.className = 'tab-title';

    const audioBadge = document.createElement('span');
    audioBadge.className = 'tab-audio-badge';
    audioBadge.title = 'Playing audio';
    audioBadge.hidden = true;
    audioBadge.appendChild(createSvg(SVGS.audioWave));

    const sleepBadge = document.createElement('span');
    sleepBadge.className = 'tab-sleep-badge';
    sleepBadge.hidden = true;
    sleepBadge.appendChild(createSvg(SVGS.moon));

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'tab-close';
    closeBtn.title = 'Close tab (Ctrl+W)';
    closeBtn.appendChild(createSvg(SVGS.close));
    closeBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      sendIpc({ cmd: 'close_tab', tab_id: tab.id });
    });

    el.addEventListener('click', () => {
      if (tab.id !== state.activeTabId) {
        sendIpc({ cmd: 'select_tab', tab_id: tab.id });
      }
    });

    el.addEventListener('auxclick', (e) => {
      if (e.button === 1) {
        e.preventDefault();
        sendIpc({ cmd: 'close_tab', tab_id: tab.id });
      }
    });

    el.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      sendIpc({ cmd: 'toggle_pin_tab', tab_id: tab.id });
    });

    el.append(favWrap, titleEl, audioBadge, sleepBadge, closeBtn);

    return {
      id: tab.id,
      el,
      favWrap,
      titleEl,
      audioBadge,
      sleepBadge,
      closeBtn,
      lastFavKey: null,
      lastTitle: null,
      lastTooltip: null,
      lastStateKey: null,
    };
  }

  function patchTabNode(node, tab, isActive) {
    const title = tab.title || 'New Tab';
    const isInternal = !tab.url || tab.url.startsWith('brave://') || tab.url.startsWith('brave-ntp://');
    const sleepState = tab.sleep_state || 'active';

    const stateKey = `${isActive ? 1 : 0}|${tab.is_pinned ? 1 : 0}|${sleepState}|${tab.is_audible ? 1 : 0}`;
    if (node.lastStateKey !== stateKey) {
      node.lastStateKey = stateKey;
      node.el.classList.toggle('active', isActive);
      node.el.classList.toggle('pinned', Boolean(tab.is_pinned));
      node.el.classList.toggle('suspended', sleepState === 'suspended');
      node.el.classList.toggle('unloaded', sleepState === 'unloaded');
      node.el.setAttribute('aria-selected', String(isActive));

      node.audioBadge.hidden = !tab.is_audible;
      const isSleeping = sleepState === 'suspended' || sleepState === 'unloaded';
      node.sleepBadge.hidden = !isSleeping;
      if (isSleeping) {
        node.sleepBadge.title =
          sleepState === 'suspended'
            ? 'Memory Saver: Suspended'
            : 'Memory Saver: Unloaded (click to reload)';
      }
    }

    if (node.lastTitle !== title) {
      node.lastTitle = title;
      node.titleEl.textContent = title;
      node.closeBtn.setAttribute('aria-label', `Close ${title}`);
    }

    const sleepHint =
      sleepState === 'suspended'
        ? ' (Suspended by Memory Saver)'
        : sleepState === 'unloaded'
          ? ' (Unloaded by Memory Saver — click to reload)'
          : '';
    const tooltip = `${title}${sleepHint}`;
    if (node.lastTooltip !== tooltip) {
      node.lastTooltip = tooltip;
      node.el.title = tooltip;
    }

    const isNtp = isNewTabUrl(tab.url);
    const faviconUrl = !isNtp && isValidFaviconUrl(tab.favicon) ? tab.favicon.trim() : '';
    const favKey = tab.is_loading
      ? 'loading'
      : isNtp
        ? 'lion'
        : faviconUrl
          ? `img:${faviconUrl}`
          : 'globe';
    if (node.lastFavKey !== favKey) {
      node.lastFavKey = favKey;
      if (tab.is_loading) {
        delete node.favWrap.dataset.faviconSrc;
        const spinner = document.createElement('span');
        spinner.className = 'tab-spinner';
        node.favWrap.replaceChildren(spinner);
      } else if (isNtp) {
        delete node.favWrap.dataset.faviconSrc;
        node.favWrap.replaceChildren(createSvg(SVGS.lion));
      } else if (faviconUrl) {
        if (node.favWrap.dataset.faviconSrc !== faviconUrl) {
          node.favWrap.dataset.faviconSrc = faviconUrl;
          const img = document.createElement('img');
          img.className = 'tab-favicon-img';
          img.width = 16;
          img.height = 16;
          img.alt = '';
          img.referrerPolicy = 'no-referrer';
          img.src = faviconUrl;
          img.addEventListener(
            'error',
            () => {
              if (node.favWrap.dataset.faviconSrc === faviconUrl) {
                delete node.favWrap.dataset.faviconSrc;
                node.favWrap.replaceChildren(createSvg(SVGS.globe));
              }
            },
            { once: true }
          );
          node.favWrap.replaceChildren(img);
        }
      } else {
        delete node.favWrap.dataset.faviconSrc;
        node.favWrap.replaceChildren(createSvg(SVGS.globe));
      }
    }
  }

  // Collapse + fade a closed tab (CSS .tab-exit), then drop the node.
  function removeTabNode(el) {
    if (!hasInitialTabsRendered || reduceMotionQuery.matches) {
      el.remove();
      return;
    }
    el.classList.remove('tab-enter');
    el.classList.add('tab-exit');
    el.addEventListener('animationend', () => el.remove(), { once: true });
    setTimeout(() => el.remove(), 220);
  }

  function renderTabs() {
    const aliveIds = new Set();
    let activeCount = 0;
    let suspendedCount = 0;
    let unloadedCount = 0;
    let cursor = els.tabStrip.firstElementChild;

    for (let i = 0; i < state.tabs.length; i += 1) {
      const tab = state.tabs[i];
      aliveIds.add(tab.id);

      if (tab.sleep_state === 'suspended') suspendedCount += 1;
      else if (tab.sleep_state === 'unloaded') unloadedCount += 1;
      else activeCount += 1;

      const isActive = state.activeTabId != null ? tab.id === state.activeTabId : Boolean(tab.is_active);
      let node = tabNodes.get(tab.id);
      if (!node) {
        node = createTabNode(tab);
        tabNodes.set(tab.id, node);
        if (hasInitialTabsRendered) {
          triggerAnimClass(node.el, 'tab-enter');
        }
      }
      patchTabNode(node, tab, isActive);

      // Skip tabs that are mid-collapse so live tabs never jump past them.
      while (cursor && cursor.classList.contains('tab-exit')) cursor = cursor.nextElementSibling;
      if (cursor === node.el) {
        cursor = cursor.nextElementSibling;
      } else {
        els.tabStrip.insertBefore(node.el, cursor);
      }
    }

    for (const [id, node] of tabNodes.entries()) {
      if (!aliveIds.has(id)) {
        removeTabNode(node.el);
        tabNodes.delete(id);
      }
    }

    const memKey = `${activeCount}|${suspendedCount}|${unloadedCount}`;
    if (lastMemCounts !== memKey) {
      lastMemCounts = memKey;
      setTextIfChanged(els.memActiveCount, activeCount);
      setTextIfChanged(els.memSuspendedCount, suspendedCount);
      setTextIfChanged(els.memUnloadedCount, unloadedCount);
    }

    hasInitialTabsRendered = true;
    syncNtpVisibility();
  }

  function renderOmniboxDisplay(url, isFocused) {
    if (isFocused || isNewTabUrl(url)) {
      els.omniboxDisplay.hidden = true;
      els.omnibox.classList.remove('has-formatted-display');
      return;
    }

    if (lastFormattedUrl !== url) {
      lastFormattedUrl = url;
      try {
        const parsed = new URL(url);
        if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
          const scheme = `${parsed.protocol}//`;
          const host = parsed.host;
          const rest = `${parsed.pathname === '/' && !parsed.search && !parsed.hash ? '' : parsed.pathname}${parsed.search}${parsed.hash}`;

          const schemeSpan = document.createElement('span');
          schemeSpan.className = 'url-dim';
          schemeSpan.textContent = scheme;

          const hostSpan = document.createElement('span');
          hostSpan.className = 'url-host';
          hostSpan.textContent = host;

          const restSpan = document.createElement('span');
          restSpan.className = 'url-dim';
          restSpan.textContent = rest;

          els.omniboxDisplay.replaceChildren(schemeSpan, hostSpan, restSpan);
        } else {
          const plain = document.createElement('span');
          plain.className = 'url-host';
          plain.textContent = url;
          els.omniboxDisplay.replaceChildren(plain);
        }
      } catch (_) {
        const plain = document.createElement('span');
        plain.className = 'url-host';
        plain.textContent = url;
        els.omniboxDisplay.replaceChildren(plain);
      }
    }

    els.omniboxDisplay.hidden = false;
    els.omnibox.classList.add('has-formatted-display');
  }

  function updateSecurityIcon(url, isTyping) {
    setHidden(els.iconSecHttps, true);
    setHidden(els.iconSecHttp, true);
    setHidden(els.iconSecSearch, true);
    els.omniboxSecurity.className = 'omnibox-security';

    if (isTyping || isNewTabUrl(url) || url.startsWith('brave://')) {
      setHidden(els.iconSecSearch, false);
      els.omniboxSecurity.title = 'Search or enter address';
    } else if (url.startsWith('https://')) {
      setHidden(els.iconSecHttps, false);
      els.omniboxSecurity.classList.add('is-https');
      els.omniboxSecurity.title = 'Connection is secure (HTTPS)';
    } else if (url.startsWith('http://')) {
      setHidden(els.iconSecHttp, false);
      els.omniboxSecurity.classList.add('is-http');
      els.omniboxSecurity.title = 'Connection is not secure (HTTP)';
    } else {
      setHidden(els.iconSecSearch, false);
      els.omniboxSecurity.title = 'Search or enter address';
    }
  }

  function renderToolbar() {
    const tab = getActiveTab();
    els.btnBack.disabled = !(tab && tab.can_go_back);
    els.btnForward.disabled = !(tab && tab.can_go_forward);

    const loading = Boolean(tab && tab.is_loading);
    setHidden(els.iconReload, loading);
    setHidden(els.iconStop, !loading);
    if (loading) navGraceUntil = 0;
    if (loading || performance.now() >= navGraceUntil) setNavProgress(loading);
    els.btnReload.title = loading ? 'Stop loading (Esc)' : 'Reload (F5)';
    els.btnReload.setAttribute('aria-label', loading ? 'Stop loading' : 'Reload');

    const activeUrl = tab ? tab.url || '' : '';
    const isOmniboxFocused = document.activeElement === els.omnibox;
    if (!isOmniboxFocused) {
      const displayValue = isNewTabUrl(activeUrl) ? '' : activeUrl;
      if (els.omnibox.value !== displayValue) {
        els.omnibox.value = displayValue;
      }
      updateSecurityIcon(activeUrl, false);
    }
    renderOmniboxDisplay(activeUrl, isOmniboxFocused);

    renderSearchEngineUi();

    const canBookmark = Boolean(activeUrl && !isNewTabUrl(activeUrl) && !activeUrl.startsWith('brave://'));
    els.btnBookmarkStar.hidden = !canBookmark;
    els.btnBookmarkStar.classList.toggle('bookmarked', state.isCurrentBookmarked);
    els.btnBookmarkStar.setAttribute('aria-pressed', String(state.isCurrentBookmarked));
    els.btnBookmarkStar.title = state.isCurrentBookmarked ? 'Remove bookmark' : 'Bookmark this page';
    if (
      canBookmark &&
      lastBookmarkedState === false &&
      state.isCurrentBookmarked === true &&
      tab &&
      tab.id === lastActiveTabIdForBadge
    ) {
      triggerAnimClass(els.btnBookmarkStar, 'star-pop');
    }
    lastBookmarkedState = state.isCurrentBookmarked;

    const shieldsEnabled = tab ? tab.shields_enabled !== false : true;
    const blockedCount = tab ? Number(tab.shields_blocked) || 0 : 0;
    const activeId = tab ? tab.id : null;
    els.btnShields.classList.toggle('shields-down', !shieldsEnabled);
    els.btnShields.classList.toggle('active', state.sidePanel === 'shields');
    if (blockedCount > 0) {
      els.shieldsBadge.hidden = false;
      setTextIfChanged(els.shieldsBadge, blockedCount > 99 ? '99+' : blockedCount);
      if (activeId === lastActiveTabIdForBadge && lastActiveTabBlocked !== null && blockedCount > lastActiveTabBlocked) {
        triggerAnimClass(els.shieldsBadge, 'badge-pop');
      }
    } else {
      els.shieldsBadge.hidden = true;
    }
    lastActiveTabIdForBadge = activeId;
    lastActiveTabBlocked = blockedCount;

    if (document.activeElement !== els.bookmarkAddTitle && tab) {
      const nextBmTitle = tab.title || '';
      if (els.bookmarkAddTitle.value !== nextBmTitle) {
        els.bookmarkAddTitle.value = nextBmTitle;
      }
    }
  }

  function renderSidePanel() {
    const panel = state.sidePanel || 'none';
    const isOpen = panel !== 'none';
    const wasClosed = lastRenderedPanel === 'none';
    const panelChanged = panel !== lastRenderedPanel;
    lastRenderedPanel = panel;

    document.body.classList.toggle('panel-open', isOpen);
    if (isOpen) showAnimated(els.sidePanel);
    else hideAnimated(els.sidePanel, 150);
    if (isOpen && wasClosed) {
      triggerAnimClass(els.sidePanel, 'panel-slide-in');
    }
    els.btnShields.classList.toggle('active', panel === 'shields');

    for (const btn of els.panelToggles) {
      const active = btn.dataset.panel === panel;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-pressed', String(active));
    }
    for (const btn of els.railPanelToggles) {
      const active = btn.dataset.panel === panel;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-pressed', String(active));
    }

    // Keep the current view visible while the panel slides out.
    if (isOpen) {
      els.viewMenu.hidden = panel !== 'menu';
      els.viewShields.hidden = panel !== 'shields';
      els.viewBookmarks.hidden = panel !== 'bookmarks';
      els.viewHistory.hidden = panel !== 'history';
      els.viewDownloads.hidden = panel !== 'downloads';
      els.viewExtensions.hidden = panel !== 'extensions';
      els.viewSettings.hidden = panel !== 'settings';
    }

    const viewMap = {
      menu: els.viewMenu,
      shields: els.viewShields,
      bookmarks: els.viewBookmarks,
      history: els.viewHistory,
      downloads: els.viewDownloads,
      extensions: els.viewExtensions,
      settings: els.viewSettings,
    };
    if (isOpen && panelChanged && viewMap[panel]) {
      triggerAnimClass(viewMap[panel], 'view-fade-in');
    }

    const meta = {
      menu: { title: 'Brave Menu', icon: SVGS.menuPanel },
      shields: { title: 'Brave Shields', icon: SVGS.lion },
      bookmarks: { title: 'Bookmarks', icon: SVGS.bookmarkPanel },
      history: { title: 'History', icon: SVGS.historyPanel },
      downloads: { title: 'Downloads', icon: SVGS.downloadsPanel },
      extensions: { title: 'Extensions', icon: SVGS.extensionsPanel },
      settings: { title: 'Settings', icon: SVGS.settingsPanel },
    }[panel];

    if (meta) {
      setTextIfChanged(els.panelTitle, meta.title);
      els.panelIcon.replaceChildren(createSvg(meta.icon));
    }

    if (panel === 'menu') renderZoomUi();
    if (panel === 'shields') renderShieldsPanel();
    if (panel === 'bookmarks') renderBookmarksPanel();
    if (panel === 'history') renderHistoryPanel();
    if (panel === 'downloads') renderDownloadsPanel();
    if (panel === 'extensions') renderExtensionsPanel();
    if (panel === 'settings') renderSettingsPanel();
  }

  function renderShieldsPanel() {
    const tab = getActiveTab();
    const url = tab ? tab.url || '' : '';
    const domain = extractDomain(url);
    const hasSite = Boolean(domain);
    const enabled = tab ? tab.shields_enabled !== false : true;

    els.shieldsHeroCard.classList.toggle('is-down', hasSite && !enabled);
    setTextIfChanged(els.shieldsDomain, hasSite ? domain : 'Internal Page');
    els.btnShieldsToggle.disabled = !hasSite;
    els.btnShieldsToggle.setAttribute('aria-checked', String(enabled));

    if (!hasSite) {
      setTextIfChanged(els.shieldsStatusText, 'Built-in page · protected');
      els.shieldsStatusText.className = 'shields-status-text status-up';
    } else if (enabled) {
      setTextIfChanged(els.shieldsStatusText, 'Shields are UP for this site');
      els.shieldsStatusText.className = 'shields-status-text status-up';
    } else {
      setTextIfChanged(els.shieldsStatusText, 'Shields are DOWN for this site');
      els.shieldsStatusText.className = 'shields-status-text status-down';
    }

    setTextIfChanged(els.shieldsTabCount, formatNumber(tab ? tab.shields_blocked : 0));

    const filterOn = !hasSite || enabled;
    setTextIfChanged(els.shieldsFilterPill, filterOn ? 'Aggressive' : 'Disabled');
    els.shieldsFilterPill.className = `status-pill ${filterOn ? 'pill-active' : 'pill-warn'}`;

    const httpsOn = filterOn && state.settings.https_upgrade_enabled;
    setTextIfChanged(els.shieldsHttpsPill, httpsOn ? 'Active' : 'Off');
    els.shieldsHttpsPill.className = `status-pill ${httpsOn ? 'pill-active' : 'pill-warn'}`;

    setTextIfChanged(els.statTotalBlocked, formatNumber(state.stats.total_blocked));
    setTextIfChanged(els.statBandwidthSaved, formatBandwidth(state.stats.total_blocked));
    setTextIfChanged(els.statHttpsUpgrades, formatNumber(state.stats.https_upgrades));
    setTextIfChanged(els.statAdsBlocked, formatNumber(state.stats.ads_blocked));
    setTextIfChanged(els.statTrackersBlocked, formatNumber(state.stats.trackers_blocked));
  }

  function renderBookmarksPanel() {
    const q = (els.bookmarkFilter.value || '').trim().toLowerCase();
    const filtered = state.bookmarks.filter(
      (b) => !q || b.title.toLowerCase().includes(q) || b.url.toLowerCase().includes(q)
    );

    const frag = document.createDocumentFragment();
    for (const bm of filtered) {
      const li = document.createElement('li');
      li.className = 'list-item';

      const main = document.createElement('div');
      main.className = 'list-item-main';
      const title = document.createElement('div');
      title.className = 'list-item-title';
      title.textContent = bm.title || bm.url;
      const sub = document.createElement('div');
      sub.className = 'list-item-sub';
      sub.textContent = bm.url;
      main.append(title, sub);

      const delBtn = document.createElement('button');
      delBtn.type = 'button';
      delBtn.className = 'list-item-action';
      delBtn.title = 'Delete bookmark';
      delBtn.setAttribute('aria-label', `Remove bookmark ${bm.title}`);
      delBtn.appendChild(createSvg(SVGS.close));
      delBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        sendIpc({ cmd: 'remove_bookmark', id: bm.id });
      });

      li.addEventListener('click', () => {
        sendNavigate(bm.url);
      });
      li.addEventListener('auxclick', (e) => {
        if (e.button === 1) {
          e.preventDefault();
          sendIpc({ cmd: 'new_tab', url: bm.url });
        }
      });

      li.append(main, delBtn);
      frag.appendChild(li);
    }

    els.bookmarksList.replaceChildren(frag);
    els.bookmarksEmpty.hidden = filtered.length > 0;
  }

  function renderHistoryPanel() {
    const frag = document.createDocumentFragment();
    for (const entry of state.history) {
      const li = document.createElement('li');
      li.className = 'list-item';

      const main = document.createElement('div');
      main.className = 'list-item-main';
      const title = document.createElement('div');
      title.className = 'list-item-title';
      title.textContent = entry.title || entry.url;
      const sub = document.createElement('div');
      sub.className = 'list-item-sub';
      const rel = formatRelativeTime(entry.last_visited_at);
      sub.textContent = rel ? `${rel} · ${entry.url}` : entry.url;
      main.append(title, sub);

      li.addEventListener('click', () => {
        sendNavigate(entry.url);
      });
      li.addEventListener('auxclick', (e) => {
        if (e.button === 1) {
          e.preventDefault();
          sendIpc({ cmd: 'new_tab', url: entry.url });
        }
      });

      li.appendChild(main);
      frag.appendChild(li);
    }

    els.historyList.replaceChildren(frag);
    els.historyEmpty.hidden = state.history.length > 0;
  }

  function renderDownloadsPanel() {
    const frag = document.createDocumentFragment();
    for (const dl of state.downloads) {
      const li = document.createElement('li');
      li.className = 'dl-card';

      const top = document.createElement('div');
      top.className = 'dl-top';
      const name = document.createElement('div');
      name.className = 'dl-name';
      name.textContent = dl.filename || 'Download';
      name.title = dl.save_path || dl.filename || '';

      const pill = document.createElement('span');
      const st = (dl.state || 'in_progress').toLowerCase();
      pill.className = `status-pill ${st === 'completed' ? 'pill-active' : st === 'interrupted' ? 'pill-warn' : ''}`;
      pill.textContent = st === 'completed' ? 'Done' : st === 'interrupted' ? 'Stopped' : 'Downloading';
      top.append(name, pill);

      const meta = document.createElement('div');
      meta.className = 'dl-meta';
      meta.textContent =
        dl.total_bytes > 0
          ? `${formatBytes(dl.received_bytes)} / ${formatBytes(dl.total_bytes)}`
          : formatBytes(dl.received_bytes);

      li.append(top, meta);

      if (st !== 'completed' && dl.total_bytes > 0) {
        const track = document.createElement('div');
        track.className = 'dl-progress-track';
        const fill = document.createElement('div');
        fill.className = 'dl-progress-fill';
        const pct = Math.min(100, Math.round((dl.received_bytes / dl.total_bytes) * 100));
        fill.style.width = `${pct}%`;
        track.appendChild(fill);
        li.appendChild(track);
      }

      if (dl.save_path) {
        const actions = document.createElement('div');
        actions.className = 'dl-actions';
        const showBtn = document.createElement('button');
        showBtn.type = 'button';
        showBtn.className = 'btn-link';
        showBtn.textContent = 'Show in folder';
        showBtn.addEventListener('click', () => {
          sendIpc({ cmd: 'open_download_folder', path: dl.save_path });
        });
        actions.appendChild(showBtn);
        li.appendChild(actions);
      }

      frag.appendChild(li);
    }

    els.downloadsList.replaceChildren(frag);
    els.downloadsEmpty.hidden = state.downloads.length > 0;
  }

  function renderExtensionsPanel() {
    setTextIfChanged(els.extMv3Badge, state.webviewExtensionsSupported ? 'MV3 Ready' : 'Built-in Only');
    els.extMv3Badge.className = `status-pill ${state.webviewExtensionsSupported ? 'pill-active' : 'pill-warn'}`;

    if (state.extensionsError) {
      els.extErrorBanner.hidden = false;
      setTextIfChanged(els.extErrorBanner, state.extensionsError);
    } else {
      els.extErrorBanner.hidden = true;
    }

    const unpacked = state.extensions.filter((e) => !e.is_builtin);
    const builtins = state.extensions.filter((e) => e.is_builtin);

    els.extUnpackedHeading.hidden = unpacked.length === 0;

    function buildExtCard(ext) {
      const li = document.createElement('li');
      li.className = 'ext-card';

      const top = document.createElement('div');
      top.className = 'ext-top';

      const info = document.createElement('div');
      info.className = 'list-item-main';
      const title = document.createElement('div');
      title.className = 'ext-name';
      title.textContent = ext.version ? `${ext.name} v${ext.version}` : ext.name;
      const desc = document.createElement('div');
      desc.className = 'ext-desc';
      desc.textContent = ext.description || (ext.path || '');
      info.append(title, desc);

      const toggle = document.createElement('button');
      toggle.type = 'button';
      toggle.className = 'toggle-switch toggle-sm';
      toggle.setAttribute('role', 'switch');
      toggle.setAttribute('aria-checked', String(Boolean(ext.enabled)));
      toggle.setAttribute('aria-label', `Toggle ${ext.name}`);
      toggle.addEventListener('click', () => {
        sendIpc({ cmd: 'toggle_extension', id: ext.id, enabled: !ext.enabled });
      });

      top.append(info, toggle);
      li.appendChild(top);

      if (!ext.is_builtin) {
        const actions = document.createElement('div');
        actions.className = 'ext-actions';
        const pathTxt = document.createElement('span');
        pathTxt.className = 'dl-meta';
        pathTxt.textContent = ext.path || ext.id;
        const rmBtn = document.createElement('button');
        rmBtn.type = 'button';
        rmBtn.className = 'btn-link';
        rmBtn.textContent = 'Remove';
        rmBtn.addEventListener('click', () => {
          sendIpc({ cmd: 'remove_extension', id: ext.id });
        });
        actions.append(pathTxt, rmBtn);
        li.appendChild(actions);
      }

      return li;
    }

    const uFrag = document.createDocumentFragment();
    for (const ext of unpacked) uFrag.appendChild(buildExtCard(ext));
    els.extUnpackedList.replaceChildren(uFrag);

    const bFrag = document.createDocumentFragment();
    for (const ext of builtins) bFrag.appendChild(buildExtCard(ext));
    els.extBuiltinList.replaceChildren(bFrag);
  }

  function renderSettingsPanel() {
    setSettingsTab(state.settingsTab);
    applyAppearance();
    const s = state.settings;
    const engine = s.search_engine || { kind: 'google' };
    els.settingSearchEngine.value = engine.kind || 'google';
    els.customSearchWrap.hidden = engine.kind !== 'custom';
    if (engine.kind === 'custom' && document.activeElement !== els.settingCustomSearch) {
      els.settingCustomSearch.value = engine.url_template || '';
    }

    els.settingShieldsDefault.setAttribute('aria-checked', String(Boolean(s.shields_enabled_default)));
    els.settingHttpsUpgrade.setAttribute('aria-checked', String(Boolean(s.https_upgrade_enabled)));
    els.settingMemorySaver.setAttribute('aria-checked', String(Boolean(s.memory_saver_enabled)));

    const suspMin = Math.max(1, Math.round((s.suspend_after_secs || 60) / 60));
    const unloadMin = Math.max(1, Math.round((s.unload_after_secs || 300) / 60));
    const maxTabs = s.max_loaded_tabs || 4;
    setTextIfChanged(
      els.settingMemoryDesc,
      s.memory_saver_enabled
        ? `Background tabs suspend after ${suspMin} min idle and unload after ${unloadMin} min (or >${maxTabs} live tabs). Active and audio tabs stay awake.`
        : 'Memory Saver is paused. Background tabs will remain loaded in memory.'
    );

    if (state.isPrivate) {
      setTextIfChanged(els.settingModeBadge, 'Private');
      els.settingModeBadge.className = 'status-pill pill-warn';
    } else if (state.isPortable) {
      setTextIfChanged(els.settingModeBadge, 'Portable');
      els.settingModeBadge.className = 'status-pill pill-active';
    } else {
      setTextIfChanged(els.settingModeBadge, 'Standard');
      els.settingModeBadge.className = 'status-pill';
    }

    setTextIfChanged(els.settingDataDir, state.dataDir || '%LOCALAPPDATA%\\brave-rust');
    renderMemoryInfo();
  }

  /* ==================== AUTOCOMPLETE ==================== */

  function emitTopStripHeight(heightPx) {
    const clean = Math.max(0, Math.round(heightPx || 0));
    if (clean !== state.autocomplete.lastHeightPx) {
      state.autocomplete.lastHeightPx = clean;
      sendIpc({ cmd: 'autocomplete_expanded', height_px: clean });
    }
  }

  function closeAutocomplete() {
    state.autocomplete.open = false;
    state.autocomplete.suggestions = [];
    state.autocomplete.selectedIndex = -1;
    if (els.autocompleteStrip.hidden) {
      els.autocompleteList.replaceChildren();
    } else {
      hideAnimated(els.autocompleteStrip, 130, () => els.autocompleteList.replaceChildren());
    }
    els.omnibox.setAttribute('aria-expanded', 'false');
    emitTopStripHeight(state.findBarOpen || state.zoomBarOpen ? 40 : 0);
  }

  function renderAutocomplete() {
    const items = state.autocomplete.suggestions;
    if (!items.length || document.activeElement !== els.omnibox) {
      closeAutocomplete();
      return;
    }

    if (state.findBarOpen) {
      state.findBarOpen = false;
      hideNow(els.findBar);
      sendIpc({ cmd: 'stop_find_in_page' });
    }
    if (state.zoomBarOpen) {
      state.zoomBarOpen = false;
      hideNow(els.zoomBar);
      els.btnOmniboxZoom.classList.remove('active');
      els.btnOmniboxZoom.setAttribute('aria-expanded', 'false');
    }
    syncTopStripBarClass();

    const frag = document.createDocumentFragment();
    items.forEach((item, idx) => {
      const li = document.createElement('li');
      li.className = 'ac-item';
      li.setAttribute('role', 'option');
      li.setAttribute('aria-selected', String(idx === state.autocomplete.selectedIndex));
      if (idx === state.autocomplete.selectedIndex) li.classList.add('selected');

      const icon = document.createElement('span');
      icon.className = `ac-icon ${item.source === 'bookmark' ? 'is-bookmark' : ''}`;
      icon.appendChild(createSvg(item.source === 'bookmark' ? SVGS.bookmarkIcon : SVGS.clock));

      const title = document.createElement('span');
      title.className = 'ac-title';
      title.textContent = item.title || item.url;

      const sep = document.createElement('span');
      sep.className = 'ac-sep';
      sep.textContent = '—';

      const url = document.createElement('span');
      url.className = 'ac-url';
      url.textContent = item.url;

      li.append(icon, title, sep, url);
      li.addEventListener('mousedown', (e) => {
        e.preventDefault();
        closeAutocomplete();
        els.omnibox.value = item.url;
        els.omnibox.blur();
        sendNavigate(item.url);
      });

      frag.appendChild(li);
    });

    const wasClosed = !state.autocomplete.open;
    els.autocompleteList.replaceChildren(frag);
    showAnimated(els.autocompleteStrip);
    els.omnibox.setAttribute('aria-expanded', 'true');
    state.autocomplete.open = true;
    if (wasClosed) {
      triggerAnimClass(els.autocompleteList, 'dropdown-enter');
    }

    const measuredHeight = Math.ceil(els.autocompleteStrip.getBoundingClientRect().height);
    emitTopStripHeight(measuredHeight || items.length * 36 + 14);
  }

  /* ==================== RUST -> JS EVENTS ==================== */

  function handleRustEvent(raw) {
    const ev = typeof raw === 'string' ? JSON.parse(raw) : raw;
    if (!ev || !ev.event) return;

    switch (ev.event) {
      case 'init_state':
        state.windowId = ev.window_id;
        state.isPrivate = Boolean(ev.is_private);
        state.isMaximized = Boolean(ev.is_maximized);
        state.tabs = Array.isArray(ev.tabs) ? ev.tabs : [];
        state.activeTabId = ev.active_tab_id ?? null;
        state.sidePanel = ev.side_panel || 'none';
        state.stats = ev.stats || state.stats;
        state.settings = Object.assign({}, state.settings, ev.settings || {});
        if (state.settings.custom_wallpaper_file) {
          state.customWallpaperUrl = `/wallpaper?f=${encodeURIComponent(state.settings.custom_wallpaper_file)}`;
        }
        state.isPortable = Boolean(ev.is_portable);
        state.dataDir = ev.data_dir || '';
        state.isCurrentBookmarked = Boolean(ev.is_current_bookmarked);
        loadNtpShortcuts();
        renderNtpShortcuts();
        applyAppearance();
        renderThemeAndWindow();
        renderNtpStats();
        renderTabs();
        renderToolbar();
        renderSidePanel();
        break;

      case 'tabs_updated':
        state.tabs = Array.isArray(ev.tabs) ? ev.tabs : [];
        state.activeTabId = ev.active_tab_id ?? null;
        state.isCurrentBookmarked = Boolean(ev.is_current_bookmarked);
        renderTabs();
        renderToolbar();
        if (state.sidePanel === 'shields') renderShieldsPanel();
        break;

      case 'tab_updated':
        if (ev.tab) {
          if (ev.tab.is_active) {
            state.activeTabId = ev.tab.id;
            for (const t of state.tabs) {
              t.is_active = t.id === ev.tab.id;
            }
          }
          const idx = state.tabs.findIndex((t) => t.id === ev.tab.id);
          if (idx >= 0) state.tabs[idx] = ev.tab;
          else state.tabs.push(ev.tab);
          renderTabs();
          if (ev.tab.id === state.activeTabId || ev.tab.is_active) {
            renderToolbar();
            if (state.sidePanel === 'shields') renderShieldsPanel();
          }
        }
        break;

      case 'shields_updated': {
        const tab = state.tabs.find((t) => t.id === ev.tab_id);
        if (tab) {
          tab.shields_enabled = Boolean(ev.site_enabled);
          tab.shields_blocked = Number(ev.tab_blocked) || 0;
        }
        if (ev.stats) {
          state.stats = ev.stats;
          if (state.ntpVisible) renderNtpStats();
        }
        if (!tab || tab.id === state.activeTabId) {
          renderToolbar();
        }
        if (state.sidePanel === 'shields') renderShieldsPanel();
        break;
      }

      case 'stats_updated':
        if (ev.stats) {
          state.stats = ev.stats;
          if (state.ntpVisible) renderNtpStats();
        }
        if (state.sidePanel === 'shields') renderShieldsPanel();
        break;

      case 'memory_updated':
        if (ev.memory) {
          state.memory = ev.memory;
          renderMemoryInfo();
        }
        break;

      case 'autocomplete_results':
        if (ev.query === els.omnibox.value.trim()) {
          state.autocomplete.query = ev.query;
          state.autocomplete.suggestions = Array.isArray(ev.suggestions) ? ev.suggestions : [];
          state.autocomplete.selectedIndex = -1;
          renderAutocomplete();
        }
        break;

      case 'bookmarks_list':
        state.bookmarks = Array.isArray(ev.bookmarks) ? ev.bookmarks : [];
        if (typeof ev.is_current_bookmarked === 'boolean') {
          state.isCurrentBookmarked = ev.is_current_bookmarked;
          renderToolbar();
        }
        renderBookmarksPanel();
        break;

      case 'history_list':
        state.history = Array.isArray(ev.entries) ? ev.entries : [];
        renderHistoryPanel();
        break;

      case 'side_panel_changed':
        state.sidePanel = ev.panel || 'none';
        renderSidePanel();
        if (state.sidePanel === 'bookmarks') {
          sendIpc({ cmd: 'list_bookmarks' });
        } else if (state.sidePanel === 'history') {
          sendIpc({ cmd: 'list_history', query: els.historyFilter.value.trim() || null, limit: 150 });
        } else if (state.sidePanel === 'downloads') {
          sendIpc({ cmd: 'list_downloads' });
        } else if (state.sidePanel === 'extensions') {
          sendIpc({ cmd: 'list_extensions' });
        }
        break;

      case 'settings_updated':
        if (ev.settings) {
          state.settings = Object.assign({}, state.settings, ev.settings);
          if (!state.settings.custom_wallpaper_file) {
            state.customWallpaperUrl = null;
          }
        }
        applyAppearance();
        renderToolbar();
        if (state.sidePanel === 'settings') renderSettingsPanel();
        if (state.sidePanel === 'shields') renderShieldsPanel();
        if (state.sidePanel === 'menu') renderZoomUi();
        break;

      case 'zoom_changed': {
        const prevPct = Math.round(Number(state.settings.zoom_percent) || 100);
        const nextPct = Math.max(25, Math.min(500, Math.round(Number(ev.zoom_percent) || 100)));
        state.settings.zoom_percent = nextPct;
        renderZoomUi(prevPct !== nextPct);
        if (nextPct === 100) {
          if (!zoomBarStepPending && state.zoomBarOpen) {
            closeZoomBar();
          }
        } else if (
          prevPct !== nextPct &&
          state.sidePanel !== 'menu' &&
          !state.autocomplete.open &&
          !state.findBarOpen
        ) {
          openZoomBar();
        }
        zoomBarStepPending = false;
        break;
      }

      case 'fullscreen_changed':
        state.isFullscreen = Boolean(ev.is_fullscreen);
        renderZoomUi();
        break;

      case 'downloads_list':
        state.downloads = Array.isArray(ev.downloads) ? ev.downloads : [];
        if (state.sidePanel === 'downloads') renderDownloadsPanel();
        break;

      case 'extensions_list':
        state.extensions = Array.isArray(ev.extensions) ? ev.extensions : [];
        state.webviewExtensionsSupported = Boolean(ev.webview_extensions_supported);
        state.extensionsError = ev.error || null;
        if (state.sidePanel === 'extensions') renderExtensionsPanel();
        break;

      case 'wallpaper_updated':
        if (ev.preset) state.settings.wallpaper_preset = ev.preset;
        state.customWallpaperUrl = isSafeWallpaperUrl(ev.custom_url) ? ev.custom_url.trim() : null;
        if (!state.customWallpaperUrl && state.settings.wallpaper_preset !== 'custom') {
          state.settings.custom_wallpaper_file = null;
        }
        if (typeof ev.dim === 'number') state.settings.wallpaper_dim = ev.dim;
        if (ev.glass_style) state.settings.glass_style = ev.glass_style;
        applyAppearance();
        if (state.settings.wallpaper_preset === 'custom' && state.customWallpaperUrl) {
          showWpStatus('Custom wallpaper applied.', 2200);
        } else {
          showWpStatus('', 0);
        }
        break;

      case 'open_find_bar':
        openFindBar();
        break;

      case 'browsing_data_cleared':
        if (els.browsingDataStatus) {
          if (browsingDataStatusTimer) clearTimeout(browsingDataStatusTimer);
          els.browsingDataStatus.hidden = false;
          setTextIfChanged(els.browsingDataStatus, ev.message || 'Browsing data cleared.');
          browsingDataStatusTimer = setTimeout(() => {
            els.browsingDataStatus.hidden = true;
            browsingDataStatusTimer = null;
          }, 3500);
        }
        break;

      case 'window_state_changed':
        state.isMaximized = Boolean(ev.is_maximized);
        renderThemeAndWindow();
        break;

      case 'focus_omnibox':
        els.omnibox.focus();
        els.omnibox.select();
        break;
    }
  }

  window.__BRAVE_EVENT__ = handleRustEvent;

  /* ==================== USER INTERACTIONS ==================== */

  document.addEventListener('mousedown', (e) => {
    if (state.zoomBarOpen && !e.target.closest('#zoom-bar, #btn-omnibox-zoom')) {
      closeZoomBar();
    }
    if (e.button !== 0) return;
    if (e.target.closest('button, input, select, .tab, .window-controls')) return;
    if (e.target.closest('[data-drag-region]')) {
      sendIpc({ cmd: 'start_window_drag' });
    }
  });

  document.addEventListener('dblclick', (e) => {
    if (e.target.closest('button, input, select, .tab, .window-controls')) return;
    if (e.target.closest('[data-drag-region]')) {
      sendIpc({ cmd: 'toggle_maximize_window' });
    }
  });

  els.tabStrip.addEventListener(
    'wheel',
    (e) => {
      if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
        els.tabStrip.scrollLeft += e.deltaY;
      }
    },
    { passive: true }
  );

  els.btnWinMin.addEventListener('click', () => sendIpc({ cmd: 'minimize_window' }));
  els.btnWinMax.addEventListener('click', () => sendIpc({ cmd: 'toggle_maximize_window' }));
  els.btnWinClose.addEventListener('click', () => sendIpc({ cmd: 'close_window' }));
  els.btnNewTab.addEventListener('click', () => sendIpc({ cmd: 'new_tab', url: null }));
  els.btnPrivateWin.addEventListener('click', () => sendIpc({ cmd: 'new_private_window' }));

  els.btnBack.addEventListener('click', () => sendIpc({ cmd: 'go_back' }));
  els.btnForward.addEventListener('click', () => sendIpc({ cmd: 'go_forward' }));
  els.btnReload.addEventListener('click', () => {
    const tab = getActiveTab();
    if (tab && tab.is_loading) {
      sendIpc({ cmd: 'stop_loading' });
    } else {
      triggerAnimClass(els.iconReload, 'spin-once');
      sendIpc({ cmd: 'reload' });
    }
  });

  els.btnBookmarkStar.addEventListener('click', () => {
    sendIpc({ cmd: 'toggle_current_bookmark' });
  });

  // Eco / Free RAM buttons (Toolbar, Sidebar Rail, Settings)
  els.btnEcoRam.addEventListener('click', triggerSleepInactiveTabs);
  if (els.railBtnEco) els.railBtnEco.addEventListener('click', triggerSleepInactiveTabs);
  els.btnFreeRam.addEventListener('click', triggerSleepInactiveTabs);

  // Brave Right Sidebar Rail actions
  for (const btn of els.railPanelToggles) {
    btn.addEventListener('click', () => togglePanel(btn.dataset.panel));
  }
  if (els.railBtnNewTab) {
    els.railBtnNewTab.addEventListener('click', () => sendIpc({ cmd: 'new_tab', url: null }));
  }
  for (const btn of els.railShortcuts) {
    btn.addEventListener('click', () => {
      const url = btn.dataset.url;
      if (url) sendNavigate(url);
    });
    btn.addEventListener('auxclick', (e) => {
      if (e.button === 1 && btn.dataset.url) {
        e.preventDefault();
        sendIpc({ cmd: 'new_tab', url: btn.dataset.url });
      }
    });
  }

  // Authentic Brave Hamburger Menu actions
  els.menuNewTab.addEventListener('click', () => {
    sendIpc({ cmd: 'new_tab', url: null });
    sendIpc({ cmd: 'toggle_side_panel', panel: 'none' });
  });
  els.menuNewWindow.addEventListener('click', () => {
    sendIpc({ cmd: 'new_window' });
    sendIpc({ cmd: 'toggle_side_panel', panel: 'none' });
  });
  els.menuNewPrivate.addEventListener('click', () => {
    sendIpc({ cmd: 'new_private_window' });
    sendIpc({ cmd: 'toggle_side_panel', panel: 'none' });
  });
  els.menuSidebarOn.addEventListener('click', () => pushSettings({ sidebar_visible: true }));
  els.menuSidebarOff.addEventListener('click', () => pushSettings({ sidebar_visible: false }));
  els.menuHistory.addEventListener('click', () => sendIpc({ cmd: 'toggle_side_panel', panel: 'history' }));
  els.menuBookmarks.addEventListener('click', () => sendIpc({ cmd: 'toggle_side_panel', panel: 'bookmarks' }));
  els.menuDownloads.addEventListener('click', () => sendIpc({ cmd: 'toggle_side_panel', panel: 'downloads' }));
  els.menuExtensions.addEventListener('click', () => sendIpc({ cmd: 'toggle_side_panel', panel: 'extensions' }));
  els.menuDeleteData.addEventListener('click', () => {
    setSettingsTab('privacy');
    sendIpc({ cmd: 'toggle_side_panel', panel: 'settings' });
  });
  els.menuZoomOut.addEventListener('click', () => sendIpc({ cmd: 'set_zoom', delta: -10 }));
  els.menuZoomReset.addEventListener('click', () => sendIpc({ cmd: 'set_zoom', delta: 0 }));
  els.menuZoomIn.addEventListener('click', () => sendIpc({ cmd: 'set_zoom', delta: 10 }));
  els.menuFullscreen.addEventListener('click', () => sendIpc({ cmd: 'toggle_fullscreen' }));
  els.menuPrint.addEventListener('click', () => {
    sendIpc({ cmd: 'toggle_side_panel', panel: 'none' });
    sendIpc({ cmd: 'print_page' });
  });
  els.menuFind.addEventListener('click', () => {
    sendIpc({ cmd: 'toggle_side_panel', panel: 'none' });
    openFindBar();
  });
  els.menuDevtools.addEventListener('click', () => {
    sendIpc({ cmd: 'toggle_side_panel', panel: 'none' });
    sendIpc({ cmd: 'open_dev_tools' });
  });
  els.menuSettings.addEventListener('click', () => {
    setSettingsTab('appearance');
    sendIpc({ cmd: 'toggle_side_panel', panel: 'settings' });
  });
  els.menuExit.addEventListener('click', () => sendIpc({ cmd: 'exit_app' }));

  // Find-in-page bar interactions
  els.findInput.addEventListener('input', () => {
    const q = els.findInput.value;
    if (q) sendIpc({ cmd: 'find_in_page', query: q, forward: true });
    else sendIpc({ cmd: 'stop_find_in_page' });
  });
  els.findInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      const q = els.findInput.value;
      if (q) sendIpc({ cmd: 'find_in_page', query: q, forward: !e.shiftKey });
    } else if (e.key === 'Escape') {
      e.preventDefault();
      closeFindBar();
    }
  });
  els.btnFindNext.addEventListener('click', () => {
    const q = els.findInput.value;
    if (q) sendIpc({ cmd: 'find_in_page', query: q, forward: true });
  });
  els.btnFindPrev.addEventListener('click', () => {
    const q = els.findInput.value;
    if (q) sendIpc({ cmd: 'find_in_page', query: q, forward: false });
  });
  els.btnFindClose.addEventListener('click', closeFindBar);

  // Omnibox Zoom pill & Floating Zoom popover bar interactions
  els.btnOmniboxZoom.addEventListener('click', () => {
    if (state.zoomBarOpen) closeZoomBar();
    else openZoomBar();
  });
  els.btnZoomBarOut.addEventListener('click', () => {
    zoomBarStepPending = true;
    sendIpc({ cmd: 'set_zoom', delta: -10 });
  });
  els.btnZoomBarIn.addEventListener('click', () => {
    zoomBarStepPending = true;
    sendIpc({ cmd: 'set_zoom', delta: 10 });
  });
  els.btnZoomBarReset.addEventListener('click', () => {
    zoomBarStepPending = false;
    sendIpc({ cmd: 'set_zoom', delta: 0 });
    closeZoomBar();
  });
  els.btnZoomBarClose.addEventListener('click', closeZoomBar);

  // Extensions actions
  els.btnLoadUnpacked.addEventListener('click', () => {
    sendIpc({ cmd: 'load_unpacked_extension', path: null });
  });

  // Settings category tabs
  for (const btn of els.settingsTabBtns) {
    btn.addEventListener('click', () => setSettingsTab(btn.dataset.stab));
  }

  // Wallpaper & Appearance actions
  for (const btn of els.wpSwatches) {
    btn.addEventListener('click', () => {
      const preset = btn.dataset.preset;
      if (!preset) return;
      state.settings.wallpaper_preset = preset;
      applyAppearance();
      sendIpc({ cmd: 'set_wallpaper_preset', preset });
    });
  }
  els.btnWpReset.addEventListener('click', () => {
    state.settings.wallpaper_preset = 'aurora';
    state.customWallpaperUrl = null;
    applyAppearance();
    sendIpc({ cmd: 'reset_wallpaper' });
  });
  els.btnWpUpload.addEventListener('click', () => {
    els.wpFileInput.value = '';
    els.wpFileInput.click();
  });
  els.wpFileInput.addEventListener('change', () => {
    const file = els.wpFileInput.files && els.wpFileInput.files[0];
    if (!file) return;
    if (file.type && !['image/png', 'image/jpeg', 'image/webp'].includes(file.type.toLowerCase())) {
      showWpStatus('Please choose a PNG, JPG, or WEBP image.', 3200);
      return;
    }
    if (file.size > MAX_WALLPAPER_UPLOAD_BYTES) {
      showWpStatus('Image must be 8 MB or smaller.', 3200);
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = typeof reader.result === 'string' ? reader.result : '';
      if (!dataUrl) return;
      showWpStatus('Applying custom wallpaper...', 4000);
      sendIpc({ cmd: 'upload_custom_wallpaper', filename: file.name, data_base64: dataUrl });
    };
    reader.onerror = () => {
      showWpStatus('Could not read the selected image file.', 3200);
    };
    reader.readAsDataURL(file);
  });
  els.settingWpDim.addEventListener('input', () => {
    const dim = Math.max(0, Math.min(80, Number(els.settingWpDim.value) || 0));
    state.settings.wallpaper_dim = dim;
    applyAppearance();
  });
  els.settingWpDim.addEventListener('change', () => {
    const dim = Math.max(0, Math.min(80, Number(els.settingWpDim.value) || 0));
    pushSettings({ wallpaper_dim: dim });
  });
  for (const btn of els.glassStyleBtns) {
    btn.addEventListener('click', () => {
      const style = btn.dataset.glass;
      if (style) pushSettings({ glass_style: style });
    });
  }
  els.settingSidebarToggle.addEventListener('click', () => {
    pushSettings({ sidebar_visible: !state.settings.sidebar_visible });
  });

  // Delete Browsing Data (with 2-step confirmation)
  els.btnDeleteBrowsingData.addEventListener('click', () => {
    const clearHistory = Boolean(els.chkClearHistory.checked);
    const clearCache = Boolean(els.chkClearCache.checked);
    const clearCookies = Boolean(els.chkClearCookies.checked);
    if (!clearHistory && !clearCache && !clearCookies) return;

    if (!state.deleteDataArmed) {
      state.deleteDataArmed = true;
      els.btnDeleteBrowsingData.textContent = 'Click again to confirm';
      els.btnDeleteBrowsingData.classList.add('confirming');
      if (deleteDataTimer) clearTimeout(deleteDataTimer);
      deleteDataTimer = setTimeout(() => {
        state.deleteDataArmed = false;
        els.btnDeleteBrowsingData.textContent = 'Clear Selected Data';
        els.btnDeleteBrowsingData.classList.remove('confirming');
      }, 3000);
      return;
    }

    state.deleteDataArmed = false;
    if (deleteDataTimer) clearTimeout(deleteDataTimer);
    els.btnDeleteBrowsingData.textContent = 'Clear Selected Data';
    els.btnDeleteBrowsingData.classList.remove('confirming');
    sendIpc({
      cmd: 'delete_browsing_data',
      clear_history: clearHistory,
      clear_cache: clearCache,
      clear_cookies: clearCookies,
    });
  });

  // Interactive NTP Search Engine Switcher (Google -> Brave -> DuckDuckGo)
  if (els.btnNtpEngineSwitch) {
    els.btnNtpEngineSwitch.addEventListener('click', () => {
      const current = state.settings.search_engine ? state.settings.search_engine.kind : 'google';
      const idx = ENGINE_CYCLE.indexOf(current);
      const nextKind = ENGINE_CYCLE[(idx + 1) % ENGINE_CYCLE.length];
      pushSettings({ search_engine: { kind: nextKind } });
      renderSearchEngineUi();
    });
  }

  // Integrated NTP search, customize button & shortcut modal
  els.ntpSearchForm.addEventListener('submit', (e) => {
    e.preventDefault();
    const input = els.ntpSearchInput.value.trim();
    if (!input) return;
    els.ntpSearchInput.value = '';
    sendNavigate(input);
  });

  els.btnNtpCustomize.addEventListener('click', () => {
    setSettingsTab('appearance');
    togglePanel('settings');
  });

  els.ntpScCancel.addEventListener('click', closeNtpModal);
  els.ntpShortcutModal.addEventListener('click', (e) => {
    if (e.target === els.ntpShortcutModal) closeNtpModal();
  });

  els.ntpShortcutForm.addEventListener('submit', (e) => {
    e.preventDefault();
    const name = els.ntpScName.value.trim().slice(0, 32);
    let url = els.ntpScUrl.value.trim();
    if (!name || !url) return;
    if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(url)) {
      url = `https://${url}`;
    }
    if (!isSafeHttpUrl(url)) return;
    state.ntpShortcuts.push({ name, url });
    saveNtpShortcuts();
    renderNtpShortcuts();
    closeNtpModal();
  });

  function togglePanel(panel) {
    const next = state.sidePanel === panel ? 'none' : panel;
    sendIpc({ cmd: 'toggle_side_panel', panel: next });
  }

  els.btnShields.addEventListener('click', () => togglePanel('shields'));
  els.btnPanelClose.addEventListener('click', () => sendIpc({ cmd: 'toggle_side_panel', panel: 'none' }));
  for (const btn of els.panelToggles) {
    btn.addEventListener('click', () => togglePanel(btn.dataset.panel));
  }

  // Omnibox interactions
  els.omnibox.addEventListener('focus', () => {
    renderOmniboxDisplay('', true);
    els.omnibox.select();
  });

  els.omnibox.addEventListener('blur', () => {
    setTimeout(() => {
      closeAutocomplete();
      renderToolbar();
    }, 100);
  });

  els.omnibox.addEventListener('input', () => {
    const query = els.omnibox.value.trim();
    updateSecurityIcon(query, true);

    if (acDebounceTimer) clearTimeout(acDebounceTimer);
    if (!query) {
      closeAutocomplete();
      return;
    }

    acDebounceTimer = setTimeout(() => {
      sendIpc({ cmd: 'autocomplete_query', query });
    }, 80);
  });

  els.omnibox.addEventListener('keydown', (e) => {
    const items = state.autocomplete.suggestions;

    if (e.key === 'ArrowDown' && state.autocomplete.open && items.length) {
      e.preventDefault();
      state.autocomplete.selectedIndex = (state.autocomplete.selectedIndex + 1) % items.length;
      els.omnibox.value = items[state.autocomplete.selectedIndex].url;
      renderAutocomplete();
      return;
    }

    if (e.key === 'ArrowUp' && state.autocomplete.open && items.length) {
      e.preventDefault();
      state.autocomplete.selectedIndex =
        state.autocomplete.selectedIndex <= 0 ? items.length - 1 : state.autocomplete.selectedIndex - 1;
      els.omnibox.value = items[state.autocomplete.selectedIndex].url;
      renderAutocomplete();
      return;
    }

    if (e.key === 'Escape') {
      e.preventDefault();
      if (state.autocomplete.open) {
        closeAutocomplete();
      } else {
        els.omnibox.blur();
      }
      return;
    }

    if (e.key === 'Enter') {
      e.preventDefault();
      const chosen =
        state.autocomplete.open && state.autocomplete.selectedIndex >= 0
          ? items[state.autocomplete.selectedIndex].url
          : els.omnibox.value.trim();
      closeAutocomplete();
      if (chosen) {
        els.omnibox.blur();
        sendNavigate(chosen);
      }
    }
  });

  // Shields site toggle
  els.btnShieldsToggle.addEventListener('click', () => {
    const tab = getActiveTab();
    const domain = tab ? extractDomain(tab.url) : '';
    if (!domain) return;
    const nextEnabled = !(tab.shields_enabled !== false);
    sendIpc({ cmd: 'toggle_site_shields', domain, enabled: nextEnabled });
  });

  // Bookmarks panel actions
  els.btnBookmarkAdd.addEventListener('click', () => {
    const tab = getActiveTab();
    if (!tab || !tab.url || isNewTabUrl(tab.url) || tab.url.startsWith('brave://')) return;
    const title = els.bookmarkAddTitle.value.trim() || tab.title || tab.url;
    sendIpc({ cmd: 'add_bookmark', title, url: tab.url, folder: null });
  });

  els.bookmarkFilter.addEventListener('input', () => renderBookmarksPanel());

  // History panel actions
  els.historyFilter.addEventListener('input', () => {
    if (historyDebounceTimer) clearTimeout(historyDebounceTimer);
    historyDebounceTimer = setTimeout(() => {
      const q = els.historyFilter.value.trim();
      sendIpc({ cmd: 'list_history', query: q || null, limit: 150 });
    }, 120);
  });

  els.btnHistoryClear.addEventListener('click', () => {
    if (!state.clearHistoryArmed) {
      state.clearHistoryArmed = true;
      els.btnHistoryClear.textContent = 'Confirm?';
      els.btnHistoryClear.classList.add('confirming');
      if (clearConfirmTimer) clearTimeout(clearConfirmTimer);
      clearConfirmTimer = setTimeout(() => {
        state.clearHistoryArmed = false;
        els.btnHistoryClear.textContent = 'Clear';
        els.btnHistoryClear.classList.remove('confirming');
      }, 3000);
      return;
    }

    state.clearHistoryArmed = false;
    if (clearConfirmTimer) clearTimeout(clearConfirmTimer);
    els.btnHistoryClear.textContent = 'Clear';
    els.btnHistoryClear.classList.remove('confirming');
    sendIpc({ cmd: 'clear_history' });
  });

  // Settings panel actions
  function pushSettings(patch) {
    state.settings = Object.assign({}, state.settings, patch);
    renderSettingsPanel();
    sendIpc({ cmd: 'update_settings', settings: state.settings });
  }

  els.settingSearchEngine.addEventListener('change', () => {
    const kind = els.settingSearchEngine.value;
    if (kind === 'custom') {
      els.customSearchWrap.hidden = false;
      els.settingCustomSearch.focus();
      const existing =
        state.settings.search_engine && state.settings.search_engine.kind === 'custom'
          ? state.settings.search_engine.url_template
          : 'https://search.brave.com/search?q={query}';
      els.settingCustomSearch.value = existing || '';
      return;
    }
    els.customSearchWrap.hidden = true;
    pushSettings({ search_engine: { kind } });
  });

  els.btnSaveCustomSearch.addEventListener('click', () => {
    const tpl = els.settingCustomSearch.value.trim();
    if (!tpl) return;
    pushSettings({ search_engine: { kind: 'custom', url_template: tpl } });
  });

  els.settingShieldsDefault.addEventListener('click', () => {
    pushSettings({ shields_enabled_default: !state.settings.shields_enabled_default });
  });

  els.settingHttpsUpgrade.addEventListener('click', () => {
    pushSettings({ https_upgrade_enabled: !state.settings.https_upgrade_enabled });
  });

  els.settingMemorySaver.addEventListener('click', () => {
    pushSettings({ memory_saver_enabled: !state.settings.memory_saver_enabled });
  });

  // Keyboard shortcuts when Chrome UI / integrated NTP has focus
  document.addEventListener('keydown', (e) => {
    const ctrl = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();

    if (e.key === 'Escape' && !els.ntpShortcutModal.hidden) {
      e.preventDefault();
      closeNtpModal();
      return;
    }

    if (e.key === 'Escape' && state.findBarOpen) {
      e.preventDefault();
      closeFindBar();
      return;
    }

    if (e.key === 'Escape' && state.zoomBarOpen) {
      e.preventDefault();
      closeZoomBar();
      return;
    }

    if (ctrl && !e.shiftKey && key === 't') {
      e.preventDefault();
      sendIpc({ cmd: 'new_tab', url: null });
    } else if (ctrl && !e.shiftKey && key === 'w') {
      e.preventDefault();
      const tab = getActiveTab();
      if (tab) sendIpc({ cmd: 'close_tab', tab_id: tab.id });
    } else if (ctrl && e.shiftKey && key === 'n') {
      e.preventDefault();
      sendIpc({ cmd: 'new_private_window' });
    } else if (ctrl && !e.shiftKey && key === 'n') {
      e.preventDefault();
      sendIpc({ cmd: 'new_window' });
    } else if ((ctrl && key === 'l') || (e.altKey && key === 'd')) {
      e.preventDefault();
      els.omnibox.focus();
      els.omnibox.select();
    } else if (ctrl && !e.shiftKey && key === 'f') {
      e.preventDefault();
      openFindBar();
    } else if (ctrl && !e.shiftKey && key === 'j') {
      e.preventDefault();
      togglePanel('downloads');
    } else if (ctrl && !e.shiftKey && key === 'h') {
      e.preventDefault();
      togglePanel('history');
    } else if (ctrl && !e.shiftKey && key === 'p') {
      e.preventDefault();
      sendIpc({ cmd: 'print_page' });
    } else if (ctrl && e.shiftKey && (key === 'delete' || key === 'backspace')) {
      e.preventDefault();
      setSettingsTab('privacy');
      sendIpc({ cmd: 'toggle_side_panel', panel: 'settings' });
    } else if (ctrl && (e.key === '=' || e.key === '+')) {
      e.preventDefault();
      sendIpc({ cmd: 'set_zoom', delta: 10 });
    } else if (ctrl && e.key === '-') {
      e.preventDefault();
      sendIpc({ cmd: 'set_zoom', delta: -10 });
    } else if (ctrl && e.key === '0') {
      e.preventDefault();
      zoomBarStepPending = false;
      sendIpc({ cmd: 'set_zoom', delta: 0 });
      closeZoomBar();
    } else if (e.key === 'F11') {
      e.preventDefault();
      sendIpc({ cmd: 'toggle_fullscreen' });
    } else if (e.key === 'F12' || (ctrl && e.shiftKey && key === 'i')) {
      e.preventDefault();
      sendIpc({ cmd: 'open_dev_tools' });
    } else if (e.key === 'F5' || (ctrl && key === 'r')) {
      e.preventDefault();
      sendIpc({ cmd: 'reload' });
    } else if (ctrl && e.key === 'Tab' && state.tabs.length > 1) {
      e.preventDefault();
      const idx = state.tabs.findIndex((t) => t.id === state.activeTabId);
      const step = e.shiftKey ? -1 : 1;
      const nextIdx = (idx + step + state.tabs.length) % state.tabs.length;
      sendIpc({ cmd: 'select_tab', tab_id: state.tabs[nextIdx].id });
    } else if (e.altKey && e.key === 'ArrowLeft') {
      e.preventDefault();
      sendIpc({ cmd: 'go_back' });
    } else if (e.altKey && e.key === 'ArrowRight') {
      e.preventDefault();
      sendIpc({ cmd: 'go_forward' });
    } else if (e.key === 'Escape' && !state.autocomplete.open && state.sidePanel !== 'none') {
      sendIpc({ cmd: 'toggle_side_panel', panel: 'none' });
    }
  });

  // Delegated pointer-tracked specular glass sheen (0% CPU when pointer is idle)
  document.addEventListener(
    'pointermove',
    (e) => {
      const target = e.target.closest('.glass-sheen');
      if (!target) return;
      const rect = target.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      const mx = (((e.clientX - rect.left) / rect.width) * 100).toFixed(1);
      const my = (((e.clientY - rect.top) / rect.height) * 100).toFixed(1);
      target.style.setProperty('--mx', `${mx}%`);
      target.style.setProperty('--my', `${my}%`);
    },
    { passive: true }
  );

  document.addEventListener('DOMContentLoaded', () => {
    loadNtpShortcuts();
    renderNtpShortcuts();
    applyAppearance();
    renderThemeAndWindow();
    renderSearchEngineUi();
    syncNtpVisibility();
    sendIpc({ cmd: 'ui_ready' });
  });
})();
