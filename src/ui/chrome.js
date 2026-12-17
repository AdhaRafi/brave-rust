(() => {
  'use strict';

  const NEWTAB_URL = 'brave://newtab';
  const NTP_STORAGE_KEY = 'brave_rust_ntp_shortcuts_v1';

  const DEFAULT_SHORTCUTS = [
    { name: 'Brave Search', url: 'https://search.brave.com', color: '#fb542b' },
    { name: 'GitHub', url: 'https://github.com', color: '#2b313e' },
    { name: 'Wikipedia', url: 'https://www.wikipedia.org', color: '#4b5563' },
    { name: 'YouTube', url: 'https://www.youtube.com', color: '#dc2626' },
    { name: 'Rust Docs', url: 'https://doc.rust-lang.org', color: '#b45309' },
    { name: 'MDN Web Docs', url: 'https://developer.mozilla.org', color: '#2563eb' },
  ];

  const PALETTE = ['#fb542b', '#7c3aed', '#2563eb', '#059669', '#d97706', '#db2777', '#0891b2'];

  const state = {
    windowId: null,
    isPrivate: false,
    isMaximized: false,
    isPortable: false,
    dataDir: '',
    tabs: [],
    activeTabId: null,
    isCurrentBookmarked: false,
    sidePanel: 'none',
    stats: {
      total_blocked: 0,
      ads_blocked: 0,
      trackers_blocked: 0,
      https_upgrades: 0,
    },
    memory: null,
    settings: {
      search_engine: { kind: 'brave' },
      https_upgrade_enabled: true,
      shields_enabled_default: true,
      memory_saver_enabled: true,
      suspend_after_secs: 60,
      unload_after_secs: 300,
      max_loaded_tabs: 4,
    },
    bookmarks: [],
    history: [],
    ntpShortcuts: [],
    ntpVisible: false,
    autocomplete: {
      query: '',
      suggestions: [],
      selectedIndex: -1,
      open: false,
      lastHeightPx: 0,
    },
    clearHistoryArmed: false,
  };

  // DOM node cache for zero-rebuild tab diffing
  const tabNodes = new Map();
  let lastFormattedUrl = null;
  let lastIsMaximized = null;
  let lastMemCounts = '';

  let acDebounceTimer = null;
  let historyDebounceTimer = null;
  let clearConfirmTimer = null;
  let freeRamFeedbackTimer = null;
  let ntpClockTimer = null;

  const $ = (id) => document.getElementById(id);

  const els = {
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
    iconSecInternal: $('icon-sec-internal'),
    iconSecSearch: $('icon-sec-search'),
    omniboxDisplay: $('omnibox-display'),
    omnibox: $('omnibox'),
    btnBookmarkStar: $('btn-bookmark-star'),
    btnShields: $('btn-shields'),
    shieldsBadge: $('shields-badge'),
    btnEcoRam: $('btn-eco-ram'),
    ecoRamText: $('eco-ram-text'),
    btnPrivateWin: $('btn-private-win'),
    panelToggles: Array.from(document.querySelectorAll('.panel-toggle')),
    autocompleteStrip: $('autocomplete-strip'),
    autocompleteList: $('autocomplete-list'),
    // Integrated Zero-WebView NTP
    ntpView: $('ntp-view'),
    ntpBlocked: $('ntp-blocked'),
    ntpBandwidth: $('ntp-bandwidth'),
    ntpTimeSaved: $('ntp-time-saved'),
    ntpClock: $('ntp-clock'),
    ntpDate: $('ntp-date'),
    ntpPrivateBanner: $('ntp-private-banner'),
    ntpBrand: $('ntp-brand'),
    ntpSearchForm: $('ntp-search-form'),
    ntpSearchInput: $('ntp-search-input'),
    ntpShortcutsGrid: $('ntp-shortcuts-grid'),
    ntpFooterNote: $('ntp-footer-note'),
    ntpShortcutModal: $('ntp-shortcut-modal'),
    ntpShortcutForm: $('ntp-shortcut-form'),
    ntpScName: $('ntp-sc-name'),
    ntpScUrl: $('ntp-sc-url'),
    ntpScCancel: $('ntp-sc-cancel'),
    // Side panel
    sidePanel: $('side-panel'),
    panelIcon: $('panel-icon'),
    panelTitle: $('panel-title'),
    btnPanelClose: $('btn-panel-close'),
    viewShields: $('view-shields'),
    viewBookmarks: $('view-bookmarks'),
    viewHistory: $('view-history'),
    viewSettings: $('view-settings'),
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
    settingSearchEngine: $('setting-search-engine'),
    customSearchWrap: $('custom-search-wrap'),
    settingCustomSearch: $('setting-custom-search'),
    btnSaveCustomSearch: $('btn-save-custom-search'),
    settingShieldsDefault: $('setting-shields-default'),
    settingHttpsUpgrade: $('setting-https-upgrade'),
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
    settingsPanel: '<svg class="icon icon-15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.08a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>',
  };

  /* ==================== INTEGRATED ZERO-WEBVIEW NTP ==================== */

  function pickColor(str) {
    let hash = 0;
    for (let i = 0; i < str.length; i += 1) {
      hash = (hash * 31 + str.charCodeAt(i)) | 0;
    }
    return PALETTE[Math.abs(hash) % PALETTE.length];
  }

  function loadNtpShortcuts() {
    if (state.isPrivate) {
      state.ntpShortcuts = DEFAULT_SHORTCUTS.slice();
      return;
    }
    try {
      const raw = localStorage.getItem(NTP_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed) && parsed.length) {
          state.ntpShortcuts = parsed;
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
    setTextIfChanged(
      els.ntpDate,
      now.toLocaleDateString(undefined, {
        weekday: 'long',
        month: 'short',
        day: 'numeric',
      })
    );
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

      const avatar = document.createElement('div');
      avatar.className = 'ntp-tile-avatar';
      avatar.style.background = sc.color || pickColor(sc.name || sc.url);
      avatar.textContent = (sc.name || '?').trim().slice(0, 2).toUpperCase();

      const label = document.createElement('span');
      label.className = 'ntp-tile-name';
      label.textContent = sc.name;

      tile.append(avatar, label);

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
        sendIpc({ cmd: 'navigate', input: sc.url });
      });

      frag.appendChild(tile);
    });

    if (!state.isPrivate && state.ntpShortcuts.length < 12) {
      const addTile = document.createElement('button');
      addTile.type = 'button';
      addTile.className = 'ntp-tile ntp-tile-add';
      addTile.setAttribute('aria-label', 'Add top site');

      const avatar = document.createElement('div');
      avatar.className = 'ntp-tile-avatar';
      avatar.textContent = '+';

      const label = document.createElement('span');
      label.className = 'ntp-tile-name';
      label.textContent = 'Add site';

      addTile.append(avatar, label);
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

  function syncNtpVisibility() {
    const tab = getActiveTab();
    const shouldShow = !tab || isNewTabUrl(tab.url);

    if (shouldShow !== state.ntpVisible) {
      state.ntpVisible = shouldShow;
      els.ntpView.hidden = !shouldShow;

      if (shouldShow) {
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

    if (!els.btnEcoRam.classList.contains('freed')) {
      setTextIfChanged(els.ecoRamText, ws);
    }

    els.btnEcoRam.title =
      `Memory Saver: ${ws} RAM (${priv} private · ${procs} processes · ` +
      `${m.active_tabs} active, ${m.suspended_tabs} suspended, ${m.unloaded_tabs} unloaded) — Click to Free RAM Now`;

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
    setTextIfChanged(els.ecoRamText, 'Freed!');
    setTextIfChanged(els.btnFreeRamLabel, 'RAM Freed!');

    if (freeRamFeedbackTimer) clearTimeout(freeRamFeedbackTimer);
    freeRamFeedbackTimer = setTimeout(() => {
      els.btnEcoRam.classList.remove('freed');
      setTextIfChanged(els.btnFreeRamLabel, 'Free RAM Now');
      if (state.memory) {
        setTextIfChanged(els.ecoRamText, formatMb(state.memory.total_working_set_mb));
      } else {
        setTextIfChanged(els.ecoRamText, 'Eco');
      }
    }, 1500);
  }

  /* ==================== CHROME RENDERING (IN-PLACE PATCHING) ==================== */

  function renderThemeAndWindow() {
    document.body.classList.toggle('private-mode', state.isPrivate);
    els.privatePill.hidden = !state.isPrivate;
    els.historyPrivateBanner.hidden = !state.isPrivate;
    els.ntpPrivateBanner.hidden = !state.isPrivate;
    els.ntpBrand.hidden = state.isPrivate;
    setTextIfChanged(
      els.ntpFooterNote,
      state.isPrivate
        ? 'Private Mode · Brave Shields UP · Zero-WebView New Tab · Zero history saved'
        : 'Brave Shields UP · Zero-WebView New Tab · Fast, private, lightweight'
    );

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

    const favKey = tab.is_loading
      ? 'loading'
      : tab.favicon
        ? `img:${tab.favicon}`
        : isInternal
          ? 'lion'
          : 'globe';
    if (node.lastFavKey !== favKey) {
      node.lastFavKey = favKey;
      if (tab.is_loading) {
        const spinner = document.createElement('span');
        spinner.className = 'tab-spinner';
        node.favWrap.replaceChildren(spinner);
      } else if (tab.favicon) {
        const img = document.createElement('img');
        img.src = tab.favicon;
        img.alt = '';
        img.addEventListener('error', () => {
          node.favWrap.replaceChildren(createSvg(SVGS.globe));
        });
        node.favWrap.replaceChildren(img);
      } else {
        node.favWrap.replaceChildren(createSvg(isInternal ? SVGS.lion : SVGS.globe));
      }
    }
  }

  function renderTabs() {
    const aliveIds = new Set();
    let activeCount = 0;
    let suspendedCount = 0;
    let unloadedCount = 0;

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
      }
      patchTabNode(node, tab, isActive);

      const currentAtIdx = els.tabStrip.children[i];
      if (currentAtIdx !== node.el) {
        els.tabStrip.insertBefore(node.el, currentAtIdx || null);
      }
    }

    for (const [id, node] of tabNodes.entries()) {
      if (!aliveIds.has(id)) {
        node.el.remove();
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
    els.iconSecHttps.hidden = true;
    els.iconSecHttp.hidden = true;
    els.iconSecInternal.hidden = true;
    els.iconSecSearch.hidden = true;
    els.omniboxSecurity.className = 'omnibox-security';

    if (isTyping) {
      els.iconSecSearch.hidden = false;
      els.omniboxSecurity.title = 'Search or navigate';
      return;
    }

    if (!url || url.startsWith('brave://') || url.startsWith('brave-ntp://')) {
      els.iconSecInternal.hidden = false;
      els.omniboxSecurity.classList.add('is-internal');
      els.omniboxSecurity.title = 'Brave Rust internal page';
    } else if (url.startsWith('https://')) {
      els.iconSecHttps.hidden = false;
      els.omniboxSecurity.classList.add('is-https');
      els.omniboxSecurity.title = 'Connection is secure (HTTPS)';
    } else if (url.startsWith('http://')) {
      els.iconSecHttp.hidden = false;
      els.omniboxSecurity.classList.add('is-http');
      els.omniboxSecurity.title = 'Connection is not secure (HTTP)';
    } else {
      els.iconSecSearch.hidden = false;
      els.omniboxSecurity.title = 'Address';
    }
  }

  function renderToolbar() {
    const tab = getActiveTab();
    els.btnBack.disabled = !(tab && tab.can_go_back);
    els.btnForward.disabled = !(tab && tab.can_go_forward);

    const loading = Boolean(tab && tab.is_loading);
    els.iconReload.hidden = loading;
    els.iconStop.hidden = !loading;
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

    const engineKind = state.settings.search_engine ? state.settings.search_engine.kind : 'brave';
    const engineLabel =
      engineKind === 'duck_duck_go'
        ? 'DuckDuckGo'
        : engineKind === 'google'
          ? 'Google'
          : engineKind === 'custom'
            ? 'the web'
            : 'Brave';
    const placeholder = `Search ${engineLabel} or enter a URL`;
    if (els.omnibox.placeholder !== placeholder) {
      els.omnibox.placeholder = placeholder;
    }

    const canBookmark = Boolean(activeUrl && !isNewTabUrl(activeUrl) && !activeUrl.startsWith('brave://'));
    els.btnBookmarkStar.hidden = !canBookmark;
    els.btnBookmarkStar.classList.toggle('bookmarked', state.isCurrentBookmarked);
    els.btnBookmarkStar.setAttribute('aria-pressed', String(state.isCurrentBookmarked));
    els.btnBookmarkStar.title = state.isCurrentBookmarked ? 'Remove bookmark' : 'Bookmark this page';

    const shieldsEnabled = tab ? tab.shields_enabled !== false : true;
    const blockedCount = tab ? Number(tab.shields_blocked) || 0 : 0;
    els.btnShields.classList.toggle('shields-down', !shieldsEnabled);
    els.btnShields.classList.toggle('active', state.sidePanel === 'shields');
    if (blockedCount > 0) {
      els.shieldsBadge.hidden = false;
      setTextIfChanged(els.shieldsBadge, blockedCount > 99 ? '99+' : blockedCount);
    } else {
      els.shieldsBadge.hidden = true;
    }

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

    document.body.classList.toggle('panel-open', isOpen);
    els.sidePanel.hidden = !isOpen;
    els.btnShields.classList.toggle('active', panel === 'shields');

    for (const btn of els.panelToggles) {
      const active = btn.dataset.panel === panel;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-pressed', String(active));
    }

    els.viewShields.hidden = panel !== 'shields';
    els.viewBookmarks.hidden = panel !== 'bookmarks';
    els.viewHistory.hidden = panel !== 'history';
    els.viewSettings.hidden = panel !== 'settings';

    const meta = {
      shields: { title: 'Brave Shields', icon: SVGS.lion },
      bookmarks: { title: 'Bookmarks', icon: SVGS.bookmarkPanel },
      history: { title: 'History', icon: SVGS.historyPanel },
      settings: { title: 'Settings', icon: SVGS.settingsPanel },
    }[panel];

    if (meta) {
      setTextIfChanged(els.panelTitle, meta.title);
      els.panelIcon.replaceChildren(createSvg(meta.icon));
    }

    if (panel === 'shields') renderShieldsPanel();
    if (panel === 'bookmarks') renderBookmarksPanel();
    if (panel === 'history') renderHistoryPanel();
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
        sendIpc({ cmd: 'navigate', input: bm.url });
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
        sendIpc({ cmd: 'navigate', input: entry.url });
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

  function renderSettingsPanel() {
    const s = state.settings;
    const engine = s.search_engine || { kind: 'brave' };
    els.settingSearchEngine.value = engine.kind || 'brave';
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

  function emitAutocompleteHeight(heightPx) {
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
    els.autocompleteStrip.hidden = true;
    els.autocompleteList.replaceChildren();
    els.omnibox.setAttribute('aria-expanded', 'false');
    emitAutocompleteHeight(0);
  }

  function renderAutocomplete() {
    const items = state.autocomplete.suggestions;
    if (!items.length || document.activeElement !== els.omnibox) {
      closeAutocomplete();
      return;
    }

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
        sendIpc({ cmd: 'navigate', input: item.url });
      });

      frag.appendChild(li);
    });

    els.autocompleteList.replaceChildren(frag);
    els.autocompleteStrip.hidden = false;
    els.omnibox.setAttribute('aria-expanded', 'true');
    state.autocomplete.open = true;

    const measuredHeight = Math.ceil(els.autocompleteStrip.getBoundingClientRect().height);
    emitAutocompleteHeight(measuredHeight || items.length * 36 + 14);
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
        state.settings = ev.settings || state.settings;
        state.isPortable = Boolean(ev.is_portable);
        state.dataDir = ev.data_dir || '';
        state.isCurrentBookmarked = Boolean(ev.is_current_bookmarked);
        loadNtpShortcuts();
        renderNtpShortcuts();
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
        }
        break;

      case 'settings_updated':
        if (ev.settings) state.settings = ev.settings;
        renderToolbar();
        if (state.sidePanel === 'settings') renderSettingsPanel();
        if (state.sidePanel === 'shields') renderShieldsPanel();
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
    sendIpc({ cmd: tab && tab.is_loading ? 'stop_loading' : 'reload' });
  });

  els.btnBookmarkStar.addEventListener('click', () => {
    sendIpc({ cmd: 'toggle_current_bookmark' });
  });

  // Eco / Free RAM buttons
  els.btnEcoRam.addEventListener('click', triggerSleepInactiveTabs);
  els.btnFreeRam.addEventListener('click', triggerSleepInactiveTabs);

  // Integrated NTP search & shortcut modal
  els.ntpSearchForm.addEventListener('submit', (e) => {
    e.preventDefault();
    const input = els.ntpSearchInput.value.trim();
    if (!input) return;
    els.ntpSearchInput.value = '';
    sendIpc({ cmd: 'navigate', input });
  });

  els.ntpScCancel.addEventListener('click', closeNtpModal);
  els.ntpShortcutModal.addEventListener('click', (e) => {
    if (e.target === els.ntpShortcutModal) closeNtpModal();
  });

  els.ntpShortcutForm.addEventListener('submit', (e) => {
    e.preventDefault();
    const name = els.ntpScName.value.trim();
    let url = els.ntpScUrl.value.trim();
    if (!name || !url) return;
    if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(url)) {
      url = `https://${url}`;
    }
    state.ntpShortcuts.push({ name, url, color: pickColor(name) });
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
        sendIpc({ cmd: 'navigate', input: chosen });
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

  document.addEventListener('DOMContentLoaded', () => {
    loadNtpShortcuts();
    renderNtpShortcuts();
    renderThemeAndWindow();
    syncNtpVisibility();
    sendIpc({ cmd: 'ui_ready' });
  });
})();
