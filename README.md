# brave-rust

[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20WebView2-0078D6?logo=windows)](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)
[![Shields](https://img.shields.io/badge/Adblock-adblock--rust-FB542B)](https://github.com/brave/adblock-rust)
[![Release Size](https://img.shields.io/badge/Release%20Binary-4.10%20MB-2ea44f)](#performance--memory-benchmarks)
[![Tests](https://img.shields.io/badge/Tests-40%2F40%20Passing-brightgreen)](#verification)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

A lightweight, Windows-first desktop browser written in **Rust**, combining **WebView2**, Brave's native **`adblock-rust`** engine, a **Zero-WebView New Tab Page**, and an aggressive-smart **Hybrid Memory Saver** — delivering an authentic Brave Dark & Private Mode experience with **zero Crypto, Rewards, News, or AI bloat**.

---

## Screenshots & Live Proof

All screenshots below were captured directly from the compiled Windows release binary (`target\release\brave-rust.exe --portable`) running live on Windows 11 with WebView2 Runtime.

### Authentic Brave Dark UI & Zero-WebView New Tab Page
Frameless Windows 11 window (`DWMWA_WINDOW_CORNER_PREFERENCE` rounded corners + dark hairline border), custom Brave Dark chrome, exact Brave Lion SVG & embedded multi-res `.ico`, live Eco/RAM pill, and Zero-WebView integrated New Tab Page (**0 extra WebView2 processes or RAM for New Tabs**).

![brave-rust New Tab Page and Brave Dark UI](docs/screenshots/ntp-brave-ui.png)

### Live Multi-Site Browsing (6 Tabs Active with Automatic LRU Sleep)
Loading 6 real sites (`example.com`, `rust-lang.org`, `en.wikipedia.org`, `github.com/brave/adblock-rust`, `docs.rs`, `news.ycombinator.com`): the 4-live-tab LRU budget automatically unloads the oldest 2 background tabs (`🌙` badge) while keeping total Working Set at **209.4 MB** (`203 MB` on the live Eco pill).

![brave-rust 6-tab multi-site browsing](docs/screenshots/multitab-active.png)

### One-Click "Free RAM Now" (Instant Memory Reclamation)
Clicking the toolbar `🍃 Eco` pill (or **Free RAM Now** in Settings) immediately unloads all inactive background tabs and trims process-tree working sets via Win32 `K32EmptyWorkingSet`, dropping the live session from **11 processes / 209.4 MB WS -> 8 processes / 117.6 MB WS** (`82 MB` Eco pill, **-48.8% Private RAM**).

![brave-rust 6-tab session after Free RAM Now](docs/screenshots/multitab-eco-freed.png)

---

## Performance & Memory Benchmarks

Measured on Windows 11 (125% DPI, `1600×1025` client) using `target\release\brave-rust.exe --portable` with full compiled EasyList + EasyPrivacy `NetworkOnly` filter engine loaded:

| Scenario | Process Count | Total Working Set | Total Private Commit | Notes |
|---|---:|---:|---:|---|
| Brave Desktop (reference Task Manager) | 20 | 1,321.0 MB | — | Standard Chromium-based desktop browser |
| `brave-rust` — 1-Tab Idle (Zero-WebView NTP) | **7** | **394.1 MB** | **305.4 MB** | Rust host process: **10.35 MB** private / **36.34 MB** WS |
| `brave-rust` — 6-Tab Multi-Site Browsing | **11** | **209.4 MB** | **800.9 MB** | Auto-unloaded 2 oldest tabs via 4-tab LRU cap (`203 MB` Eco pill) |
| `brave-rust` — 6-Tab After **Free RAM Now** | **8** | **117.6 MB** | **409.8 MB** | **-3 procs**, **-43.8% WS**, **-48.8% Private** (`82 MB` Eco pill) |

### Verification
- **Release Binary Size**: **`4.10 MB`** (`4,301,312` bytes) with `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, Windows SChannel OS roots (`native-tls-no-default`), and embedded multi-res `16/32/48/64px` `.ico`.
- **Unit Tests**: **`40 / 40` passing** (`cargo test` covering config, SQLite storage & PRAGMAs, Shields blocking/HTTPS/serialization, Memory Saver policies, UI asset/IPC formatting, and Win32 process-tree sampling).
- **Static Analysis**: **`0` warnings** under `cargo clippy --all-targets -- -D warnings`.

---

## Key Features

- **Native Brave Shields (`adblock-rust`)**:
  - Hooks directly into WebView2's `WebResourceRequested` COM event (`*`, `ALL`), returning empty `204 No Content` responses for matched ads/trackers with real-time coalesced counter updates.
  - Zero-allocation HTTP/HTTPS hot-path pre-filter + `RuleTypes::NetworkOnly` filter parsing.
  - Bundled offline starter rules for immediate first-launch protection plus a 24h asynchronous background updater fetching **EasyList** & **EasyPrivacy** over Windows SChannel and persisting a fast-loading binary `adblock.dat` cache.
  - Per-domain Shields toggle (persisted in SQLite) and automatic **HTTP -> HTTPS** upgrade (skipping localhost / `.local` / private LAN IPs).
- **Zero-WebView Integrated New Tab Page**:
  - Rendered directly inside the Chrome UI layer (`#ntp-view`) whenever the active tab is `brave://newtab` — eliminating extra WebView2 controllers, renderer processes, and RAM overhead.
- **Hybrid Memory Saver + Win32 Eco Telemetry**:
  - **60s idle** -> native WebView2 `ICoreWebView2_3::TrySuspend` + `MemoryUsageLevel::Low` (DOM & scroll preserved).
  - **5m idle or >4 live content tabs (LRU)** -> full WebView teardown (`0 MB`, metadata preserved, recreated seamlessly on tab click).
  - Active, audible (`ICoreWebView2_8::IsDocumentPlayingAudio`), pinned, and internal tabs are never slept.
  - Live process-tree RAM/process meter (`CreateToolhelp32Snapshot` + `K32GetProcessMemoryInfo`), one-click **Free RAM Now** (`K32EmptyWorkingSet`), and automatic Windows **EcoQoS** (`ProcessPowerThrottling`) when unfocused.
- **Multi-Window Normal & Private Mode (`Ctrl+Shift+N`)**:
  - Shared single `ICoreWebView2Environment` with WebView2 `IsInPrivateModeEnabled` (`with_incognito(true)`), distinct Brave purple theme, and strictly **zero SQLite writes** in Private Mode.
- **Fast Local SQLite Persistence (`WAL`)**:
  - Bookmarks, History, Omnibox autocomplete (frequency + recency ranked), per-site Shields exceptions, stats, and settings backed by bundled SQLite (`WAL`, `temp_store = MEMORY`, `4 MB` cache cap, prepared statement cache).
- **Portable & Standard Data Modes**:
  - Default storage in `%LOCALAPPDATA%\brave-rust`, or run with `--portable` to keep all data in `./data`.
- **Clean, Zero-Bloat Design**:
  - Pure vanilla HTML/CSS/ES6 Chrome UI embedded at compile time via `include_str!`; deterministic `WS_CLIPSIBLINGS` HWND z-order with zero clipping; no Crypto, Rewards, News, or AI bloat.

---

## Architecture

```text
brave-rust/
├── build.rs                 # Zero-dependency multi-res .ico generator & Windows rc.exe resource hook
├── src/
│   ├── main.rs              # Entry point
│   ├── lib.rs               # Crate module exports
│   ├── types.rs             # Shared domain models, AppSettings, MemoryInfo, IpcCommand & UiEvent
│   ├── config.rs            # CLI (--portable), data paths, omnibox normalization, procedural Brave icon
│   ├── storage.rs           # Bundled SQLite (WAL, cached statements, bookmarks, history, autocomplete)
│   ├── memory_saver.rs      # Hybrid 60s Suspend / 5m & 4-tab LRU Unload policy + Force Unload
│   ├── shields/
│   │   ├── mod.rs           # Thread-safe adblock-rust engine, zero-alloc hot path, HTTPS upgrade
│   │   ├── bundled_rules.rs # Curated offline ad/tracker starter filter list
│   │   └── updater.rs       # Async EasyList/EasyPrivacy SChannel updater & adblock.dat cache
│   ├── ui/
│   │   ├── mod.rs           # Compile-time embedded assets & custom-protocol asset resolver
│   │   ├── chrome.{html,css,js}  # Authentic Brave Dark/Private frameless chrome, Zero-WebView NTP, side panels
│   │   └── newtab.{html,css,js}  # Standalone Brave-style New Tab assets
│   ├── webview/
│   │   ├── mod.rs           # Cross-platform ChildWebView abstraction & shared WebViewProfilePool
│   │   └── windows.rs       # WebView2 COM hooks (Shields, TrySuspend/Audio, DWM, EcoQoS, RAM meter)
│   └── app.rs               # Multi-window tao event loop, non-overlapping layout, coalesced IPC/stats
└── docs/screenshots/        # Verified live release screenshots
```

---

## Build & Run

### Prerequisites
- **Windows 10 / 11** with **Microsoft Edge WebView2 Runtime** (pre-installed on Windows 11).
- **Rust toolchain** (`rustup`, MSVC target `x86_64-pc-windows-msvc`).

### Build
```powershell
# Run all unit tests
cargo test

# Lint check (zero warnings)
cargo clippy --all-targets -- -D warnings

# Optimized release build (~4.1 MB executable)
cargo build --release
```

### Run
```powershell
# Standard mode (stores profile in %LOCALAPPDATA%\brave-rust)
.\target\release\brave-rust.exe

# Portable mode (stores profile, SQLite DB & adblock.dat in .\data)
.\target\release\brave-rust.exe --portable
```

### Keyboard Shortcuts
| Shortcut | Action |
|---|---|
| `Ctrl+T` | New Tab (Zero-WebView NTP) |
| `Ctrl+W` | Close active tab |
| `Ctrl+N` | New Normal Window |
| `Ctrl+Shift+N` | New Private Window (`InPrivate`) |
| `Ctrl+L` / `Alt+D` | Focus Omnibox |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / Previous tab |
| `F5` / `Ctrl+R` | Reload active tab |
| `Alt+Left` / `Alt+Right` | Back / Forward |

---

## Disclaimer

`brave-rust` is an independent, experimental open-source project built in Rust for learning and lightweight Windows browsing. It is **not affiliated with, endorsed by, or sponsored by Brave Software, Inc.** "Brave" and the Brave Lion mark belong to Brave Software, Inc.

## License

Licensed under the [MIT License](LICENSE).
