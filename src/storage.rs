use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Result};

use crate::types::{
    AppSettings, AutocompleteSource, AutocompleteSuggestion, Bookmark, HistoryEntry, ShieldStats,
};

const DEFAULT_BOOKMARK_FOLDER: &str = "Bookmarks Bar";
const SETTINGS_KEY: &str = "app_settings";

pub struct Storage {
    conn: Connection,
}

impl Storage {
    /// Open or create the SQLite database at `path` with lightweight performance PRAGMAs.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_millis(3000))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "cache_size", -4000)?;
        conn.pragma_update(None, "mmap_size", 16_777_216_i64)?;
        let storage = Self { conn };
        storage.init_schema()?;
        Ok(storage)
    }

    /// Open an isolated in-memory SQLite database (useful for tests).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "cache_size", -4000)?;
        let storage = Self { conn };
        storage.init_schema()?;
        Ok(storage)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                url TEXT NOT NULL UNIQUE,
                folder TEXT NOT NULL DEFAULT 'Bookmarks Bar',
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_bookmarks_created
                ON bookmarks (created_at DESC, id DESC);

            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                url TEXT NOT NULL UNIQUE,
                visit_count INTEGER NOT NULL DEFAULT 1,
                last_visited_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_history_last_visited
                ON history (last_visited_at DESC);
            CREATE INDEX IF NOT EXISTS idx_history_visit_rank
                ON history (visit_count DESC, last_visited_at DESC);

            CREATE TABLE IF NOT EXISTS shields_exceptions (
                domain TEXT PRIMARY KEY,
                shields_enabled INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_shields_disabled
                ON shields_exceptions (shields_enabled, domain);

            CREATE TABLE IF NOT EXISTS stats (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                total_blocked INTEGER NOT NULL DEFAULT 0,
                ads_blocked INTEGER NOT NULL DEFAULT 0,
                trackers_blocked INTEGER NOT NULL DEFAULT 0,
                https_upgrades INTEGER NOT NULL DEFAULT 0
            );
            INSERT OR IGNORE INTO stats (id, total_blocked, ads_blocked, trackers_blocked, https_upgrades)
                VALUES (1, 0, 0, 0, 0);

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS unpacked_extensions (
                path TEXT PRIMARY KEY,
                enabled INTEGER NOT NULL DEFAULT 1,
                added_at INTEGER NOT NULL
            );
            ",
        )
    }

    // -------------------------------------------------------------------------
    // Bookmarks
    // -------------------------------------------------------------------------

    pub fn add_bookmark(
        &self,
        title: &str,
        url: &str,
        folder: Option<&str>,
    ) -> Result<Bookmark> {
        let now = unix_timestamp();
        let folder = folder.unwrap_or(DEFAULT_BOOKMARK_FOLDER);
        let clean_title = if title.trim().is_empty() { url } else { title.trim() };

        {
            let mut stmt = self.conn.prepare_cached(
                "INSERT INTO bookmarks (title, url, folder, created_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(url) DO UPDATE SET
                    title = excluded.title,
                    folder = excluded.folder",
            )?;
            stmt.execute(params![clean_title, url, folder, now])?;
        }

        let mut stmt = self.conn.prepare_cached(
            "SELECT id, title, url, folder, created_at FROM bookmarks WHERE url = ?1",
        )?;
        stmt.query_row(params![url], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                folder: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
    }

    pub fn remove_bookmark(&self, id: i64) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare_cached("DELETE FROM bookmarks WHERE id = ?1")?;
        let changed = stmt.execute(params![id])?;
        Ok(changed > 0)
    }

    pub fn remove_bookmark_by_url(&self, url: &str) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare_cached("DELETE FROM bookmarks WHERE url = ?1")?;
        let changed = stmt.execute(params![url])?;
        Ok(changed > 0)
    }

    pub fn is_bookmarked(&self, url: &str) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT 1 FROM bookmarks WHERE url = ?1 LIMIT 1")?;
        let exists: Option<i64> = stmt.query_row(params![url], |row| row.get(0)).optional()?;
        Ok(exists.is_some())
    }

    pub fn list_bookmarks(&self) -> Result<Vec<Bookmark>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, title, url, folder, created_at
             FROM bookmarks
             ORDER BY created_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                folder: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    // -------------------------------------------------------------------------
    // History
    // -------------------------------------------------------------------------

    pub fn record_visit(&self, title: &str, url: &str) -> Result<HistoryEntry> {
        let now = unix_timestamp();
        let clean_title = if title.trim().is_empty() { url } else { title.trim() };

        {
            let mut stmt = self.conn.prepare_cached(
                "INSERT INTO history (title, url, visit_count, last_visited_at)
                 VALUES (?1, ?2, 1, ?3)
                 ON CONFLICT(url) DO UPDATE SET
                    title = CASE WHEN excluded.title != '' THEN excluded.title ELSE history.title END,
                    visit_count = history.visit_count + 1,
                    last_visited_at = excluded.last_visited_at",
            )?;
            stmt.execute(params![clean_title, url, now])?;
        }

        let mut stmt = self.conn.prepare_cached(
            "SELECT id, title, url, visit_count, last_visited_at FROM history WHERE url = ?1",
        )?;
        stmt.query_row(params![url], |row| {
            Ok(HistoryEntry {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                visit_count: row.get(3)?,
                last_visited_at: row.get(4)?,
            })
        })
    }

    pub fn list_history(&self, query: Option<&str>, limit: usize) -> Result<Vec<HistoryEntry>> {
        let limit = limit.clamp(1, 500) as i64;
        let filter = query.map(str::trim).filter(|q| !q.is_empty());

        if let Some(q) = filter {
            let pattern = format!("%{}%", escape_like(q));
            let mut stmt = self.conn.prepare_cached(
                "SELECT id, title, url, visit_count, last_visited_at
                 FROM history
                 WHERE lower(title) LIKE lower(?1) ESCAPE '\\'
                    OR lower(url) LIKE lower(?1) ESCAPE '\\'
                 ORDER BY last_visited_at DESC, visit_count DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![pattern, limit], |row| {
                Ok(HistoryEntry {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    url: row.get(2)?,
                    visit_count: row.get(3)?,
                    last_visited_at: row.get(4)?,
                })
            })?;
            rows.collect()
        } else {
            let mut stmt = self.conn.prepare_cached(
                "SELECT id, title, url, visit_count, last_visited_at
                 FROM history
                 ORDER BY last_visited_at DESC, id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit], |row| {
                Ok(HistoryEntry {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    url: row.get(2)?,
                    visit_count: row.get(3)?,
                    last_visited_at: row.get(4)?,
                })
            })?;
            rows.collect()
        }
    }

    pub fn delete_history_entry(&self, id: i64) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare_cached("DELETE FROM history WHERE id = ?1")?;
        let changed = stmt.execute(params![id])?;
        Ok(changed > 0)
    }

    pub fn clear_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM history", [])?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Omnibox Autocomplete (Bookmarks + History ranked by frequency & recency)
    // -------------------------------------------------------------------------

    pub fn autocomplete(&self, query: &str, limit: usize) -> Result<Vec<AutocompleteSuggestion>> {
        let q = query.trim();
        if q.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }

        let q_lower = ascii_lower_cow(q);
        let pattern = format!("%{}%", escape_like(&q_lower));
        let fetch_limit = (limit.clamp(1, 20) * 3) as i64;
        let now = unix_timestamp();

        let mut merged: HashMap<String, AutocompleteSuggestion> =
            HashMap::with_capacity(limit.min(20) * 2);

        // 1. History candidates (uses idx_history_visit_rank)
        {
            let mut stmt = self.conn.prepare_cached(
                "SELECT title, url, visit_count, last_visited_at
                 FROM history
                 WHERE lower(url) LIKE ?1 ESCAPE '\\'
                    OR lower(title) LIKE ?1 ESCAPE '\\'
                 ORDER BY visit_count DESC, last_visited_at DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![&pattern, fetch_limit], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })?;

            for row in rows {
                let (title, url, visit_count, last_visited_at) = row?;
                let score = compute_autocomplete_score(
                    &q_lower,
                    &title,
                    &url,
                    false,
                    visit_count,
                    last_visited_at,
                    now,
                );
                merged.insert(
                    url.clone(),
                    AutocompleteSuggestion {
                        title,
                        url,
                        source: AutocompleteSource::History,
                        score,
                    },
                );
            }
        }

        // 2. Bookmark candidates (boost & prefer Bookmark source on URL collision)
        {
            let mut stmt = self.conn.prepare_cached(
                "SELECT title, url, created_at
                 FROM bookmarks
                 WHERE lower(url) LIKE ?1 ESCAPE '\\'
                    OR lower(title) LIKE ?1 ESCAPE '\\'
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![&pattern, fetch_limit], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;

            for row in rows {
                let (title, url, created_at) = row?;
                let bm_score = compute_autocomplete_score(
                    &q_lower,
                    &title,
                    &url,
                    true,
                    1,
                    created_at,
                    now,
                );
                merged
                    .entry(url.clone())
                    .and_modify(|existing| {
                        existing.source = AutocompleteSource::Bookmark;
                        existing.title = title.clone();
                        existing.score = existing.score.max(bm_score) + 40;
                    })
                    .or_insert(AutocompleteSuggestion {
                        title,
                        url,
                        source: AutocompleteSource::Bookmark,
                        score: bm_score,
                    });
            }
        }

        let mut results: Vec<AutocompleteSuggestion> = merged.into_values().collect();
        results.sort_unstable_by(|a, b| b.score.cmp(&a.score).then_with(|| a.url.cmp(&b.url)));
        results.truncate(limit);
        Ok(results)
    }

    // -------------------------------------------------------------------------
    // Shields Per-Domain Exceptions
    // -------------------------------------------------------------------------

    pub fn set_site_shields(&self, domain: &str, enabled: bool) -> Result<()> {
        let domain = ascii_lower_cow(domain.trim());
        if domain.is_empty() {
            return Ok(());
        }
        let now = unix_timestamp();
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO shields_exceptions (domain, shields_enabled, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(domain) DO UPDATE SET
                shields_enabled = excluded.shields_enabled,
                updated_at = excluded.updated_at",
        )?;
        stmt.execute(params![domain.as_ref(), i64::from(enabled), now])?;
        Ok(())
    }

    pub fn is_site_shields_enabled(&self, domain: &str, default_enabled: bool) -> Result<bool> {
        let domain = ascii_lower_cow(domain.trim());
        let mut stmt = self
            .conn
            .prepare_cached("SELECT shields_enabled FROM shields_exceptions WHERE domain = ?1")?;
        let val: Option<i64> = stmt
            .query_row(params![domain.as_ref()], |row| row.get(0))
            .optional()?;
        Ok(match val {
            Some(v) => v != 0,
            None => default_enabled,
        })
    }

    pub fn list_disabled_shield_domains(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT domain FROM shields_exceptions WHERE shields_enabled = 0 ORDER BY domain ASC",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect()
    }

    // -------------------------------------------------------------------------
    // Global Shield Stats
    // -------------------------------------------------------------------------

    pub fn get_stats(&self) -> Result<ShieldStats> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT total_blocked, ads_blocked, trackers_blocked, https_upgrades
             FROM stats WHERE id = 1",
        )?;
        stmt.query_row([], |row| {
            Ok(ShieldStats {
                total_blocked: row.get::<_, i64>(0)? as u64,
                ads_blocked: row.get::<_, i64>(1)? as u64,
                trackers_blocked: row.get::<_, i64>(2)? as u64,
                https_upgrades: row.get::<_, i64>(3)? as u64,
            })
        })
    }

    /// Batch-friendly stats increment. Skips the SQLite write entirely when all deltas are zero.
    pub fn increment_stats(
        &self,
        ads_delta: u64,
        trackers_delta: u64,
        https_upgrades_delta: u64,
    ) -> Result<ShieldStats> {
        if ads_delta == 0 && trackers_delta == 0 && https_upgrades_delta == 0 {
            return self.get_stats();
        }
        let total_delta = ads_delta.saturating_add(trackers_delta);
        let mut stmt = self.conn.prepare_cached(
            "UPDATE stats
             SET total_blocked = total_blocked + ?1,
                 ads_blocked = ads_blocked + ?2,
                 trackers_blocked = trackers_blocked + ?3,
                 https_upgrades = https_upgrades + ?4
             WHERE id = 1",
        )?;
        stmt.execute(params![
            total_delta as i64,
            ads_delta as i64,
            trackers_delta as i64,
            https_upgrades_delta as i64
        ])?;
        self.get_stats()
    }

    // -------------------------------------------------------------------------
    // App Settings
    // -------------------------------------------------------------------------

    pub fn get_settings(&self) -> Result<AppSettings> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT value FROM settings WHERE key = ?1")?;
        let raw: Option<String> = stmt
            .query_row(params![SETTINGS_KEY], |row| row.get(0))
            .optional()?;
        let mut settings = raw
            .and_then(|json| serde_json::from_str::<AppSettings>(&json).ok())
            .unwrap_or_default();
        settings.sanitize();
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        let mut sanitized = settings.clone();
        sanitized.sanitize();
        let json = serde_json::to_string(&sanitized).unwrap_or_else(|_| "{}".to_string());
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )?;
        stmt.execute(params![SETTINGS_KEY, json])?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Unpacked Chromium Extensions Persistence
    // -------------------------------------------------------------------------

    /// Returns `(path, enabled)` tuples ordered by `added_at ASC`.
    pub fn list_unpacked_extensions(&self) -> Result<Vec<(String, bool)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT path, enabled FROM unpacked_extensions ORDER BY added_at ASC, path ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0))
        })?;
        rows.collect()
    }

    pub fn upsert_unpacked_extension(&self, path: &str, enabled: bool) -> Result<()> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let now = unix_timestamp();
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO unpacked_extensions (path, enabled, added_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET enabled = excluded.enabled",
        )?;
        stmt.execute(params![trimmed, i64::from(enabled), now])?;
        Ok(())
    }

    pub fn set_unpacked_extension_enabled(&self, path: &str, enabled: bool) -> Result<bool> {
        let mut stmt = self.conn.prepare_cached(
            "UPDATE unpacked_extensions SET enabled = ?2 WHERE path = ?1",
        )?;
        let changed = stmt.execute(params![path.trim(), i64::from(enabled)])?;
        Ok(changed > 0)
    }

    pub fn remove_unpacked_extension(&self, path: &str) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare_cached("DELETE FROM unpacked_extensions WHERE path = ?1")?;
        let changed = stmt.execute(params![path.trim()])?;
        Ok(changed > 0)
    }
}

fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn ascii_lower_cow(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}

fn escape_like(input: &str) -> Cow<'_, str> {
    if input.bytes().any(|b| matches!(b, b'\\' | b'%' | b'_')) {
        Cow::Owned(
            input
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_"),
        )
    } else {
        Cow::Borrowed(input)
    }
}

fn compute_autocomplete_score(
    q_lower: &str,
    title: &str,
    url: &str,
    is_bookmark: bool,
    visit_count: i64,
    timestamp: i64,
    now: i64,
) -> i64 {
    let mut score: i64 = 0;

    if is_bookmark {
        score += 60;
    }

    let url_lower = ascii_lower_cow(url);
    let host_stripped = url_lower
        .strip_prefix("https://")
        .or_else(|| url_lower.strip_prefix("http://"))
        .unwrap_or(&url_lower);
    let host_no_www = host_stripped.strip_prefix("www.").unwrap_or(host_stripped);

    if host_no_www.starts_with(q_lower) || host_stripped.starts_with(q_lower) {
        score += 120;
    } else if url_lower.contains(q_lower) {
        score += 40;
    }

    let title_lower = ascii_lower_cow(title);
    if title_lower.starts_with(q_lower) {
        score += 80;
    } else if title_lower.contains(q_lower) {
        score += 30;
    }

    // Frequency component (capped so old high-count pages don't overwhelm exact matches).
    score += visit_count.clamp(0, 100) * 5;

    // Recency bonus: up to +50 for visits within the last 24h, decaying over 30 days.
    let age_secs = (now - timestamp).max(0);
    let recency = if age_secs < 86_400 {
        50
    } else if age_secs < 7 * 86_400 {
        30
    } else if age_secs < 30 * 86_400 {
        10
    } else {
        0
    };
    score + recency
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SearchEngine;

    #[test]
    fn bookmarks_crud_works() {
        let db = Storage::open_in_memory().unwrap();
        assert!(!db.is_bookmarked("https://rust-lang.org").unwrap());

        let bm = db
            .add_bookmark("Rust", "https://rust-lang.org", Some("Dev"))
            .unwrap();
        assert_eq!(bm.title, "Rust");
        assert_eq!(bm.folder, "Dev");
        assert!(db.is_bookmarked("https://rust-lang.org").unwrap());

        // Upsert same URL updates title without duplicating
        let bm2 = db
            .add_bookmark("Rust Lang", "https://rust-lang.org", None)
            .unwrap();
        assert_eq!(bm2.id, bm.id);
        assert_eq!(bm2.title, "Rust Lang");
        assert_eq!(db.list_bookmarks().unwrap().len(), 1);

        assert!(db.remove_bookmark(bm.id).unwrap());
        assert!(!db.is_bookmarked("https://rust-lang.org").unwrap());
        assert!(db.list_bookmarks().unwrap().is_empty());
    }

    #[test]
    fn history_crud_and_search_work() {
        let db = Storage::open_in_memory().unwrap();
        let h1 = db.record_visit("GitHub", "https://github.com").unwrap();
        assert_eq!(h1.visit_count, 1);

        let h2 = db.record_visit("GitHub Home", "https://github.com").unwrap();
        assert_eq!(h2.visit_count, 2);
        assert_eq!(h2.title, "GitHub Home");

        db.record_visit("Docs.rs", "https://docs.rs").unwrap();
        assert_eq!(db.list_history(None, 20).unwrap().len(), 2);

        let filtered = db.list_history(Some("docs"), 20).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].url, "https://docs.rs");

        db.clear_history().unwrap();
        assert!(db.list_history(None, 20).unwrap().is_empty());
    }

    #[test]
    fn autocomplete_merges_and_ranks_bookmarks_and_history() {
        let db = Storage::open_in_memory().unwrap();
        db.add_bookmark("Brave Search", "https://search.brave.com", None)
            .unwrap();
        db.record_visit("Brave Browser", "https://brave.com")
            .unwrap();
        for _ in 0..5 {
            db.record_visit("Brave Browser", "https://brave.com")
                .unwrap();
        }
        db.record_visit("Some Blog about Brave", "https://example.org/brave")
            .unwrap();
        // Also visit the bookmarked URL to ensure deduplication keeps Bookmark source
        db.record_visit("Brave Search", "https://search.brave.com")
            .unwrap();

        let results = db.autocomplete("brave", 10).unwrap();
        assert_eq!(results.len(), 3);
        // No duplicate URLs
        let urls: Vec<&str> = results.iter().map(|r| r.url.as_str()).collect();
        assert!(urls.contains(&"https://brave.com"));
        assert!(urls.contains(&"https://search.brave.com"));
        assert!(urls.contains(&"https://example.org/brave"));

        let bm_entry = results
            .iter()
            .find(|r| r.url == "https://search.brave.com")
            .unwrap();
        assert_eq!(bm_entry.source, AutocompleteSource::Bookmark);

        // Domain-prefix / high-frequency matches outrank buried path match
        assert_eq!(results.last().unwrap().url, "https://example.org/brave");
    }

    #[test]
    fn shields_per_domain_toggle_works() {
        let db = Storage::open_in_memory().unwrap();
        assert!(db.is_site_shields_enabled("example.com", true).unwrap());

        db.set_site_shields("Example.COM", false).unwrap();
        assert!(!db.is_site_shields_enabled("example.com", true).unwrap());
        assert_eq!(
            db.list_disabled_shield_domains().unwrap(),
            vec!["example.com".to_string()]
        );

        db.set_site_shields("example.com", true).unwrap();
        assert!(db.is_site_shields_enabled("example.com", true).unwrap());
        assert!(db.list_disabled_shield_domains().unwrap().is_empty());
    }

    #[test]
    fn stats_increment_and_settings_roundtrip() {
        let db = Storage::open_in_memory().unwrap();
        assert_eq!(db.get_stats().unwrap(), ShieldStats::default());

        // Zero-delta fast path returns existing stats without mutating
        let s0 = db.increment_stats(0, 0, 0).unwrap();
        assert_eq!(s0, ShieldStats::default());

        let s1 = db.increment_stats(3, 2, 1).unwrap();
        assert_eq!(s1.total_blocked, 5);
        assert_eq!(s1.ads_blocked, 3);
        assert_eq!(s1.trackers_blocked, 2);
        assert_eq!(s1.https_upgrades, 1);

        let s2 = db.increment_stats(1, 0, 2).unwrap();
        assert_eq!(s2.total_blocked, 6);
        assert_eq!(s2.ads_blocked, 4);
        assert_eq!(s2.trackers_blocked, 2);
        assert_eq!(s2.https_upgrades, 3);

        let mut settings = db.get_settings().unwrap();
        assert_eq!(settings.search_engine, SearchEngine::Google);

        settings.search_engine = SearchEngine::Brave;
        settings.max_loaded_tabs = 15;
        db.save_settings(&settings).unwrap();

        let reloaded = db.get_settings().unwrap();
        assert_eq!(reloaded, settings);
    }

    #[test]
    fn open_file_db_applies_pragmas_cleanly() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "brave_rust_storage_test_{}",
            std::process::id()
        ));
        let db_path = tmp_dir.join("test.db");
        let db = Storage::open(&db_path).unwrap();

        let journal_mode: String = db
            .conn
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        let cache_size: i64 = db
            .conn
            .pragma_query_value(None, "cache_size", |row| row.get(0))
            .unwrap();
        assert_eq!(cache_size, -4000);

        let stats = db.increment_stats(2, 1, 1).unwrap();
        assert_eq!(stats.total_blocked, 3);

        drop(db);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn legacy_settings_json_backwards_compat_and_unpacked_extensions_crud() {
        let db = Storage::open_in_memory().unwrap();

        // Simulate a legacy DB row written before Round 9 fields existed
        let legacy_json = r#"{"search_engine":{"kind":"brave"},"https_upgrade_enabled":true,"shields_enabled_default":true,"memory_saver_enabled":true,"suspend_after_secs":60,"unload_after_secs":300,"max_loaded_tabs":4}"#;
        db.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)",
                params![SETTINGS_KEY, legacy_json],
            )
            .unwrap();

        let loaded = db.get_settings().unwrap();
        assert_eq!(loaded.search_engine, SearchEngine::Brave);
        assert_eq!(loaded.wallpaper_preset, "aurora");
        assert_eq!(loaded.custom_wallpaper_file, None);
        assert_eq!(loaded.wallpaper_dim, 30);
        assert!(loaded.sidebar_visible);
        assert_eq!(loaded.glass_style, "liquid");
        assert_eq!(loaded.zoom_percent, 100);
        assert_eq!(loaded.enabled_builtin_extensions, vec!["cookie-blocker"]);

        // Unpacked extensions CRUD
        assert!(db.list_unpacked_extensions().unwrap().is_empty());
        db.upsert_unpacked_extension(r"C:\ext\ublock", true).unwrap();
        db.upsert_unpacked_extension(r"C:\ext\darkreader", false)
            .unwrap();
        assert_eq!(
            db.list_unpacked_extensions().unwrap(),
            vec![
                (r"C:\ext\darkreader".to_string(), false),
                (r"C:\ext\ublock".to_string(), true),
            ]
        );

        assert!(db
            .set_unpacked_extension_enabled(r"C:\ext\darkreader", true)
            .unwrap());
        assert_eq!(
            db.list_unpacked_extensions().unwrap()[0],
            (r"C:\ext\darkreader".to_string(), true)
        );

        assert!(db.remove_unpacked_extension(r"C:\ext\ublock").unwrap());
        assert_eq!(db.list_unpacked_extensions().unwrap().len(), 1);
    }
}
