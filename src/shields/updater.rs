//! Filter-list compilation, binary `.dat` snapshot persistence (<30ms startup),
//! and background EasyList + EasyPrivacy updater.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::regex_manager::RegexManagerDiscardPolicy;
use adblock::Engine;

use crate::shields::{bundled_rules, ShieldsEngine};

/// Upstream EasyList filter URL.
pub const EASYLIST_URL: &str = "https://easylist.to/easylist/easylist.txt";

/// Upstream EasyPrivacy filter URL.
pub const EASYPRIVACY_URL: &str = "https://easylist.to/easylist/easyprivacy.txt";

/// Skip remote download when cached `adblock.dat` is younger than 24 hours.
pub const CACHE_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// HTTP timeout per filter list download.
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// Upper bound on a single downloaded filter list (16 MiB) to bound peak RAM.
const MAX_REMOTE_LIST_BYTES: u64 = 16 * 1024 * 1024;

/// Upper bound on cached `adblock.dat` snapshot size (32 MiB) to guard against
/// corrupt or runaway cache files before reading into memory.
const MAX_CACHE_BYTES: u64 = 32 * 1024 * 1024;

/// Network-only parse options: skips cosmetic (`##`) rules that WebView2's
/// `WebResourceRequested` blocker never queries, cutting compiled `.dat` size
/// and in-memory RAM roughly in half.
#[inline]
fn network_only_parse_options() -> ParseOptions {
    ParseOptions {
        rule_types: RuleTypes::NetworkOnly,
        ..ParseOptions::default()
    }
}

/// Compile an iterator of Adblock filter lines into an `adblock::Engine`.
pub fn compile_rules<I, S>(lines: I) -> Engine
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut text = String::new();
    for line in lines {
        text.push_str(line.as_ref());
        text.push('\n');
    }
    compile_filter_lists([text])
}

/// Configure aggressive regex cache eviction so rarely triggered compiled
/// regex filters do not accumulate RAM over long browsing sessions.
pub(crate) fn apply_low_ram_policy(engine: &Engine) {
    engine.set_regex_discard_policy(RegexManagerDiscardPolicy {
        cleanup_interval: Duration::from_secs(30),
        discard_unused_time: Duration::from_secs(60),
    });
}

/// Compile one or more raw filter-list text blobs into an `adblock::Engine`.
pub fn compile_filter_lists<I, S>(lists: I) -> Engine
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut filter_set = FilterSet::new(false);
    let opts = network_only_parse_options();
    for list in lists {
        filter_set.add_filter_list(list.into(), opts);
    }
    let engine = Engine::new_with_filter_set(filter_set);
    apply_low_ram_policy(&engine);
    engine
}

/// Compile the offline bundled starter rules into an `adblock::Engine`.
pub fn compile_bundled_engine() -> Engine {
    compile_filter_lists([bundled_rules::BUNDLED_RULES])
}

/// Serialize a compiled `adblock::Engine` to raw bytes suitable for `adblock.dat`.
pub fn serialize_engine(engine: &Engine) -> Result<Vec<u8>, String> {
    let bytes = engine.serialize();
    if bytes.is_empty() {
        Err("serialized adblock engine was empty".to_string())
    } else {
        Ok(bytes)
    }
}

/// Deserialize an `adblock::Engine` from raw `adblock.dat` bytes.
pub fn deserialize_engine(bytes: &[u8]) -> Result<Engine, String> {
    if bytes.is_empty() {
        return Err("empty adblock cache buffer".to_string());
    }
    let mut engine = Engine::default();
    engine
        .deserialize(bytes)
        .map_err(|e| format!("failed to deserialize adblock engine: {e:?}"))?;
    apply_low_ram_policy(&engine);
    Ok(engine)
}

/// Load a precompiled engine from `cache_path` (`adblock.dat`).
pub fn load_engine_from_cache(cache_path: &Path) -> Result<Engine, String> {
    let meta = fs::metadata(cache_path)
        .map_err(|e| format!("failed to stat {}: {e}", cache_path.display()))?;
    let len = meta.len();
    if len == 0 || len > MAX_CACHE_BYTES {
        return Err(format!(
            "invalid cache size ({len} bytes) for {}",
            cache_path.display()
        ));
    }
    let bytes = fs::read(cache_path)
        .map_err(|e| format!("failed to read {}: {e}", cache_path.display()))?;
    deserialize_engine(&bytes)
}

/// Atomically write a compiled engine snapshot to `cache_path` (`adblock.dat`).
pub fn save_engine_to_cache(cache_path: &Path, engine: &Engine) -> Result<(), String> {
    if let Some(parent) = cache_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create cache dir {}: {e}", parent.display()))?;
    }

    let tmp_path = cache_path.with_extension("dat.tmp");
    {
        let bytes = serialize_engine(engine)?;
        let mut file = File::create(&tmp_path)
            .map_err(|e| format!("failed to create temp cache {}: {e}", tmp_path.display()))?;
        file.write_all(&bytes)
            .map_err(|e| format!("failed to write temp cache {}: {e}", tmp_path.display()))?;
        // `bytes` is dropped immediately after writing, before rename.
    }

    // On Windows, fs::rename fails if destination exists; remove existing first.
    if cache_path.exists() {
        let _ = fs::remove_file(cache_path);
    }
    fs::rename(&tmp_path, cache_path)
        .map_err(|e| format!("failed to persist {}: {e}", cache_path.display()))
}

/// Load cached `adblock.dat` if valid (<30ms startup), else compile bundled rules.
pub fn load_engine_or_bundled(cache_path: &Path) -> Engine {
    match load_engine_from_cache(cache_path) {
        Ok(engine) => engine,
        Err(_) => compile_bundled_engine(),
    }
}

/// Returns `true` if `cache_path` exists, has a sane size, and was modified
/// less than `max_age` ago.
pub fn is_cache_fresh(cache_path: &Path, max_age: Duration) -> bool {
    let Ok(meta) = fs::metadata(cache_path) else {
        return false;
    };
    let len = meta.len();
    if len == 0 || len > MAX_CACHE_BYTES {
        return false;
    }
    let Ok(modified) = meta.modified() else {
        return false;
    };
    match SystemTime::now().duration_since(modified) {
        Ok(age) => age < max_age,
        // Clock skew into the future -> treat as fresh to avoid tight re-fetch loops.
        Err(_) => true,
    }
}

/// Spawn a background worker thread that refreshes EasyList + EasyPrivacy,
/// compiles them alongside bundled rules, atomically swaps the live
/// [`ShieldsEngine`], and persists `adblock.dat` for fast future startups.
///
/// Immediately exits without hitting the network if `cache_path` is <24h old.
pub fn spawn_background_update(cache_path: PathBuf, engine: ShieldsEngine) -> JoinHandle<()> {
    thread::Builder::new()
        .name("shields-updater".to_string())
        .spawn(move || {
            if is_cache_fresh(&cache_path, CACHE_MAX_AGE) {
                return;
            }
            if let Err(err) = refresh_lists_blocking(&cache_path, &engine) {
                eprintln!("[shields] background filter update skipped: {err}");
            }
        })
        .expect("failed to spawn shields-updater thread")
}

/// Blocking implementation of the filter-list refresh.
///
/// Streams EasyList and EasyPrivacy sequentially, strips comment/blank lines on
/// the fly, compiles into a network-only `Engine`, and immediately drops all
/// raw text buffers before serializing the compact `.dat` snapshot.
pub fn refresh_lists_blocking(cache_path: &Path, engine: &ShieldsEngine) -> Result<(), String> {
    let agent = build_agent();

    let compiled = {
        let opts = network_only_parse_options();
        let mut filter_set = FilterSet::new(false);
        filter_set.add_filter_list(bundled_rules::BUNDLED_RULES.to_string(), opts);

        // Fetch and move each list directly into `FilterSet` without cloning.
        let easylist = fetch_compact_filter_list(&agent, EASYLIST_URL)?;
        filter_set.add_filter_list(easylist, opts);

        let easyprivacy = fetch_compact_filter_list(&agent, EASYPRIVACY_URL)?;
        filter_set.add_filter_list(easyprivacy, opts);

        // Consumes `filter_set`, dropping all raw list Strings before returning.
        let engine = Engine::new_with_filter_set(filter_set);
        apply_low_ram_policy(&engine);
        engine
    };

    let _ = save_engine_to_cache(cache_path, &compiled);
    engine.swap_engine(compiled);
    Ok(())
}

fn build_agent_config() -> ureq::config::Config {
    let tls_config = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();

    ureq::Agent::config_builder()
        .timeout_global(Some(FETCH_TIMEOUT))
        .user_agent("brave-rust/0.1")
        .tls_config(tls_config)
        .build()
}

fn build_agent() -> ureq::Agent {
    ureq::Agent::new_with_config(build_agent_config())
}

/// Stream a remote filter list line-by-line, discarding empty/comment/header
/// lines so multi-MB comment blocks never sit in RAM.
fn fetch_compact_filter_list(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut response = agent
        .get(url)
        .call()
        .map_err(|e| format!("GET {url} failed: {e}"))?;

    let limited = response.body_mut().as_reader().take(MAX_REMOTE_LIST_BYTES);
    compact_filter_reader(limited)
        .map_err(|e| format!("failed reading body from {url}: {e}"))
}

fn compact_filter_reader<R: Read>(reader: R) -> std::io::Result<String> {
    let mut buf_reader = BufReader::new(reader);
    let mut out = String::new();
    let mut line = String::new();

    loop {
        line.clear();
        let n = buf_reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('!') || trimmed.starts_with('[') {
            continue;
        }
        out.push_str(trimmed);
        out.push('\n');
    }
    out.shrink_to_fit();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load_cache_roundtrip_and_freshness() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "brave_rust_updater_test_{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&tmp_dir);
        let cache_path = tmp_dir.join("adblock.dat");
        let _ = fs::remove_file(&cache_path);

        assert!(!is_cache_fresh(&cache_path, CACHE_MAX_AGE));

        let engine = compile_bundled_engine();
        save_engine_to_cache(&cache_path, &engine).expect("save cache");
        assert!(is_cache_fresh(&cache_path, CACHE_MAX_AGE));

        let loaded = load_engine_from_cache(&cache_path).expect("load cache");
        let req = adblock::request::Request::new(
            "https://ad.doubleclick.net/pixel.gif",
            "https://example.com/",
            "image",
            "get",
        )
        .unwrap();
        assert!(loaded.check_network_request(&req).should_block());

        let _ = fs::remove_file(&cache_path);
        let _ = fs::remove_dir(&tmp_dir);
    }

    #[test]
    fn corrupt_cache_falls_back_to_bundled() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "brave_rust_corrupt_cache_test_{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&tmp_dir);
        let cache_path = tmp_dir.join("corrupt.dat");
        fs::write(&cache_path, b"not-a-valid-adblock-snapshot").unwrap();

        let engine = load_engine_or_bundled(&cache_path);
        let req = adblock::request::Request::new(
            "https://www.google-analytics.com/analytics.js",
            "https://example.com/",
            "script",
            "get",
        )
        .unwrap();
        assert!(engine.check_network_request(&req).should_block());

        let _ = fs::remove_file(&cache_path);
        let _ = fs::remove_dir(&tmp_dir);
    }

    #[test]
    fn http_agent_uses_native_tls_provider() {
        let cfg = build_agent_config();
        assert_eq!(cfg.tls_config().provider(), ureq::tls::TlsProvider::NativeTls);
        assert!(matches!(
            cfg.tls_config().root_certs(),
            ureq::tls::RootCerts::PlatformVerifier
        ));
        let _agent = build_agent();
    }

    #[test]
    fn compact_reader_strips_comments_and_blanks() {
        let raw = b"[Adblock Plus 2.0]\n! Comment\n\n  ||ads.example^  \n! Another\n||tracker.example^\n";
        let compacted = compact_filter_reader(&raw[..]).expect("compact should succeed");
        assert_eq!(compacted, "||ads.example^\n||tracker.example^\n");
    }
}
