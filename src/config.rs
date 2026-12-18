use std::path::{Path, PathBuf};

use url::{form_urlencoded, Url};

use crate::types::{SearchEngine, NEWTAB_URL};

const APP_DIR_NAME: &str = "brave-rust";
pub const MAX_WALLPAPER_BYTES: usize = 8 * 1024 * 1024; // 8 MiB

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub portable: bool,
    pub data_dir: PathBuf,
    pub startup_urls: Vec<String>,
}

impl AppConfig {
    /// Parse CLI arguments from `std::env::args()`.
    pub fn from_args() -> Self {
        Self::from_args_iter(std::env::args().skip(1))
    }

    /// Parse CLI flags and startup URLs from an iterator (test-friendly).
    pub fn from_args_iter<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut portable = false;
        let mut startup_urls = Vec::new();
        for arg in args {
            let value = arg.as_ref();
            if value == "--portable" {
                portable = true;
            } else if value.starts_with('-') {
                // Ignore other flags such as `--new-window` or unknown options.
                continue;
            } else if let Some(url) = parse_startup_url(value) {
                startup_urls.push(url);
            }
        }
        let mut cfg = Self::with_portable(portable);
        cfg.startup_urls = startup_urls;
        cfg
    }

    /// Build config for either portable (`./data`) or standard (`%LOCALAPPDATA%\brave-rust`) mode.
    pub fn with_portable(portable: bool) -> Self {
        let data_dir = if portable {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("data")
        } else {
            dirs::data_local_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(APP_DIR_NAME)
        };
        Self {
            portable,
            data_dir,
            startup_urls: Vec::new(),
        }
    }

    /// Ensure data, WebView2, and wallpapers directories exist on disk.
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(self.webview_data_dir())?;
        std::fs::create_dir_all(self.wallpapers_dir())?;
        Ok(())
    }

    /// Path to SQLite database file.
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("brave-rust.db")
    }

    /// Path to persistent WebView2 user data directory (Normal windows).
    pub fn webview_data_dir(&self) -> PathBuf {
        self.data_dir.join("webview2")
    }

    /// Path to cached binary adblock engine snapshot (`adblock.dat`).
    pub fn adblock_cache_path(&self) -> PathBuf {
        self.data_dir.join("adblock.dat")
    }

    /// Directory storing user-uploaded custom wallpapers.
    pub fn wallpapers_dir(&self) -> PathBuf {
        self.data_dir.join("wallpapers")
    }

    /// Decode, validate (PNG/JPEG/WEBP magic bytes, `<= 8 MiB`), and atomically persist a custom wallpaper.
    /// Returns the safe filename (e.g. `"custom.png"`).
    pub fn save_custom_wallpaper(&self, data_base64: &str) -> Result<String, String> {
        let bytes = decode_base64_image(data_base64, MAX_WALLPAPER_BYTES)?;
        let (ext, _mime) = detect_wallpaper_format(&bytes).ok_or_else(|| {
            "Unsupported image format: only PNG, JPEG, and WEBP images are allowed".to_string()
        })?;

        let dir = self.wallpapers_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("failed to create wallpapers directory: {e}"))?;

        let filename = format!("custom.{ext}");
        let target_path = dir.join(&filename);
        let tmp_path = dir.join(format!("custom.{ext}.tmp"));

        std::fs::write(&tmp_path, &bytes)
            .map_err(|e| format!("failed writing wallpaper temp file: {e}"))?;
        if target_path.exists() {
            let _ = std::fs::remove_file(&target_path);
        }
        std::fs::rename(&tmp_path, &target_path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_path);
            format!("failed finalizing wallpaper file: {e}")
        })?;

        // Clean up older custom.* formats so only the active uploaded wallpaper stays on disk.
        for other_ext in ["png", "jpg", "webp"] {
            if other_ext != ext {
                let old_path = dir.join(format!("custom.{other_ext}"));
                if old_path.exists() {
                    let _ = std::fs::remove_file(old_path);
                }
            }
        }

        Ok(filename)
    }

    /// Load a previously saved custom wallpaper by safe filename, returning `(mime, bytes)`.
    pub fn load_custom_wallpaper(&self, filename: &str) -> Option<(&'static str, Vec<u8>)> {
        if !is_safe_wallpaper_filename(filename) {
            return None;
        }
        let path = self.wallpapers_dir().join(filename);
        let bytes = std::fs::read(&path).ok()?;
        if bytes.len() > MAX_WALLPAPER_BYTES {
            return None;
        }
        let (_ext, mime) = detect_wallpaper_format(&bytes)?;
        Some((mime, bytes))
    }
}

/// Parse a CLI positional argument into a navigable startup URL.
/// Accepts `http://`, `https://`, `file://`, and existing local `.html`/`.htm` files.
pub fn parse_startup_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let parsed = Url::parse(trimmed).ok()?;
        if parsed.host_str().is_some() {
            return Some(parsed.into());
        }
        return None;
    }

    if lower.starts_with("file://") {
        let parsed = Url::parse(trimmed).ok()?;
        return Some(parsed.into());
    }

    let path = Path::new(trimmed);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    if matches!(ext.as_deref(), Some("html" | "htm")) && path.is_file() {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().ok()?.join(path)
        };
        let canonical = std::fs::canonicalize(&abs).unwrap_or(abs);
        let clean_path = strip_windows_verbatim_prefix(&canonical);
        return Url::from_file_path(&clean_path).ok().map(String::from);
    }

    None
}

fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(s) = path.to_str() {
            if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
                return PathBuf::from(format!(r"\\{stripped}"));
            }
            if let Some(stripped) = s.strip_prefix(r"\\?\") {
                return PathBuf::from(stripped);
            }
        }
    }
    path.to_path_buf()
}

/// Validate a single filename segment (no path separators, no `..`, safe extension).
pub fn is_safe_wallpaper_filename(filename: &str) -> bool {
    if filename.is_empty()
        || filename.len() > 64
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.starts_with('.')
    {
        return false;
    }
    let valid_chars = filename
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if !valid_chars {
        return false;
    }
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".webp")
}

/// Detect PNG, JPEG, or WEBP strictly by magic bytes (rejecting SVG, HTML, scripts, etc.).
pub fn detect_wallpaper_format(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some(("png", "image/png"));
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(("jpg", "image/jpeg"));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("webp", "image/webp"));
    }
    None
}

/// Zero-dependency RFC 4648 standard base64 decoder with optional `data:...;base64,` prefix stripping
/// and early decoded-size limit enforcement.
pub fn decode_base64_image(input: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let trimmed = input.trim();
    let payload = if let Some(rest) = trimmed.strip_prefix("data:") {
        let Some((meta, b64)) = rest.split_once(',') else {
            return Err("Invalid data URI: missing comma separator".to_string());
        };
        if !meta.to_ascii_lowercase().ends_with(";base64") {
            return Err("Invalid data URI: expected base64 encoding".to_string());
        }
        b64
    } else {
        trimmed
    };

    let mut out = Vec::with_capacity((payload.len() / 4).saturating_mul(3).min(max_bytes + 3));
    let mut buf = [0u8; 4];
    let mut len = 0usize;
    let mut padding = 0usize;

    for b in payload.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if padding > 0 && b != b'=' {
            return Err("Invalid base64: unexpected data after padding".to_string());
        }
        if b == b'=' {
            if len < 2 {
                return Err("Invalid base64 padding".to_string());
            }
            buf[len] = 0;
            len += 1;
            padding += 1;
        } else {
            let val = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err("Invalid base64 character".to_string()),
            };
            buf[len] = val;
            len += 1;
        }

        if len == 4 {
            let n = ((buf[0] as u32) << 18)
                | ((buf[1] as u32) << 12)
                | ((buf[2] as u32) << 6)
                | (buf[3] as u32);
            let emit = match padding {
                0 => 3,
                1 => 2,
                2 => 1,
                _ => return Err("Invalid base64 padding".to_string()),
            };
            if out.len() + emit > max_bytes {
                return Err(format!(
                    "Wallpaper exceeds maximum allowed size of {} MiB",
                    max_bytes / (1024 * 1024)
                ));
            }
            out.push(((n >> 16) & 0xFF) as u8);
            if emit >= 2 {
                out.push(((n >> 8) & 0xFF) as u8);
            }
            if emit == 3 {
                out.push((n & 0xFF) as u8);
            }
            len = 0;
            if padding > 0 {
                break;
            }
        }
    }

    if len != 0 {
        return Err("Invalid base64 length".to_string());
    }
    if out.is_empty() {
        return Err("Empty wallpaper payload".to_string());
    }
    Ok(out)
}

/// Build a search URL for the selected search engine (default: Google Search).
pub fn build_search_url(query: &str, engine: &SearchEngine) -> String {
    let encoded: String = form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
    match engine {
        SearchEngine::Brave => format!("https://search.brave.com/search?q={encoded}"),
        SearchEngine::DuckDuckGo => format!("https://duckduckgo.com/?q={encoded}"),
        SearchEngine::Google => format!("https://www.google.com/search?q={encoded}"),
        SearchEngine::Custom(template) => {
            if template.contains("{query}") {
                template.replace("{query}", &encoded)
            } else if template.contains("%s") {
                template.replace("%s", &encoded)
            } else {
                format!("{template}{encoded}")
            }
        }
    }
}

/// Normalize raw omnibox input into a navigable URL or search query URL.
pub fn normalize_omnibox_input(input: &str, engine: &SearchEngine) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return NEWTAB_URL.to_string();
    }

    let lower = trimmed.to_ascii_lowercase();

    // Internal or explicit special schemes pass through as-is.
    if lower.starts_with("brave://")
        || lower.starts_with("chrome-ui://")
        || lower.starts_with("brave-ntp://")
        || lower.starts_with("about:")
        || lower.starts_with("file://")
        || lower.starts_with("data:")
    {
        return trimmed.to_string();
    }

    // Explicit http(s) URLs.
    if lower.starts_with("http://") || lower.starts_with("https://") {
        if let Ok(parsed) = Url::parse(trimmed) {
            return parsed.into();
        }
    }

    // If input contains whitespace, it is always a search query.
    if trimmed.chars().any(char::is_whitespace) {
        return build_search_url(trimmed, engine);
    }

    // Localhost / loopback with optional port or path -> default http://
    if lower == "localhost"
        || lower.starts_with("localhost:")
        || lower.starts_with("localhost/")
        || lower.starts_with("127.0.0.1")
        || lower.starts_with("[::1]")
    {
        let candidate = format!("http://{trimmed}");
        if let Ok(parsed) = Url::parse(&candidate) {
            return parsed.into();
        }
    }

    // Bare domain or IPv4 address (e.g. `example.com`, `github.com/rust-lang`, `192.168.1.1:8080`).
    if looks_like_host(trimmed) {
        let candidate = format!("https://{trimmed}");
        if let Ok(parsed) = Url::parse(&candidate) {
            if parsed.host_str().is_some() {
                return parsed.into();
            }
        }
    }

    build_search_url(trimmed, engine)
}

fn looks_like_host(input: &str) -> bool {
    let host_part = input
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if host_part.is_empty() || host_part.starts_with('.') || host_part.ends_with('.') {
        return false;
    }

    // Strip optional :port for host validation.
    let host_only = match host_part.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host_part,
    };

    if !host_only.contains('.') {
        return false;
    }

    let mut labels = host_only.split('.');
    let Some(last) = host_only.rsplit('.').next() else {
        return false;
    };

    // Allow numeric IPv4 or alphabetic TLD of at least 2 chars.
    let is_ipv4 = host_only
        .split('.')
        .all(|part| !part.is_empty() && part.parse::<u8>().is_ok())
        && host_only.split('.').count() == 4;
    let valid_tld = last.len() >= 2 && last.chars().all(|c| c.is_ascii_alphabetic());

    if !is_ipv4 && !valid_tld {
        return false;
    }

    labels.all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

/// Extract lowercase host/domain from a URL string (used for per-site Shields rules).
pub fn extract_domain(url_str: &str) -> Option<String> {
    let parsed = Url::parse(url_str).ok()?;
    parsed.host_str().map(|h| h.to_ascii_lowercase())
}

/// Generate a crisp 48x48 RGBA geometric Brave-Orange Lion icon (zero external image crates).
pub fn app_icon_rgba() -> (Vec<u8>, u32, u32) {
    let size = 48u32;
    (rasterize_lion_icon(size), size, size)
}

/// Rasterize the exact Brave Lion icon (matching the official silhouette & gradient) at `size x size` RGBA with 4x4 supersampling.
#[allow(clippy::approx_constant)]
pub fn rasterize_lion_icon(size: u32) -> Vec<u8> {
    // 1. Exact outer orange-red Brave Lion mane silhouette (36 vertices, symmetric around x = 0.5)
    const MANE: &[(f32, f32)] = &[
        (0.3616, 0.0405),
        (0.6384, 0.0405),
        (0.7198, 0.1311),
        (0.7675, 0.1262),
        (0.7938, 0.1292),
        (0.8104, 0.1350),
        (0.8221, 0.1428),
        (0.8854, 0.2091),
        (0.8650, 0.2588),
        (0.8650, 0.2656),
        (0.8893, 0.3309),
        (0.8913, 0.3446),
        (0.7948, 0.7110),
        (0.7734, 0.7656),
        (0.7568, 0.7890),
        (0.7178, 0.8231),
        (0.5336, 0.9478),
        (0.5063, 0.9605),
        (0.4937, 0.9605),
        (0.4664, 0.9478),
        (0.2822, 0.8231),
        (0.2432, 0.7890),
        (0.2266, 0.7656),
        (0.2052, 0.7110),
        (0.1087, 0.3446),
        (0.1107, 0.3309),
        (0.1350, 0.2656),
        (0.1350, 0.2588),
        (0.1146, 0.2091),
        (0.1779, 0.1428),
        (0.1896, 0.1350),
        (0.2062, 0.1292),
        (0.2325, 0.1262),
        (0.2802, 0.1311),
    ];

    // Subtle upper crown / ear-top shading band
    const CROWN_BAND: &[(f32, f32)] = &[
        (0.3616, 0.0405),
        (0.6384, 0.0405),
        (0.7198, 0.1311),
        (0.7675, 0.1262),
        (0.8104, 0.1350),
        (0.8221, 0.1428),
        (0.7600, 0.1600),
        (0.7000, 0.1915),
        (0.5000, 0.1820),
        (0.3000, 0.1915),
        (0.2400, 0.1600),
        (0.1779, 0.1428),
        (0.1896, 0.1350),
        (0.2325, 0.1262),
        (0.2802, 0.1311),
    ];

    // 2. Exact sculpted white upper lion face (includes forehead, temples, cheeks, muzzle puffs, nose bridge, and negative-space eye-hooks/nose/mouth)
    const WHITE_FACE: &[(f32, f32)] = &[
        (0.5000, 0.1818),
        (0.5341, 0.1876),
        (0.5936, 0.2071),
        (0.6228, 0.2052),
        (0.6993, 0.1915),
        (0.7646, 0.2754),
        (0.7987, 0.3309),
        (0.8016, 0.3407),
        (0.8006, 0.3533),
        (0.7919, 0.3728),
        (0.6925, 0.4761),
        (0.6827, 0.4907),
        (0.6817, 0.5073),
        (0.6973, 0.5482),
        (0.6964, 0.5794),
        (0.6808, 0.6057),
        (0.6535, 0.6282),
        (0.6428, 0.6311),
        (0.6252, 0.6282),
        (0.5687, 0.5999),
        (0.5424, 0.5794),
        (0.5190, 0.5560),
        (0.5102, 0.5385),
        (0.5141, 0.5307),
        (0.5268, 0.5190),
        (0.5979, 0.4742),
        (0.6087, 0.4654),
        (0.6126, 0.4586),
        (0.6096, 0.4410),
        (0.5823, 0.3933),
        (0.5745, 0.3748),
        (0.5726, 0.3562),
        (0.5775, 0.3465),
        (0.5921, 0.3358),
        (0.6087, 0.3280),
        (0.7051, 0.2929),
        (0.7090, 0.2900),
        (0.7081, 0.2861),
        (0.6496, 0.2793),
        (0.6184, 0.2793),
        (0.5453, 0.2997),
        (0.5395, 0.3085),
        (0.5395, 0.3202),
        (0.5599, 0.4245),
        (0.5619, 0.4596),
        (0.5521, 0.4654),
        (0.5073, 0.4751),
        (0.4927, 0.4751),
        (0.4479, 0.4654),
        (0.4381, 0.4596),
        (0.4401, 0.4245),
        (0.4605, 0.3202),
        (0.4605, 0.3085),
        (0.4547, 0.2997),
        (0.3816, 0.2793),
        (0.3504, 0.2793),
        (0.2919, 0.2861),
        (0.2910, 0.2900),
        (0.2949, 0.2929),
        (0.3913, 0.3280),
        (0.4079, 0.3358),
        (0.4225, 0.3465),
        (0.4274, 0.3562),
        (0.4255, 0.3748),
        (0.4177, 0.3933),
        (0.3904, 0.4410),
        (0.3874, 0.4586),
        (0.3913, 0.4654),
        (0.4021, 0.4742),
        (0.4732, 0.5190),
        (0.4859, 0.5307),
        (0.4898, 0.5385),
        (0.4810, 0.5560),
        (0.4576, 0.5794),
        (0.4313, 0.5999),
        (0.3748, 0.6282),
        (0.3572, 0.6311),
        (0.3465, 0.6282),
        (0.3192, 0.6057),
        (0.3036, 0.5794),
        (0.3027, 0.5482),
        (0.3183, 0.5073),
        (0.3173, 0.4907),
        (0.3075, 0.4761),
        (0.2081, 0.3728),
        (0.1994, 0.3533),
        (0.1984, 0.3407),
        (0.2013, 0.3309),
        (0.2354, 0.2754),
        (0.3007, 0.1915),
        (0.3772, 0.2052),
        (0.4064, 0.2071),
        (0.4659, 0.1876),
    ];

    // 3. Exact white rounded-diamond chin
    const WHITE_CHIN: &[(f32, f32)] = &[
        (0.5000, 0.6135),
        (0.5214, 0.6194),
        (0.5604, 0.6360),
        (0.6169, 0.6652),
        (0.6247, 0.6730),
        (0.6238, 0.6779),
        (0.6169, 0.6847),
        (0.5361, 0.7461),
        (0.5146, 0.7665),
        (0.5030, 0.7724),
        (0.4970, 0.7724),
        (0.4854, 0.7665),
        (0.4639, 0.7461),
        (0.3831, 0.6847),
        (0.3762, 0.6779),
        (0.3753, 0.6730),
        (0.3831, 0.6652),
        (0.4396, 0.6360),
        (0.4786, 0.6194),
    ];

    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let inv = 1.0 / (size as f32);

    for py in 0..size {
        for px in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (px as f32 + (sx as f32 + 0.5) * 0.25) * inv;
                    let y = (py as f32 + (sy as f32 + 0.5) * 0.25) * inv;

                    if !point_in_poly(x, y, MANE) {
                        continue;
                    }

                    let (r, g, b) = if point_in_poly(x, y, WHITE_FACE)
                        || point_in_poly(x, y, WHITE_CHIN)
                    {
                        (255.0, 255.0, 255.0)
                    } else if point_in_poly(x, y, CROWN_BAND) {
                        // Subtle upper crown coral-red gradient (#FF3B1F -> #FF260A)
                        let t = ((x - 0.22) / 0.56).clamp(0.0, 1.0);
                        (255.0, 59.0 - 22.0 * t, 30.0 - 20.0 * t)
                    } else {
                        // Signature smooth left-orange (#FF5500) -> right-red (#FF2000) Brave gradient
                        let t = ((x - 0.34) / 0.28).clamp(0.0, 1.0);
                        (255.0, 85.0 - 53.0 * t, 0.0)
                    };

                    acc_r += r;
                    acc_g += g;
                    acc_b += b;
                    acc_a += 255.0;
                }
            }

            let idx = ((py * size + px) * 4) as usize;
            if acc_a > 0.0 {
                let samples = acc_a / 255.0;
                rgba[idx] = (acc_r / samples).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (acc_g / samples).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (acc_b / samples).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = (acc_a / 16.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    rgba
}

fn point_in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersects = ((yi > y) != (yj > y))
            && (x < (xj - xi) * (y - yi) / (yj - yi) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_flag_resolves_local_data_dir() {
        let cfg = AppConfig::from_args_iter(["--portable"]);
        assert!(cfg.portable);
        assert!(cfg.data_dir.ends_with("data"));
        assert!(cfg.db_path().ends_with("brave-rust.db"));
        assert!(cfg.webview_data_dir().ends_with("webview2"));
        assert!(cfg.adblock_cache_path().ends_with("adblock.dat"));
    }

    #[test]
    fn default_config_uses_app_dir_name() {
        let cfg = AppConfig::from_args_iter(std::iter::empty::<&str>());
        assert!(!cfg.portable);
        assert!(cfg.data_dir.ends_with(APP_DIR_NAME));
        assert!(cfg.startup_urls.is_empty());
    }

    #[test]
    fn cli_startup_urls_parse_flags_urls_and_local_html_files() {
        let cfg = AppConfig::from_args_iter([
            "--portable",
            "--new-window",
            "--unknown-flag=1",
            "https://example.com",
            "http://localhost:8080/test?q=1",
            "not-a-url-or-file",
        ]);
        assert!(cfg.portable);
        assert_eq!(
            cfg.startup_urls,
            vec![
                "https://example.com/".to_string(),
                "http://localhost:8080/test?q=1".to_string(),
            ]
        );

        let bare = AppConfig::from_args_iter(["https://rust-lang.org/learn"]);
        assert!(!bare.portable);
        assert_eq!(
            bare.startup_urls,
            vec!["https://rust-lang.org/learn".to_string()]
        );

        let tmp_html = std::env::temp_dir().join(format!(
            "brave_rust_cli_test_{}.html",
            std::process::id()
        ));
        std::fs::write(&tmp_html, "<!doctype html><title>Test</title>").unwrap();
        let html_arg = tmp_html.to_string_lossy().into_owned();
        let missing_html = std::env::temp_dir()
            .join(format!("brave_rust_missing_{}.htm", std::process::id()))
            .to_string_lossy()
            .into_owned();

        let local_cfg = AppConfig::from_args_iter([html_arg.as_str(), missing_html.as_str()]);
        assert_eq!(local_cfg.startup_urls.len(), 1);
        assert!(local_cfg.startup_urls[0].starts_with("file:///"));
        assert!(local_cfg.startup_urls[0].ends_with(".html"));

        let _ = std::fs::remove_file(&tmp_html);
    }

    #[test]
    fn normalize_urls_and_searches() {
        let engine = SearchEngine::default();
        assert_eq!(engine, SearchEngine::Google);
        assert_eq!(normalize_omnibox_input("", &engine), NEWTAB_URL);
        assert_eq!(
            normalize_omnibox_input("brave://newtab", &engine),
            "brave://newtab"
        );
        assert_eq!(
            normalize_omnibox_input("https://rust-lang.org", &engine),
            "https://rust-lang.org/"
        );
        assert_eq!(
            normalize_omnibox_input("github.com/brave/adblock-rust", &engine),
            "https://github.com/brave/adblock-rust"
        );
        assert_eq!(
            normalize_omnibox_input("localhost:3000/api", &engine),
            "http://localhost:3000/api"
        );
        assert_eq!(
            normalize_omnibox_input("rust webview2 tutorial", &engine),
            "https://www.google.com/search?q=rust+webview2+tutorial"
        );
        assert_eq!(
            normalize_omnibox_input("singleword", &engine),
            "https://www.google.com/search?q=singleword"
        );
    }

    #[test]
    fn search_engine_url_builders() {
        assert_eq!(
            build_search_url("hello world", &SearchEngine::Brave),
            "https://search.brave.com/search?q=hello+world"
        );
        assert_eq!(
            build_search_url("hello world", &SearchEngine::DuckDuckGo),
            "https://duckduckgo.com/?q=hello+world"
        );
        assert_eq!(
            build_search_url("hello world", &SearchEngine::Google),
            "https://www.google.com/search?q=hello+world"
        );
        assert_eq!(
            build_search_url(
                "rust",
                &SearchEngine::Custom("https://kagi.com/search?q={query}".into())
            ),
            "https://kagi.com/search?q=rust"
        );
    }

    #[test]
    fn extract_domain_lowercases_host() {
        assert_eq!(
            extract_domain("https://Sub.Example.COM/path?a=1"),
            Some("sub.example.com".to_string())
        );
        assert_eq!(extract_domain("not a url"), None);
    }

    #[test]
    fn app_icon_rgba_renders_non_empty_brave_shield() {
        let (rgba, w, h) = app_icon_rgba();
        assert_eq!(w, 48);
        assert_eq!(h, 48);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        // Center pixel is opaque, top-left corner is transparent
        assert_eq!(rgba[3], 0);
        let center = ((h / 2 * w + w / 2) * 4) as usize;
        assert_eq!(rgba[center + 3], 255);
    }

    #[test]
    fn base64_and_wallpaper_validation_roundtrip() {
        // Minimal valid magic headers for PNG, JPEG, WEBP
        // PNG: 89 50 4E 47 0D 0A 1A 0A -> iVBORw0KGgo=
        let png = decode_base64_image("data:image/png;base64,iVBORw0KGgo=", 1024).unwrap();
        assert_eq!(detect_wallpaper_format(&png), Some(("png", "image/png")));

        // JPEG: FF D8 FF E0 00 10 -> /9j/4AAQ
        let jpg = decode_base64_image("/9j/4AAQ", 1024).unwrap();
        assert_eq!(detect_wallpaper_format(&jpg), Some(("jpg", "image/jpeg")));

        // WEBP: "RIFF\0\0\0\0WEBP" -> UklGRgAAAABXRUJQ
        let webp = decode_base64_image("UklGRgAAAABXRUJQ", 1024).unwrap();
        assert_eq!(detect_wallpaper_format(&webp), Some(("webp", "image/webp")));

        // Reject HTML / SVG payloads
        let html = decode_base64_image("PHN2Zz48L3N2Zz4=", 1024).unwrap();
        assert_eq!(detect_wallpaper_format(&html), None);

        // Reject oversized payloads early
        assert!(decode_base64_image("iVBORw0KGgo=", 4).is_err());
        assert!(decode_base64_image("!!!not-base64!!!", 1024).is_err());

        // Safe filename checks
        assert!(is_safe_wallpaper_filename("custom.png"));
        assert!(is_safe_wallpaper_filename("custom.webp"));
        assert!(!is_safe_wallpaper_filename("../custom.png"));
        assert!(!is_safe_wallpaper_filename("sub/custom.png"));
        assert!(!is_safe_wallpaper_filename("evil.svg"));
        assert!(!is_safe_wallpaper_filename(".hidden.png"));

        // Save & reload roundtrip on temp config dir
        let tmp_dir = std::env::temp_dir().join(format!(
            "brave_rust_wallpaper_test_{}",
            std::process::id()
        ));
        let cfg = AppConfig {
            portable: true,
            data_dir: tmp_dir.clone(),
            startup_urls: Vec::new(),
        };
        assert!(cfg.save_custom_wallpaper("PHN2Zz48L3N2Zz4=").is_err());

        let saved = cfg
            .save_custom_wallpaper("data:image/png;base64,iVBORw0KGgo=")
            .unwrap();
        assert_eq!(saved, "custom.png");
        let (mime, loaded) = cfg.load_custom_wallpaper(&saved).unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(loaded, png);
        assert!(cfg.load_custom_wallpaper("../custom.png").is_none());

        // Saving a JPEG replaces previous custom.png cleanly
        let saved_jpg = cfg.save_custom_wallpaper("/9j/4AAQ").unwrap();
        assert_eq!(saved_jpg, "custom.jpg");
        assert!(cfg.load_custom_wallpaper("custom.png").is_none());
        assert_eq!(
            cfg.load_custom_wallpaper("custom.jpg").unwrap().0,
            "image/jpeg"
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
