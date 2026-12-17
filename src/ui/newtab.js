(() => {
  'use strict';

  const STORAGE_KEY = 'brave_rust_ntp_shortcuts_v1';

  const DEFAULT_SHORTCUTS = [
    { name: 'Brave Search', url: 'https://search.brave.com', color: '#fb542b' },
    { name: 'GitHub', url: 'https://github.com', color: '#2b313e' },
    { name: 'Wikipedia', url: 'https://www.wikipedia.org', color: '#4b5563' },
    { name: 'YouTube', url: 'https://www.youtube.com', color: '#dc2626' },
    { name: 'Rust Docs', url: 'https://doc.rust-lang.org', color: '#b45309' },
    { name: 'MDN Web Docs', url: 'https://developer.mozilla.org', color: '#2563eb' },
  ];

  const PALETTE = ['#fb542b', '#7c3aed', '#2563eb', '#059669', '#d97706', '#db2777', '#0891b2'];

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
    date: $('ntp-date'),
    privateBanner: $('ntp-private-banner'),
    brand: $('ntp-brand'),
    searchForm: $('ntp-search-form'),
    searchInput: $('ntp-search-input'),
    shortcutsGrid: $('shortcuts-grid'),
    footerNote: $('ntp-footer-note'),
    modal: $('shortcut-modal'),
    shortcutForm: $('shortcut-form'),
    scName: $('sc-name'),
    scUrl: $('sc-url'),
    scCancel: $('sc-cancel'),
  };

  function setTextIfChanged(el, value) {
    const str = String(value);
    if (el.textContent !== str) {
      el.textContent = str;
    }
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
        window.location.href = `https://search.brave.com/search?q=${encodeURIComponent(trimmed)}`;
      }
    }
  }

  function formatCount(n) {
    const v = Number(n) || 0;
    if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(2)}M`;
    return v.toLocaleString();
  }

  function formatBandwidth(totalBlocked) {
    // Matches ShieldStats::estimated_bandwidth_saved_bytes (~40 KB per blocked item)
    const bytes = (Number(totalBlocked) || 0) * 40 * 1024;
    if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
    if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
    return `${bytes} B`;
  }

  function formatTimeSaved(totalBlocked) {
    // Matches ShieldStats::estimated_time_saved_ms (~50 ms per blocked item)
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
    els.brand.hidden = state.isPrivate;
    setTextIfChanged(
      els.footerNote,
      state.isPrivate
        ? 'Private Mode · Brave Shields UP · Zero history saved'
        : 'Brave Shields UP · Fast, private, lightweight'
    );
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
    setTextIfChanged(
      els.date,
      now.toLocaleDateString(undefined, {
        weekday: 'long',
        month: 'short',
        day: 'numeric',
      })
    );
  }

  function loadShortcuts() {
    if (state.isPrivate) {
      state.shortcuts = DEFAULT_SHORTCUTS.slice();
      return;
    }
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed) && parsed.length) {
          state.shortcuts = parsed;
          return;
        }
      }
    } catch (_) {
      // Ignore storage restrictions on custom schemes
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

  function pickColor(str) {
    let hash = 0;
    for (let i = 0; i < str.length; i += 1) {
      hash = (hash * 31 + str.charCodeAt(i)) | 0;
    }
    return PALETTE[Math.abs(hash) % PALETTE.length];
  }

  function renderShortcuts() {
    const frag = document.createDocumentFragment();

    state.shortcuts.forEach((sc, idx) => {
      const tile = document.createElement('a');
      tile.className = 'shortcut-tile';
      tile.href = sc.url;
      tile.title = sc.url;

      const avatar = document.createElement('div');
      avatar.className = 'shortcut-avatar';
      avatar.style.background = sc.color || pickColor(sc.name || sc.url);
      avatar.textContent = (sc.name || '?').trim().slice(0, 2).toUpperCase();

      const label = document.createElement('span');
      label.className = 'shortcut-name';
      label.textContent = sc.name;

      tile.append(avatar, label);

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
        navigateTo(sc.url);
      });

      frag.appendChild(tile);
    });

    if (!state.isPrivate && state.shortcuts.length < 12) {
      const addTile = document.createElement('button');
      addTile.type = 'button';
      addTile.className = 'shortcut-tile shortcut-add';
      addTile.setAttribute('aria-label', 'Add top site');

      const avatar = document.createElement('div');
      avatar.className = 'shortcut-avatar';
      avatar.textContent = '+';

      const label = document.createElement('span');
      label.className = 'shortcut-name';
      label.textContent = 'Add site';

      addTile.append(avatar, label);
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

  /* ==================== RUST -> NTP EVENTS ==================== */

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

  /* ==================== EVENTS ==================== */

  els.searchForm.addEventListener('submit', (e) => {
    e.preventDefault();
    navigateTo(els.searchInput.value);
  });

  els.scCancel.addEventListener('click', closeModal);
  els.modal.addEventListener('click', (e) => {
    if (e.target === els.modal) closeModal();
  });

  els.shortcutForm.addEventListener('submit', (e) => {
    e.preventDefault();
    const name = els.scName.value.trim();
    let url = els.scUrl.value.trim();
    if (!name || !url) return;
    if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(url)) {
      url = `https://${url}`;
    }
    state.shortcuts.push({ name, url, color: pickColor(name) });
    saveShortcuts();
    renderShortcuts();
    closeModal();
  });

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !els.modal.hidden) {
      closeModal();
    }
  });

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
