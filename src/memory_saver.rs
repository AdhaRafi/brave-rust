//! Hybrid Pintar Tab Sleeping policy (`MemorySaver`).
//!
//! Pure scheduling/policy engine with zero Win32/WebView2 coupling so `app.rs`
//! can drive it cleanly from a periodic timer tick:
//! - Active tabs, audible tabs, pinned tabs, and internal (`brave://`) tabs are
//!   never slept.
//! - Internal (`brave://newtab`, etc.) tabs hold zero Content WebViews and do
//!   not count against the live content WebView cap.
//! - Background tabs idle for > 60 seconds transition `Active -> Suspended`
//!   (corresponding to WebView2 `TrySuspend`, preserving DOM/scroll state).
//! - Background tabs idle for > 5 minutes (300s), OR least-recently-used
//!   background tabs when total live content tabs exceed 4, transition to
//!   `Unloaded` (full WebView teardown = 0 MB while retaining URL/title metadata).
//! - [`MemorySaver::force_unload_inactive`] enables one-click "Free RAM Now".

use std::time::{Duration, Instant};

use crate::types::{AppSettings, TabId, TabSleepState};

/// Default idle duration before suspending a background tab (60 seconds).
pub const DEFAULT_SUSPEND_AFTER: Duration = Duration::from_secs(60);

/// Default idle duration before fully unloading a background tab (5 minutes).
pub const DEFAULT_UNLOAD_AFTER: Duration = Duration::from_secs(5 * 60);

/// Default maximum number of live (non-unloaded) content WebView tabs before LRU eviction kicks in.
pub const DEFAULT_MAX_LIVE_TABS: usize = 4;

/// Configuration thresholds for [`MemorySaver`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemorySaverConfig {
    pub suspend_after: Duration,
    pub unload_after: Duration,
    pub max_live_tabs: usize,
}

impl Default for MemorySaverConfig {
    fn default() -> Self {
        Self {
            suspend_after: DEFAULT_SUSPEND_AFTER,
            unload_after: DEFAULT_UNLOAD_AFTER,
            max_live_tabs: DEFAULT_MAX_LIVE_TABS,
        }
    }
}

/// Snapshot of a single tab's activity and state passed into [`MemorySaver::evaluate`].
#[derive(Debug, Clone)]
pub struct TabActivity {
    pub id: TabId,
    pub url: String,
    pub state: TabSleepState,
    pub last_active: Instant,
    pub is_active: bool,
    pub is_audible: bool,
    pub is_pinned: bool,
}

/// Action recommended by [`MemorySaver::evaluate`] for `app.rs` to execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepAction {
    /// Soft-suspend the tab's WebView (e.g. WebView2 `TrySuspend`).
    Suspend(TabId),
    /// Fully tear down the tab's WebView while keeping tab metadata in memory.
    Unload(TabId),
}

/// Stateless/configurable Hybrid Pintar tab-sleeping scheduler.
#[derive(Debug, Clone)]
pub struct MemorySaver {
    config: MemorySaverConfig,
    enabled: bool,
}

impl Default for MemorySaver {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySaver {
    /// Create a new `MemorySaver` with the aggressive-smart Hybrid Pintar
    /// thresholds (60s suspend, 5m unload, max 4 live content WebViews).
    pub fn new() -> Self {
        Self {
            config: MemorySaverConfig::default(),
            enabled: true,
        }
    }

    /// Create a `MemorySaver` with custom thresholds.
    pub fn with_config(config: MemorySaverConfig) -> Self {
        Self {
            config,
            enabled: true,
        }
    }

    /// Create a `MemorySaver` initialized from persisted [`AppSettings`].
    pub fn from_settings(settings: &AppSettings) -> Self {
        let mut saver = Self::new();
        saver.apply_settings(settings);
        saver
    }

    /// Synchronize thresholds and enabled state from [`AppSettings`].
    pub fn apply_settings(&mut self, settings: &AppSettings) {
        self.enabled = settings.memory_saver_enabled;
        self.config = MemorySaverConfig {
            suspend_after: Duration::from_secs(settings.suspend_after_secs),
            unload_after: Duration::from_secs(settings.unload_after_secs),
            max_live_tabs: settings.max_loaded_tabs.max(1),
        };
    }

    pub fn config(&self) -> MemorySaverConfig {
        self.config
    }

    pub fn set_config(&mut self, config: MemorySaverConfig) {
        self.config = config;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Returns `true` if a tab is exempt from both suspension and unloading.
    pub fn is_protected(tab: &TabActivity) -> bool {
        tab.is_active || tab.is_audible || tab.is_pinned || is_internal_url(&tab.url)
    }

    /// Count `(active, suspended, unloaded)` tabs across `tabs`.
    pub fn count_states(tabs: &[TabActivity]) -> (u32, u32, u32) {
        let mut active = 0u32;
        let mut suspended = 0u32;
        let mut unloaded = 0u32;
        for tab in tabs {
            match tab.state {
                TabSleepState::Active => active += 1,
                TabSleepState::Suspended => suspended += 1,
                TabSleepState::Unloaded => unloaded += 1,
            }
        }
        (active, suspended, unloaded)
    }

    /// Immediately unload every inactive, unprotected background tab currently
    /// `Active` or `Suspended` (powers the one-click "Free RAM Now" button).
    ///
    /// Runs even when automatic timed sleeping is disabled, while still
    /// protecting active, audible, pinned, and internal (`brave://`) tabs.
    /// Zero allocations when no tabs qualify.
    pub fn force_unload_inactive(&self, tabs: &[TabActivity]) -> Vec<SleepAction> {
        let count = tabs
            .iter()
            .filter(|t| t.state != TabSleepState::Unloaded && !Self::is_protected(t))
            .count();
        if count == 0 {
            return Vec::new();
        }

        let mut actions = Vec::with_capacity(count);
        for tab in tabs {
            if tab.state != TabSleepState::Unloaded && !Self::is_protected(tab) {
                actions.push(SleepAction::Unload(tab.id));
            }
        }
        actions
    }

    /// Evaluate all tabs at timestamp `now` and return the sleep actions to run.
    ///
    /// Guarantees:
    /// - Zero heap allocations when no tabs need sleep actions (the common tick path).
    /// - Zero sorting unless live content tabs exceed `max_live_tabs`.
    /// - Protected tabs (active, audible, pinned, or internal `brave://` URLs)
    ///   never appear in the returned actions.
    /// - Internal (`brave://`, `brave-ntp://`, `chrome-ui://`) zero-WebView tabs
    ///   do not consume the `max_live_tabs` content WebView budget.
    /// - Already-`Unloaded` tabs never appear in the returned actions.
    /// - Already-`Suspended` tabs are never issued a duplicate `Suspend`.
    /// - A tab never receives both `Suspend` and `Unload` in the same evaluation.
    pub fn evaluate(&mut self, now: Instant, tabs: &[TabActivity]) -> Vec<SleepAction> {
        if !self.enabled || tabs.is_empty() {
            return Vec::new();
        }

        // Fast Pass 1 (zero heap allocations): count live content WebView tabs
        // and time-based triggers.
        let mut live_count: usize = 0;
        let mut time_unload_count: usize = 0;
        let mut time_suspend_count: usize = 0;

        for tab in tabs {
            if tab.state == TabSleepState::Unloaded || is_internal_url(&tab.url) {
                continue;
            }
            live_count += 1;

            if Self::is_protected(tab) {
                continue;
            }

            let idle = now.saturating_duration_since(tab.last_active);
            if idle > self.config.unload_after {
                time_unload_count += 1;
            } else if idle > self.config.suspend_after && tab.state == TabSleepState::Active {
                time_suspend_count += 1;
            }
        }

        let remaining_live = live_count.saturating_sub(time_unload_count);
        let excess = remaining_live.saturating_sub(self.config.max_live_tabs);

        // Common no-op tick: zero allocations, zero sorting.
        if time_unload_count == 0 && time_suspend_count == 0 && excess == 0 {
            return Vec::new();
        }

        // Fast path when no LRU eviction is required: emit time-based actions directly
        // without allocating any intermediate candidate Vec or sorting.
        if excess == 0 {
            let mut actions = Vec::with_capacity(time_unload_count + time_suspend_count);
            for tab in tabs {
                if tab.state == TabSleepState::Unloaded || Self::is_protected(tab) {
                    continue;
                }
                let idle = now.saturating_duration_since(tab.last_active);
                if idle > self.config.unload_after {
                    actions.push(SleepAction::Unload(tab.id));
                } else if idle > self.config.suspend_after && tab.state == TabSleepState::Active {
                    actions.push(SleepAction::Suspend(tab.id));
                }
            }
            return actions;
        }

        // Pass 2 (only when remaining_live > max_live_tabs): track per-index action
        // and select least-recently-used unprotected background tabs to unload.
        let mut planned: Vec<Option<SleepAction>> = vec![None; tabs.len()];
        let mut lru_candidates: Vec<(Instant, u64, usize)> = Vec::new();

        for (idx, tab) in tabs.iter().enumerate() {
            if tab.state == TabSleepState::Unloaded || Self::is_protected(tab) {
                continue;
            }
            let idle = now.saturating_duration_since(tab.last_active);
            if idle > self.config.unload_after {
                planned[idx] = Some(SleepAction::Unload(tab.id));
            } else {
                if idle > self.config.suspend_after && tab.state == TabSleepState::Active {
                    planned[idx] = Some(SleepAction::Suspend(tab.id));
                }
                lru_candidates.push((tab.last_active, tab.id.0, idx));
            }
        }

        // Evict least-recently-used first; deterministic tie-breaker by TabId.
        lru_candidates.sort_unstable_by_key(|&(last_active, id, _)| (last_active, id));
        for &(_, _, idx) in lru_candidates.iter().take(excess) {
            planned[idx] = Some(SleepAction::Unload(tabs[idx].id));
        }

        planned.into_iter().flatten().collect()
    }
}

/// Returns `true` for internal browser pages that must stay responsive and never sleep.
pub fn is_internal_url(url: &str) -> bool {
    let trimmed = url.trim();
    starts_with_ignore_ascii_case(trimmed, "brave://")
        || starts_with_ignore_ascii_case(trimmed, "brave-ntp://")
        || starts_with_ignore_ascii_case(trimmed, "chrome-ui://")
}

fn starts_with_ignore_ascii_case(haystack: &str, prefix: &str) -> bool {
    haystack
        .get(..prefix.len())
        .map(|head| head.eq_ignore_ascii_case(prefix))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tab(
        id: u64,
        url: &str,
        state: TabSleepState,
        last_active: Instant,
        is_active: bool,
        is_audible: bool,
        is_pinned: bool,
    ) -> TabActivity {
        TabActivity {
            id: TabId(id),
            url: url.to_string(),
            state,
            last_active,
            is_active,
            is_audible,
            is_pinned,
        }
    }

    #[test]
    fn active_audible_pinned_and_internal_tabs_are_never_slept() {
        let mut saver = MemorySaver::new();
        let t0 = Instant::now();
        let now = t0 + Duration::from_secs(60 * 60); // 1 hour idle

        let tabs = vec![
            make_tab(1, "https://example.com", TabSleepState::Active, t0, true, false, false),
            make_tab(2, "https://music.example.com", TabSleepState::Active, t0, false, true, false),
            make_tab(3, "https://mail.example.com", TabSleepState::Active, t0, false, false, true),
            make_tab(4, "brave://newtab", TabSleepState::Active, t0, false, false, false),
            make_tab(5, "BRAVE://settings", TabSleepState::Active, t0, false, false, false),
            make_tab(6, "brave-ntp://newtab/index.html", TabSleepState::Active, t0, false, false, false),
        ];

        let actions = saver.evaluate(now, &tabs);
        assert!(actions.is_empty(), "protected tabs must never sleep: {actions:?}");
    }

    #[test]
    fn suspends_after_sixty_seconds_idle() {
        let mut saver = MemorySaver::new();
        let t0 = Instant::now();

        let tabs = vec![
            make_tab(1, "https://active.example", TabSleepState::Active, t0, true, false, false),
            make_tab(2, "https://bg.example", TabSleepState::Active, t0, false, false, false),
        ];

        // Exactly 60 seconds: not yet > 60s.
        assert!(saver.evaluate(t0 + Duration::from_secs(60), &tabs).is_empty());

        // 60s + 1s: transitions Active -> Suspended.
        let actions = saver.evaluate(t0 + Duration::from_secs(61), &tabs);
        assert_eq!(actions, vec![SleepAction::Suspend(TabId(2))]);

        // Once already Suspended, do not emit duplicate Suspend while <= 300s.
        let suspended_tabs = vec![
            make_tab(1, "https://active.example", TabSleepState::Active, t0, true, false, false),
            make_tab(2, "https://bg.example", TabSleepState::Suspended, t0, false, false, false),
        ];
        assert!(saver.evaluate(t0 + Duration::from_secs(180), &suspended_tabs).is_empty());
    }

    #[test]
    fn unloads_after_five_minutes_idle() {
        let mut saver = MemorySaver::new();
        let t0 = Instant::now();

        let tabs = vec![
            make_tab(1, "https://active.example", TabSleepState::Active, t0, true, false, false),
            make_tab(2, "https://suspended.example", TabSleepState::Suspended, t0, false, false, false),
            make_tab(3, "https://long-active.example", TabSleepState::Active, t0, false, false, false),
            make_tab(4, "https://already-unloaded.example", TabSleepState::Unloaded, t0, false, false, false),
        ];

        // At exactly 5m (300s), suspended stays suspended, active background suspends.
        let actions_5m = saver.evaluate(t0 + Duration::from_secs(300), &tabs);
        assert_eq!(actions_5m, vec![SleepAction::Suspend(TabId(3))]);

        // Past 5m (301s): both Suspended and Active background tabs unload; Unloaded is untouched.
        let actions_over = saver.evaluate(t0 + Duration::from_secs(301), &tabs);
        assert_eq!(
            actions_over,
            vec![SleepAction::Unload(TabId(2)), SleepAction::Unload(TabId(3))]
        );
    }

    #[test]
    fn evicts_lru_background_tabs_when_live_content_tabs_exceed_four() {
        let mut saver = MemorySaver::new();
        let base = Instant::now();
        let now = base + Duration::from_secs(30); // All < 60s idle

        // 6 live content tabs:
        // - Tab 1: active (oldest timestamp, protected)
        // - Tab 2: audible (2nd oldest, protected)
        // - Tabs 3..=6: 4 normal background tabs with increasing last_active
        // Plus Tab 7 already Unloaded and Tabs 8..=9 `brave://newtab` (0 WebView -> don't count).
        let mut tabs = vec![
            make_tab(1, "https://t1.example", TabSleepState::Active, base, true, false, false),
            make_tab(2, "https://t2.example", TabSleepState::Active, base + Duration::from_secs(1), false, true, false),
        ];
        for i in 3..=6u64 {
            tabs.push(make_tab(
                i,
                &format!("https://t{i}.example"),
                TabSleepState::Active,
                base + Duration::from_secs(i),
                false,
                false,
                false,
            ));
        }
        tabs.push(make_tab(7, "https://t7.example", TabSleepState::Unloaded, base, false, false, false));
        tabs.push(make_tab(8, "brave://newtab", TabSleepState::Active, base, false, false, false));
        tabs.push(make_tab(9, "brave://newtab", TabSleepState::Active, base, false, false, false));

        // 6 live content tabs -> excess is 2 (6 - 4) -> evict 2 oldest unprotected: Tab 3 and Tab 4.
        let actions = saver.evaluate(now, &tabs);
        assert_eq!(
            actions,
            vec![SleepAction::Unload(TabId(3)), SleepAction::Unload(TabId(4))]
        );
    }

    #[test]
    fn lru_eviction_upgrades_pending_suspend_to_unload_without_duplicates() {
        let mut saver = MemorySaver::new();
        let base = Instant::now();
        // Tab 2 is idle 90s (would suspend), others idle 10s; total 5 live content tabs -> excess 1.
        let now = base + Duration::from_secs(90);

        let mut tabs = vec![
            make_tab(1, "https://active.example", TabSleepState::Active, now, true, false, false),
            make_tab(2, "https://oldest-bg.example", TabSleepState::Active, base, false, false, false),
        ];
        for i in 3..=5u64 {
            tabs.push(make_tab(
                i,
                &format!("https://t{i}.example"),
                TabSleepState::Active,
                now - Duration::from_secs(10),
                false,
                false,
                false,
            ));
        }

        let actions = saver.evaluate(now, &tabs);
        assert_eq!(actions, vec![SleepAction::Unload(TabId(2))]);
    }

    #[test]
    fn force_unload_inactive_and_count_states_work() {
        let mut saver = MemorySaver::new();
        // Even when auto-sleep is disabled, manual "Free RAM Now" unloads inactive background tabs.
        saver.set_enabled(false);
        let now = Instant::now();

        let tabs = vec![
            make_tab(1, "https://active.example", TabSleepState::Active, now, true, false, false),
            make_tab(2, "https://audible.example", TabSleepState::Active, now, false, true, false),
            make_tab(3, "https://pinned.example", TabSleepState::Active, now, false, false, true),
            make_tab(4, "brave://newtab", TabSleepState::Active, now, false, false, false),
            make_tab(5, "https://bg-active.example", TabSleepState::Active, now, false, false, false),
            make_tab(6, "https://bg-suspended.example", TabSleepState::Suspended, now, false, false, false),
            make_tab(7, "https://bg-unloaded.example", TabSleepState::Unloaded, now, false, false, false),
        ];

        assert_eq!(MemorySaver::count_states(&tabs), (5, 1, 1));
        assert_eq!(
            saver.force_unload_inactive(&tabs),
            vec![SleepAction::Unload(TabId(5)), SleepAction::Unload(TabId(6))]
        );

        // Zero allocations when only protected/unloaded tabs remain.
        let protected_only = vec![tabs[0].clone(), tabs[1].clone(), tabs[6].clone()];
        let empty = saver.force_unload_inactive(&protected_only);
        assert!(empty.is_empty());
        assert_eq!(empty.capacity(), 0);
    }

    #[test]
    fn disabled_memory_saver_emits_no_actions() {
        let mut saver = MemorySaver::new();
        saver.set_enabled(false);
        let t0 = Instant::now();
        let tabs = vec![make_tab(
            1,
            "https://bg.example",
            TabSleepState::Active,
            t0,
            false,
            false,
            false,
        )];
        assert!(saver.evaluate(t0 + Duration::from_secs(7200), &tabs).is_empty());
    }

    #[test]
    fn from_and_apply_settings_updates_thresholds() {
        // Default AppSettings and MemorySaverConfig stay locked in sync (60s / 300s / 4 live).
        assert_eq!(
            MemorySaver::from_settings(&AppSettings::default()).config(),
            MemorySaverConfig::default()
        );

        let mut settings = AppSettings {
            suspend_after_secs: 60,
            unload_after_secs: 120,
            max_loaded_tabs: 2,
            ..AppSettings::default()
        };

        let mut saver = MemorySaver::from_settings(&settings);
        let t0 = Instant::now();
        let tabs = vec![
            make_tab(1, "https://a.example", TabSleepState::Active, t0, true, false, false),
            make_tab(2, "https://b.example", TabSleepState::Active, t0, false, false, false),
        ];

        assert_eq!(
            saver.evaluate(t0 + Duration::from_secs(61), &tabs),
            vec![SleepAction::Suspend(TabId(2))]
        );
        assert_eq!(
            saver.evaluate(t0 + Duration::from_secs(121), &tabs),
            vec![SleepAction::Unload(TabId(2))]
        );

        settings.memory_saver_enabled = false;
        saver.apply_settings(&settings);
        assert!(saver.evaluate(t0 + Duration::from_secs(121), &tabs).is_empty());
    }

    #[test]
    fn no_op_tick_returns_unallocated_empty_vec() {
        let mut saver = MemorySaver::new();
        let now = Instant::now();
        let tabs: Vec<TabActivity> = (1..=4u64)
            .map(|id| {
                make_tab(
                    id,
                    &format!("https://t{id}.example"),
                    TabSleepState::Active,
                    now,
                    id == 1,
                    false,
                    false,
                )
            })
            .collect();
        let actions = saver.evaluate(now + Duration::from_secs(30), &tabs);
        assert!(actions.is_empty());
        assert_eq!(actions.capacity(), 0);
    }
}
