(() => {
  'use strict';

  const STORAGE_KEY = 'brave_rust_ntp_shortcuts_v2';

  const DEFAULT_SHORTCUTS = [
    { name: 'Google', url: 'https://www.google.com', icon: 'google' },
    { name: 'YouTube', url: 'https://www.youtube.com', icon: 'youtube' },
    { name: 'GitHub', url: 'https://github.com', icon: 'github' },
    { name: 'Brave Search', url: 'https://search.brave.com', icon: 'brave' },
    { name: 'Wikipedia', url: 'https://www.wikipedia.org', icon: 'wikipedia' },
    { name: 'Rust Docs', url: 'https://doc.rust-lang.org', icon: 'rust' },
  ];

  const BRAND_ICONS = {
    google: '<svg class="tile-icon" viewBox="0 0 24 24" aria-hidden="true"><use href="#ntp-google-symbol"/></svg>',
    brave: '<svg class="tile-icon tile-icon-lion" viewBox="0 0 256 300" aria-hidden="true"><use href="#ntp-lion-symbol"/></svg>',
    github: '<svg class="tile-icon" viewBox="0 0 24 24" fill="#f0f6fc" aria-hidden="true"><path d="M12 1.8A10.2 10.2 0 0 0 8.77 21.7c.51.09.7-.22.7-.49v-1.73c-2.84.62-3.44-1.37-3.44-1.37-.46-1.18-1.13-1.49-1.13-1.49-.93-.63.07-.62.07-.62 1.03.07 1.57 1.05 1.57 1.05.91 1.56 2.39 1.11 2.97.85.09-.66.36-1.11.65-1.37-2.27-.26-4.65-1.13-4.65-5.04 0-1.11.4-2.02 1.05-2.73-.11-.26-.46-1.3.1-2.7 0 0 .86-.27 2.81 1.05a9.7 9.7 0 0 1 5.12 0c1.95-1.32 2.81-1.05 2.81-1.05.56 1.4.21 2.44.1 2.7.65.71 1.05 1.62 1.05 2.73 0 3.92-2.39 4.78-4.66 5.03.37.32.7.94.7 1.9v2.82c0 .27.19.59.71.49A10.2 10.2 0 0 0 12 1.8z"/></svg>',
    wikipedia: '<span class="tile-wiki" aria-hidden="true">W</span>',
    youtube: '<svg class="tile-icon" viewBox="0 0 28 20" aria-hidden="true"><rect width="28" height="20" rx="5.5" fill="#FF0000"/><polygon points="11.2,5.6 19.2,10 11.2,14.4" fill="#FFFFFF"/></svg>',
    rust: '<svg class="tile-icon" viewBox="0 0 24 24" fill="none" stroke="#f97316" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="7.5"/><circle cx="12" cy="12" r="2.8" fill="#f97316" stroke="none"/><path d="M12 1.8v2.4M12 19.8v2.4M1.8 12h2.4M19.8 12h2.4M4.8 4.8l1.7 1.7M17.5 17.5l1.7 1.7M19.2 4.8l-1.7 1.7M6.5 17.5l-1.7 1.7"/></svg>',
    mdn: '<svg class="tile-icon" viewBox="0 0 24 24" fill="none" stroke="#60a5fa" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 5.5A2.5 2.5 0 0 1 4.5 3H11a2 2 0 0 1 2 2v15.5a1.5 1.5 0 0 0-1.5-1.5H4.5A2.5 2.5 0 0 0 2 21V5.5z"/><path d="M22 5.5A2.5 2.5 0 0 0 19.5 3H13a2 2 0 0 0-2 2v15.5a1.5 1.5 0 0 1 1.5-1.5h7a2.5 2.5 0 0 1 2.5 2V5.5z"/></svg>',
    default: '<svg class="tile-icon" viewBox="0 0 24 24" fill="none" stroke="#a1a4b3" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><line x1="3" y1="12" x2="21" y2="12"/><path d="M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg>',
  };

  const init = window.__NEWTAB_INIT__ || {};
  const state = {
    isPrivate: Boolean(init.is_private),
    stats: init.stats || {
      total_blocked: 0,
      ads_blocked: 0,
      trackers_blocked: 0,
      https_upgrades: 0,
    },
    shortcuts: [],
  };

  const $ = (id) => document.getElementById(id);

  const els = {
    blocked: $('ntp-blocked'),
    bandwidth: $('ntp-bandwidth'),
    timeSaved: $('ntp-time-saved'),
    clock: $('ntp-clock'),
    privateBanner: $('ntp-private-banner'),
    searchForm: $('ntp-search-form'),
    searchInput: $('ntp-search-input'),
    shortcutsGrid: $('shortcuts-grid'),
    btnCustomize: $('btn-ntp-customize'),
    modal: $('shortcut-modal'),
    shortcutForm: $('shortcut-form'),
    scName: $('sc-name'),
    scUrl: $('sc-url'),
    scCancel: $('sc-cancel'),
  };

  function setTextIfChanged(el, value) {
    const str = String(value);
    if (el && el.textContent !== str) {
      el.textContent = str;
    }
  }

  function createSvg(svgHtml) {
    const template = document.createElement('template');
    template.innerHTML = svgHtml.trim();
    return template.content.firstChild;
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

  function sendIpc(cmd) {
    try {
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage(JSON.stringify(cmd));
        return true;
      }
    } catch (err) {
      console.error('NTP IPC failed:', err);
    }
    return false;
  }

  function navigateTo(input) {
    const trimmed = (input || '').trim();
    if (!trimmed) return;
    if (!sendIpc({ cmd: 'navigate', input: trimmed })) {
      if (/^https?:\/\//i.test(trimmed)) {
        window.location.href = trimmed;
      } else {
        window.location.href = `https://www.google.com/search?q=${encodeURIComponent(trimmed)}`;
      }
    }
  }

  function formatCount(n) {
    const v = Number(n) || 0;
    if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(2)}M`;
    return v.toLocaleString();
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

  function renderTheme() {
    document.body.classList.toggle('private-mode', state.isPrivate);
    els.privateBanner.hidden = !state.isPrivate;
  }

  function renderStats() {
    const total = Number(state.stats.total_blocked) || 0;
    setTextIfChanged(els.blocked, formatCount(total));
    setTextIfChanged(els.bandwidth, formatBandwidth(total));
    setTextIfChanged(els.timeSaved, formatTimeSaved(total));
  }

  function renderClock() {
    const now = new Date();
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    setTextIfChanged(els.clock, `${hh}:${mm}`);
  }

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

  function loadShortcuts() {
    if (state.isPrivate) {
      state.shortcuts = DEFAULT_SHORTCUTS.slice();
      return;
    }
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (raw) {
        const cleaned = sanitizeShortcuts(JSON.parse(raw));
        if (cleaned.length) {
          state.shortcuts = cleaned;
          return;
        }
      }
    } catch (_) {
      // Ignore storage restrictions
    }
    state.shortcuts = DEFAULT_SHORTCUTS.slice();
  }

  function saveShortcuts() {
    if (state.isPrivate) return;
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(state.shortcuts));
    } catch (_) {
      // Ignore storage restrictions
    }
  }

  function renderShortcuts() {
    const frag = document.createDocumentFragment();

    state.shortcuts.forEach((sc, idx) => {
      const tile = document.createElement('a');
      tile.className = 'shortcut-tile';
      tile.href = sc.url;
      tile.title = sc.url;

      const box = document.createElement('div');
      box.className = 'shortcut-box glass-sheen';
      const iconKey = detectShortcutIcon(sc);
      box.appendChild(createSvg(BRAND_ICONS[iconKey] || BRAND_ICONS.default));

      const label = document.createElement('span');
      label.className = 'shortcut-name';
      label.textContent = sc.name;

      tile.append(box, label);

      if (!state.isPrivate) {
        const rm = document.createElement('button');
        rm.type = 'button';
        rm.className = 'shortcut-remove';
        rm.title = 'Remove shortcut';
        rm.setAttribute('aria-label', `Remove ${sc.name}`);
        rm.textContent = '×';
        rm.addEventListener('click', (e) => {
          e.preventDefault();
          e.stopPropagation();
          state.shortcuts.splice(idx, 1);
          saveShortcuts();
          renderShortcuts();
        });
        tile.appendChild(rm);
      }

      tile.addEventListener('click', (e) => {
        e.preventDefault();
        if (isSafeHttpUrl(sc.url)) {
          navigateTo(sc.url);
        }
      });

      frag.appendChild(tile);
    });

    if (!state.isPrivate && state.shortcuts.length < 12) {
      const addTile = document.createElement('button');
      addTile.type = 'button';
      addTile.className = 'shortcut-tile shortcut-add';
      addTile.setAttribute('aria-label', 'Add top site');

      const box = document.createElement('div');
      box.className = 'shortcut-box glass-sheen';
      box.textContent = '+';

      const label = document.createElement('span');
      label.className = 'shortcut-name';
      label.textContent = 'Add site';

      addTile.append(box, label);
      addTile.addEventListener('click', openModal);
      frag.appendChild(addTile);
    }

    els.shortcutsGrid.replaceChildren(frag);
  }

  function openModal() {
    els.scName.value = '';
    els.scUrl.value = '';
    els.modal.hidden = false;
    els.scName.focus();
  }

  function closeModal() {
    els.modal.hidden = true;
  }

  window.__BRAVE_EVENT__ = function handleEvent(raw) {
    const ev = typeof raw === 'string' ? JSON.parse(raw) : raw;
    if (!ev || !ev.event) return;

    if (ev.event === 'init_state') {
      if (typeof ev.is_private === 'boolean') {
        state.isPrivate = ev.is_private;
        renderTheme();
      }
      if (ev.stats) {
        state.stats = ev.stats;
        renderStats();
      }
    } else if (ev.event === 'stats_updated' || ev.event === 'shields_updated') {
      if (ev.stats) {
        state.stats = ev.stats;
        renderStats();
      }
    }
  };

  els.searchForm.addEventListener('submit', (e) => {
    e.preventDefault();
    navigateTo(els.searchInput.value);
  });

  if (els.btnCustomize) {
    els.btnCustomize.addEventListener('click', () => {
      sendIpc({ cmd: 'toggle_side_panel', panel: 'settings' });
    });
  }

  els.scCancel.addEventListener('click', closeModal);
  els.modal.addEventListener('click', (e) => {
    if (e.target === els.modal) closeModal();
  });

  els.shortcutForm.addEventListener('submit', (e) => {
    e.preventDefault();
    const name = els.scName.value.trim().slice(0, 32);
    let url = els.scUrl.value.trim();
    if (!name || !url) return;
    if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(url)) {
      url = `https://${url}`;
    }
    if (!isSafeHttpUrl(url)) return;
    state.shortcuts.push({ name, url });
    saveShortcuts();
    renderShortcuts();
    closeModal();
  });

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !els.modal.hidden) {
      closeModal();
    }
  });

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
    renderTheme();
    renderStats();
    renderClock();
    setInterval(renderClock, 15_000);
    loadShortcuts();
    renderShortcuts();
    sendIpc({ cmd: 'ntp_ready' });
  });
})();
