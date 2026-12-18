//! Brave Shields engine: thread-safe `adblock-rust` wrapper, per-domain
//! exceptions, HTTPS auto-upgrade, and cached `.dat` filter updater.

pub mod bundled_rules;
pub mod updater;

use std::borrow::Cow;
use std::collections::HashSet;
use std::net::IpAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use adblock::request::Request;
use adblock::Engine;
use url::Url;

/// Classification for a blocked network request (used for Shields counters).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Ad,
    Tracker,
}

/// Decision returned by [`ShieldsEngine::check_request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockDecision {
    pub blocked: bool,
    pub kind: Option<BlockKind>,
    pub matched_filter: Option<String>,
    pub exception: Option<String>,
}

impl BlockDecision {
    /// Request is allowed to proceed.
    pub fn allow() -> Self {
        Self {
            blocked: false,
            kind: None,
            matched_filter: None,
            exception: None,
        }
    }

    /// Request is blocked by Shields.
    pub fn block(kind: BlockKind, matched_filter: Option<String>) -> Self {
        Self {
            blocked: true,
            kind: Some(kind),
            matched_filter,
            exception: None,
        }
    }
}

/// Thread-safe Brave Shields filter engine with atomic snapshot swapping and
/// per-domain exception tracking.
#[derive(Clone)]
pub struct ShieldsEngine {
    engine: Arc<RwLock<Engine>>,
    /// Global default for whether Shields is enabled on sites without an explicit override.
    default_enabled: Arc<AtomicBool>,
    /// Fast atomic flag avoiding `exceptions` lock acquisition when no site exceptions exist.
    has_exceptions: Arc<AtomicBool>,
    /// Lowercase hostnames for which Shields is explicitly disabled.
    exceptions: Arc<RwLock<HashSet<String>>>,
}

impl std::fmt::Debug for ShieldsEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.exceptions.read().map(|e| e.len()).unwrap_or(0);
        f.debug_struct("ShieldsEngine")
            .field("disabled_domains_count", &count)
            .finish()
    }
}

impl ShieldsEngine {
    /// Compile the offline bundled starter rules into a fresh `ShieldsEngine`.
    pub fn new_bundled() -> Self {
        let engine = updater::compile_bundled_engine();
        Self::from_engine(engine)
    }

    /// Fast startup loader: deserializes `cache_path` (`adblock.dat`) if present
    /// and valid, otherwise falls back to compiling the offline bundled rules.
    pub fn load_or_bundled(cache_path: &Path) -> Self {
        let engine = updater::load_engine_or_bundled(cache_path);
        Self::from_engine(engine)
    }

    /// Build an engine from custom filter lines (useful for tests).
    pub fn from_rules<I, S>(rules: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let engine = updater::compile_rules(rules);
        Self::from_engine(engine)
    }

    fn from_engine(engine: Engine) -> Self {
        updater::apply_low_ram_policy(&engine);
        Self {
            engine: Arc::new(RwLock::new(engine)),
            default_enabled: Arc::new(AtomicBool::new(true)),
            has_exceptions: Arc::new(AtomicBool::new(false)),
            exceptions: Arc::new(RwLock::new(HashSet::new())),
        }
    }

    /// Configure the global default Shields state (`AppSettings::shields_enabled_default`).
    pub fn set_default_enabled(&self, enabled: bool) {
        self.default_enabled.store(enabled, Ordering::Relaxed);
    }

    /// Returns whether Shields is globally enabled by default.
    pub fn default_enabled(&self) -> bool {
        self.default_enabled.load(Ordering::Relaxed)
    }

    /// Replace the full set of Shields-disabled domains (e.g. loaded from SQLite on boot).
    pub fn set_exceptions<I, S>(&self, domains: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if let Ok(mut guard) = self.exceptions.write() {
            guard.clear();
            for raw in domains {
                if let Some(domain) = extract_domain(raw.as_ref()) {
                    guard.insert(domain);
                }
            }
            guard.shrink_to_fit();
            self.has_exceptions.store(!guard.is_empty(), Ordering::Release);
        }
    }

    /// Enable or disable Shields for a site (accepts a full URL or bare hostname).
    pub fn set_site_shields(&self, domain_or_url: &str, enabled: bool) {
        let Some(domain) = extract_domain(domain_or_url) else {
            return;
        };
        if let Ok(mut guard) = self.exceptions.write() {
            if enabled {
                guard.remove(&domain);
                if guard.is_empty() {
                    guard.shrink_to_fit();
                }
            } else {
                guard.insert(domain);
            }
            self.has_exceptions.store(!guard.is_empty(), Ordering::Release);
        }
    }

    /// Returns `true` if Shields is enabled for `domain_or_url`.
    ///
    /// Fast path: zero allocations and zero lock acquisitions when no site
    /// exceptions are configured, and zero allocations via `Cow::Borrowed` when
    /// `domain_or_url` already has a lowercase ASCII hostname.
    pub fn is_shields_enabled_for(&self, domain_or_url: &str) -> bool {
        if !self.default_enabled.load(Ordering::Relaxed) {
            return false;
        }
        if !self.has_exceptions.load(Ordering::Acquire) {
            return true;
        }
        let Some(domain) = extract_host_cow(domain_or_url) else {
            return true;
        };
        self.exceptions
            .read()
            .map(|guard| !guard.contains(domain.as_ref()))
            .unwrap_or(true)
    }

    /// Return a sorted list of domains where Shields is currently disabled.
    pub fn disabled_domains(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .exceptions
            .read()
            .map(|guard| guard.iter().cloned().collect())
            .unwrap_or_default();
        out.sort();
        out
    }

    /// Atomically swap the underlying compiled `adblock::Engine` (called by the
    /// background updater once fresh EasyList + EasyPrivacy lists are compiled).
    pub fn swap_engine(&self, new_engine: Engine) {
        updater::apply_low_ram_policy(&new_engine);
        if let Ok(mut guard) = self.engine.write() {
            *guard = new_engine;
        }
    }

    /// Serialize the current engine to raw binary bytes for `adblock.dat` caching.
    pub fn serialize_raw(&self) -> Result<Vec<u8>, String> {
        let guard = self
            .engine
            .read()
            .map_err(|_| "shields engine RwLock poisoned".to_string())?;
        updater::serialize_engine(&guard)
    }

    /// Fast hot-path check for a network request.
    ///
    /// - `url`: Target resource URL.
    /// - `source_url`: Page / document URL initiating the request (may be empty
    ///   for top-level navigations).
    /// - `request_type`: Resource type string understood by `adblock-rust`
    ///   (e.g. `"script"`, `"image"`, `"xmlhttprequest"`, `"subdocument"`,
    ///   `"document"`, `"stylesheet"`, `"font"`, `"media"`, `"other"`).
    pub fn check_request(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
    ) -> BlockDecision {
        self.check_request_with_method(url, source_url, request_type, "get")
    }

    /// Variant of [`Self::check_request`] accepting an explicit HTTP method (e.g. `"get"`, `"post"`).
    pub fn check_request_with_method(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
        method: &str,
    ) -> BlockDecision {
        // Zero-alloc pre-filter BEFORE acquiring any lock: immediately bypass
        // internal schemes (`chrome-ui://`, `brave-ntp://`, `brave://`, `about:`,
        // `data:`, `blob:`, `file://`, `javascript:`), CORS preflight (`OPTIONS`)
        // requests, and any non-HTTP(S) URL.
        if method.eq_ignore_ascii_case("options") || !is_http_or_https(url) {
            return BlockDecision::allow();
        }

        // Respect global default + per-site Shields toggle (keyed on page/source
        // domain, or target domain when source_url is absent). The exceptions
        // read lock (if even needed) is dropped before acquiring `self.engine`.
        let site_ref = if !source_url.is_empty() {
            source_url
        } else {
            url
        };
        if !self.is_shields_enabled_for(site_ref) {
            return BlockDecision::allow();
        }

        let effective_source = if source_url.is_empty() { url } else { source_url };

        // Fast zero-alloc bypass for essential DRM/playback endpoints (e.g. Spotify
        // Widevine license & audio CDN) so previously cached `adblock.dat` snapshots
        // never break media playback while actual ads/trackers remain blocked.
        if is_essential_media_playback_request(url, effective_source) {
            return BlockDecision::allow();
        }

        let Ok(request) = Request::new(url, effective_source, request_type, method) else {
            return BlockDecision::allow();
        };

        let result = {
            let Ok(engine) = self.engine.read() else {
                return BlockDecision::allow();
            };
            engine.check_network_request(&request)
        };

        let blocked = result.should_block();
        let matched_filter = result
            .filter
            .as_ref()
            .map(|info| info.raw_line.clone().unwrap_or_else(|| info.to_string()));
        let exception = result
            .exception
            .as_ref()
            .map(|info| info.raw_line.clone().unwrap_or_else(|| info.to_string()));

        if blocked {
            let kind = if bundled_rules::is_likely_tracker_url(url) {
                BlockKind::Tracker
            } else {
                BlockKind::Ad
            };
            BlockDecision {
                blocked: true,
                kind: Some(kind),
                matched_filter,
                exception,
            }
        } else {
            BlockDecision {
                blocked: false,
                kind: None,
                matched_filter,
                exception,
            }
        }
    }
}

/// Auto-upgrade an `http://` URL to `https://` when Shields is enabled for the site.
///
/// Returns `Some(upgraded_url)` when an upgrade should occur, or `None` when:
/// - `site_shields_enabled` is `false`,
/// - `url` is not `http://` (e.g. already `https://`, `brave://`, `about:blank`),
/// - `url` points to localhost, a `.local` host, or a loopback/private LAN IP
///   (to avoid breaking local development servers and router admin pages).
pub fn maybe_upgrade_https(url: &str, site_shields_enabled: bool) -> Option<String> {
    if !site_shields_enabled {
        return None;
    }

    // Zero-alloc fast reject for `https://`, `brave://`, `chrome-ui://`, etc.
    let trimmed = url.trim_start();
    if trimmed.len() < 7 || !trimmed.as_bytes()[..7].eq_ignore_ascii_case(b"http://") {
        return None;
    }

    let mut parsed = Url::parse(trimmed).ok()?;
    if parsed.scheme() != "http" {
        return None;
    }

    let host = parsed.host_str()?;
    if is_local_or_private_host(host) {
        return None;
    }

    parsed.set_scheme("https").ok()?;
    Some(parsed.into())
}

/// Zero-allocation host extraction for common ASCII URLs and bare hostnames.
///
/// Handles `http://` / `https://` / generic `scheme://`, optional `user:pass@`,
/// IPv6 `[::1]`, optional `:port`, and trailing `.`. Returns `None` for
/// non-ASCII (IDN/punycode), percent-encoded, or non-hierarchical schemes
/// (`about:`, `data:`, `blob:`, etc.) so callers can fall back to `Url::parse`
/// only on rare edge cases.
pub fn extract_host_slice(input: &str) -> Option<&str> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let rest = if let Some(pos) = trimmed.find("://") {
        let scheme = &trimmed[..pos];
        if scheme.is_empty()
            || !scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            return None;
        }
        &trimmed[pos + 3..]
    } else {
        trimmed
    };

    // Authority ends at the first `/`, `?`, or `#`.
    let authority_end = rest
        .bytes()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }

    // Strip optional `userinfo@`.
    let host_port = match authority.rsplit_once('@') {
        Some((_, hp)) => hp,
        None => authority,
    };
    if host_port.is_empty() {
        return None;
    }

    // Extract host without optional `:port`.
    let host = if host_port.starts_with('[') {
        let end_bracket = host_port.find(']')?;
        let after = &host_port[end_bracket + 1..];
        if !after.is_empty() {
            let port = after.strip_prefix(':')?;
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
        }
        &host_port[..=end_bracket]
    } else if let Some((h, port)) = host_port.rsplit_once(':') {
        // Reject non-numeric suffix (e.g. `about:blank`, `data:text/plain`, `mailto:foo`).
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        h
    } else {
        host_port
    };

    let host = host.trim_end_matches('.');
    if host.is_empty() {
        return None;
    }

    // Validate pure ASCII host (fall back to `Url::parse` for IDN or percent-encoding).
    let valid_chars = if host.starts_with('[') {
        host.bytes()
            .all(|b| b.is_ascii_hexdigit() || matches!(b, b'[' | b']' | b':' | b'.'))
    } else {
        host.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
    };
    if !valid_chars {
        return None;
    }

    Some(host)
}

/// Extract a normalized lowercase host without allocating when the slice is
/// already lowercase ASCII.
pub(crate) fn extract_host_cow(input: &str) -> Option<Cow<'_, str>> {
    if let Some(host) = extract_host_slice(input) {
        if host.bytes().any(|b| b.is_ascii_uppercase()) {
            return Some(Cow::Owned(host.to_ascii_lowercase()));
        }
        return Some(Cow::Borrowed(host));
    }
    extract_domain_via_url_parse(input).map(Cow::Owned)
}

/// Extract a normalized lowercase domain/host from a full URL or bare host string.
pub fn extract_domain(input: &str) -> Option<String> {
    extract_host_cow(input).map(Cow::into_owned)
}

fn extract_domain_via_url_parse(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(parsed) = Url::parse(trimmed) {
        if let Some(host) = parsed.host_str() {
            return normalize_host(host);
        }
    }

    // Bare domain or host:port without scheme.
    let candidate = format!("https://{trimmed}");
    if let Ok(parsed) = Url::parse(&candidate) {
        if let Some(host) = parsed.host_str() {
            return normalize_host(host);
        }
    }

    None
}

fn normalize_host(host: &str) -> Option<String> {
    let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

/// Fast zero-alloc check for HTTP/HTTPS URLs (`http://` or `https://`).
#[inline]
pub fn is_http_or_https(url: &str) -> bool {
    let bytes = url.as_bytes();
    if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
        return true;
    }
    if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
        return true;
    }
    // Rare leading whitespace fallback.
    let trimmed = url.trim_start().as_bytes();
    (trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case(b"https://"))
        || (trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case(b"http://"))
}

fn is_essential_media_playback_request(url: &str, source_url: &str) -> bool {
    let Some(host) = extract_host_slice(url) else {
        return false;
    };
    let is_spotify_source = extract_host_slice(source_url).is_some_and(|sh| {
        sh.eq_ignore_ascii_case("open.spotify.com") || ends_with_ignore_ascii_case(sh, ".spotify.com")
    });
    if !is_spotify_source {
        return false;
    }

    // Spotify audio & static asset CDNs (never ad/tracking hosts).
    if host.eq_ignore_ascii_case("audio-ak-spotify-com.akamaized.net")
        || (ends_with_ignore_ascii_case(host, ".akamaized.net")
            && contains_ascii_ignore_case(host, "spotify"))
        || ends_with_ignore_ascii_case(host, ".scdn.co")
        || ends_with_ignore_ascii_case(host, ".spotifycdn.com")
    {
        return true;
    }

    // Spotify `spclient` Widevine DRM license & playback control endpoints.
    if ends_with_ignore_ascii_case(host, ".spotify.com")
        && contains_ascii_ignore_case(host, "spclient")
    {
        if let Some(path_start) = url
            .find("://")
            .and_then(|i| url[i + 3..].find('/').map(|p| i + 3 + p))
        {
            let path = &url[path_start..];
            const ALLOWED_PREFIXES: &[&str] = &[
                "/widevine-license/",
                "/melody/",
                "/storage-resolve/",
                "/track-playback/",
                "/connect-state/",
                "/color-lyrics/",
            ];
            if ALLOWED_PREFIXES
                .iter()
                .any(|prefix| starts_with_ignore_ascii_case(path, prefix))
            {
                return true;
            }
        }
    }

    false
}

#[inline]
fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

#[inline]
fn ends_with_ignore_ascii_case(s: &str, suffix: &str) -> bool {
    s.len() >= suffix.len()
        && s.as_bytes()[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
}

#[inline]
fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

fn is_local_or_private_host(host: &str) -> bool {
    let clean = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();

    if clean == "localhost"
        || clean.ends_with(".localhost")
        || clean.ends_with(".local")
    {
        return true;
    }

    if let Ok(ip) = clean.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00 // fc00::/7 unique local
                    || (v6.segments()[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
            }
        };
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_known_ad_and_tracker_urls() {
        let shields = ShieldsEngine::new_bundled();

        let ad = shields.check_request(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://news.ycombinator.com/",
            "script",
        );
        assert!(ad.blocked, "expected ad script to be blocked: {ad:?}");
        assert_eq!(ad.kind, Some(BlockKind::Ad));

        let doubleclick = shields.check_request(
            "https://ad.doubleclick.net/ddm/ad/N1234.site/B5678",
            "https://example.com/article",
            "image",
        );
        assert!(doubleclick.blocked);
        assert_eq!(doubleclick.kind, Some(BlockKind::Ad));

        let tracker = shields.check_request(
            "https://www.google-analytics.com/analytics.js",
            "https://example.com/",
            "script",
        );
        assert!(tracker.blocked, "expected tracker script to be blocked: {tracker:?}");
        assert_eq!(tracker.kind, Some(BlockKind::Tracker));

        let fb_pixel = shields.check_request(
            "https://connect.facebook.net/en_US/fbevents.js",
            "https://shop.example.com/",
            "script",
        );
        assert!(fb_pixel.blocked);
        assert_eq!(fb_pixel.kind, Some(BlockKind::Tracker));

        let taboola = shields.check_request(
            "https://cdn.taboola.com/libtrc/publisher/loader.js",
            "https://blog.example.com/",
            "script",
        );
        assert!(taboola.blocked);
    }

    #[test]
    fn allows_normal_urls_and_internal_pages() {
        let shields = ShieldsEngine::new_bundled();

        let doc = shields.check_request(
            "https://www.rust-lang.org/",
            "https://www.rust-lang.org/",
            "document",
        );
        assert!(!doc.blocked);

        let img = shields.check_request(
            "https://github.githubassets.com/images/modules/logos_page/GitHub-Mark.png",
            "https://github.com/rust-lang/rust",
            "image",
        );
        assert!(!img.blocked);

        let internal = shields.check_request(
            "brave://newtab",
            "brave://newtab",
            "document",
        );
        assert!(!internal.blocked);
    }

    #[test]
    fn per_site_exception_bypasses_blocking() {
        let shields = ShieldsEngine::new_bundled();
        let ad_url = "https://ad.doubleclick.net/ddm/trackimp/123";
        let page_url = "https://example.com/post/1";

        // Enabled by default -> blocked.
        assert!(shields.is_shields_enabled_for(page_url));
        assert!(shields.check_request(ad_url, page_url, "image").blocked);

        // Disable shields for example.com -> bypassed.
        shields.set_site_shields(page_url, false);
        assert!(!shields.is_shields_enabled_for("example.com"));
        assert!(!shields.check_request(ad_url, page_url, "image").blocked);

        // Other sites remain protected.
        assert!(
            shields
                .check_request(ad_url, "https://other-site.org/", "image")
                .blocked
        );

        // Re-enable shields for example.com -> blocked again.
        shields.set_site_shields("example.com", true);
        assert!(shields.is_shields_enabled_for(page_url));
        assert!(shields.check_request(ad_url, page_url, "image").blocked);
    }

    #[test]
    fn https_upgrade_rules() {
        // Upgrades plain HTTP when shields enabled.
        assert_eq!(
            maybe_upgrade_https("http://example.com/path?a=1#frag", true).as_deref(),
            Some("https://example.com/path?a=1#frag")
        );

        // Respects disabled shields.
        assert_eq!(maybe_upgrade_https("http://example.com/", false), None);

        // Already HTTPS -> None.
        assert_eq!(maybe_upgrade_https("https://example.com/", true), None);

        // Internal schemes -> None.
        assert_eq!(maybe_upgrade_https("brave://newtab", true), None);

        // Localhost and private LAN IPs -> None.
        assert_eq!(maybe_upgrade_https("http://localhost:3000/api", true), None);
        assert_eq!(maybe_upgrade_https("http://127.0.0.1:8080/", true), None);
        assert_eq!(maybe_upgrade_https("http://[::1]:5173/", true), None);
        assert_eq!(maybe_upgrade_https("http://192.168.1.1/admin", true), None);
        assert_eq!(maybe_upgrade_https("http://10.0.0.5/", true), None);
        assert_eq!(maybe_upgrade_https("http://printer.local/", true), None);
    }

    #[test]
    fn dat_serialize_and_deserialize_roundtrip() {
        let original = ShieldsEngine::new_bundled();
        let bytes = original
            .serialize_raw()
            .expect("serialize_raw should succeed");
        assert!(!bytes.is_empty());

        let tmp_dir = std::env::temp_dir().join(format!(
            "brave_rust_shields_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let cache_path = tmp_dir.join("adblock.dat");

        std::fs::write(&cache_path, &bytes).expect("write cache file");
        let reloaded = ShieldsEngine::load_or_bundled(&cache_path);

        let _ = std::fs::remove_file(&cache_path);
        let _ = std::fs::remove_dir(&tmp_dir);

        assert!(
            reloaded
                .check_request(
                    "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
                    "https://example.com/",
                    "script"
                )
                .blocked
        );
        assert!(
            !reloaded
                .check_request("https://example.com/main.js", "https://example.com/", "script")
                .blocked
        );
    }

    #[test]
    fn allows_spotify_drm_playback_and_options_while_blocking_ads() {
        // Test against both bundled rules AND a simulated legacy cached engine
        // that aggressively blocks `spclient.wg.spotify.com` and `scdn.co`.
        let bundled = ShieldsEngine::new_bundled();
        let legacy_strict = ShieldsEngine::from_rules([
            "||spclient.wg.spotify.com^",
            "||gae2-spclient.spotify.com^",
            "||scdn.co^",
            "||spotifycdn.com^",
            "||audio-ak-spotify-com.akamaized.net^",
            "||adeventtracker.spotify.com^",
            "||doubleclick.net^",
        ]);
        let page = "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT";

        let allowed_urls = [
            "https://gae2-spclient.spotify.com/widevine-license/v1/audio/license",
            "https://spclient.wg.spotify.com/widevine-license/v1/audio/license",
            "https://spclient.wg.spotify.com/melody/v1/license_url?keysystem=com.widevine.alpha",
            "https://spclient.wg.spotify.com/storage-resolve/v2/files/audio/interactive/11/abc",
            "https://spclient.wg.spotify.com/track-playback/v1/devices",
            "https://gae2-spclient.spotify.com/connect-state/v1/devices/hobs_123",
            "https://spclient.wg.spotify.com/color-lyrics/v2/track/123",
            "https://audio-ak-spotify-com.akamaized.net/audio/12345.mp4",
            "https://audio4-fa.scdn.co/audio/12345.mp4",
            "https://audio-gm-off.spotifycdn.com/audio/12345.mp4",
        ];

        for engine in [&bundled, &legacy_strict] {
            for url in allowed_urls {
                let decision = engine.check_request_with_method(url, page, "xmlhttprequest", "post");
                assert!(
                    !decision.blocked,
                    "expected Spotify playback/DRM URL to be allowed: {url} -> {decision:?}"
                );
            }

            // CORS preflight OPTIONS must NEVER be blocked even for blocked hosts.
            let preflight = engine.check_request_with_method(
                "https://adeventtracker.spotify.com/v1/event",
                page,
                "xmlhttprequest",
                "OPTIONS",
            );
            assert!(!preflight.blocked, "OPTIONS preflight must never be blocked");

            // Actual ads & trackers on Spotify remain blocked.
            let ad_doubleclick = engine.check_request_with_method(
                "https://ad.doubleclick.net/ddm/ad/spotify-banner",
                page,
                "image",
                "get",
            );
            assert!(ad_doubleclick.blocked, "doubleclick ad must remain blocked");

            let ad_tracker = engine.check_request_with_method(
                "https://adeventtracker.spotify.com/v1/event",
                page,
                "xmlhttprequest",
                "post",
            );
            assert!(ad_tracker.blocked, "adeventtracker must remain blocked");
        }
    }

    #[test]
    fn swap_engine_and_default_enabled_work() {
        let shields = ShieldsEngine::from_rules(["||ads-a.example^"]);
        assert!(
            shields
                .check_request("https://ads-a.example/x.js", "https://site.example/", "script")
                .blocked
        );
        assert!(
            !shields
                .check_request("https://ads-b.example/x.js", "https://site.example/", "script")
                .blocked
        );

        let replacement = updater::compile_rules(["||ads-b.example^"]);
        shields.swap_engine(replacement);
        assert!(
            !shields
                .check_request("https://ads-a.example/x.js", "https://site.example/", "script")
                .blocked
        );
        assert!(
            shields
                .check_request("https://ads-b.example/x.js", "https://site.example/", "script")
                .blocked
        );

        shields.set_default_enabled(false);
        assert!(
            !shields
                .check_request("https://ads-b.example/x.js", "https://site.example/", "script")
                .blocked
        );
    }

    #[test]
    fn internal_and_non_http_schemes_bypass_immediately() {
        // Even with a wildcard-blocking rule, non-http(s) and internal schemes must bypass.
        let shields = ShieldsEngine::from_rules(["||chrome-ui^", "||newtab^", "||doubleclick.net^"]);
        for url in [
            "chrome-ui://app/index.html",
            "CHROME-UI://app/chrome.js",
            "brave-ntp://newtab/index.html",
            "brave://newtab",
            "about:blank",
            "data:text/html,<h1>hi</h1>",
            "blob:https://example.com/1234",
            "javascript:void(0)",
            "file:///C:/Users/test/index.html",
            "wss://ad.doubleclick.net/socket",
            "",
        ] {
            assert!(!is_http_or_https(url), "expected non-http(s): {url}");
            assert!(
                !shields.check_request(url, "https://example.com/", "document").blocked,
                "non-http(s) URL must bypass shields: {url}"
            );
        }

        assert!(is_http_or_https("http://example.com/"));
        assert!(is_http_or_https("HTTPS://EXAMPLE.COM/path"));
    }

    #[test]
    fn extract_host_slice_and_cow_edge_cases() {
        assert_eq!(extract_host_slice("https://example.com/path?x=1#top"), Some("example.com"));
        assert_eq!(extract_host_slice("http://Sub.Example.COM:8080/a"), Some("Sub.Example.COM"));
        assert_eq!(extract_host_slice("https://user:pass@cdn.example.org/js"), Some("cdn.example.org"));
        assert_eq!(extract_host_slice("http://[::1]:5173/app"), Some("[::1]"));
        assert_eq!(extract_host_slice("https://example.com./foo"), Some("example.com"));
        assert_eq!(extract_host_slice("example.com:443/bar"), Some("example.com"));
        assert_eq!(extract_host_slice("example.com"), Some("example.com"));
        assert_eq!(extract_host_slice("about:blank"), None);
        assert_eq!(extract_host_slice("data:text/plain;base64,SGk="), None);
        assert_eq!(extract_host_slice("   "), None);

        // Zero-alloc Cow::Borrowed for already-lowercase ASCII hosts.
        assert!(matches!(
            extract_host_cow("https://example.com/page"),
            Some(Cow::Borrowed("example.com"))
        ));
        // Lowercased Cow::Owned when uppercase characters appear.
        assert_eq!(
            extract_host_cow("https://Example.COM/page").as_deref(),
            Some("example.com")
        );
        // Non-ASCII IDN falls back cleanly to Url::parse (punycode).
        assert_eq!(
            extract_domain("https://bücher.example/path").as_deref(),
            Some("xn--bcher-kva.example")
        );
    }
}
