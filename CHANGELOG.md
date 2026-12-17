# Changelog

All notable changes to **brave-rust** are documented in this file.

## [0.1.0] - 2026-12-17

### Added
- **Multi-Window Windows Browser Shell (`tao` + `wry` + WebView2)**: Frameless Brave Dark & Private Purple windows with Windows 11 DWM rounded corners, dark hairline borders, deterministic `WS_CLIPSIBLINGS` z-order, and docked `320px` side panels (Shields, Bookmarks, History, Settings).
- **Native Brave Shields (`adblock-rust 0.13`)**: Real-time WebView2 `WebResourceRequested` COM blocking, `RuleTypes::NetworkOnly` filter engine, offline bundled starter rules, 24h async EasyList + EasyPrivacy updater over Windows SChannel (`adblock.dat` binary cache), per-domain toggles, and automatic HTTP → HTTPS upgrades.
- **Zero-WebView Integrated New Tab Page**: Rendered directly inside Chrome UI (`#ntp-view`) with 0 extra WebView2 controllers/processes for New Tabs.
- **Hybrid Memory Saver & Win32 Eco Telemetry**: `60s` idle `ICoreWebView2_3::TrySuspend`, `5m` idle or `>4` live content tab LRU full unload (protecting active, audio-playing, pinned, and internal tabs), live process-tree RAM/process meter, one-click **Free RAM Now** (`K32EmptyWorkingSet`), and automatic Windows EcoQoS (`ProcessPowerThrottling`).
- **Local SQLite Persistence (`WAL`)**: Bookmarks, history, frequency/recency-ranked omnibox autocomplete, per-site Shields exceptions, stats, and settings with `prepare_cached` queries, `--portable` (`./data`) and `%LOCALAPPDATA%\brave-rust` modes, and strictly zero SQLite writes in Private Windows (`Ctrl+Shift+N`).
- **Authentic Brave Lion Identity**: Symmetric cubic-Bezier SVG (`99.58%` IoU) across UI plus zero-dependency 4×4 supersampled `64/48/32/16px` `.ico` embedded in `brave-rust.exe` via `build.rs`.
- **CI/CD & Documentation**: GitHub Actions Windows CI (`cargo test`, `cargo clippy`, `cargo build --release`), tag-triggered Windows x64 Release workflow with `.zip` + `.sha256`, and verified live screenshots & RAM benchmarks.
