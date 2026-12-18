<div align="center">

<img src="assets/brave-rust.svg" width="128" alt="brave-rust logo" />

# brave-rust

**A lightweight, bloat-free Brave-inspired desktop browser for Windows, written in Rust.**

[📦 Downloads](#-downloads--installation) •
[⚡ Highlights](#-highlights) •
[✨ Showcase](#-showcase) •
[📊 Benchmarks](#-benchmarks) •
[📋 Features](#-feature-matrix--roadmap) •
[🏗️ Architecture](#️-architecture) •
[🛠️ Build & Run](#️-build--run) •
[❓ FAQ](#-faq)

[![Release](https://img.shields.io/github/v/release/AdhaRafi/brave-rust?include_prereleases&label=Release&color=FB542B)](https://github.com/AdhaRafi/brave-rust/releases/latest)
[![CI](https://github.com/AdhaRafi/brave-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/AdhaRafi/brave-rust/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Windows%2010%2F11-WebView2-0078D6?logo=windows)](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)
[![Shields](https://img.shields.io/badge/Shields-adblock--rust-FB542B)](https://github.com/brave/adblock-rust)
[![Binary Size](https://img.shields.io/badge/Release%20Exe-4.34%20MB-2ea44f)](#-benchmarks)
[![Tests](https://img.shields.io/badge/Tests-52%2F52%20Passing-brightgreen)](#-benchmarks)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

<br />

<img src="docs/screenshots/ntp-brave-ui.png" width="900" alt="brave-rust Brave Dark UI and Zero-WebView New Tab Page" />

</div>

> [!NOTE]
> **Disclaimer:** `brave-rust` is an independent, experimental open-source project written in Rust. It is **not affiliated with, endorsed by, or sponsored by Brave Software, Inc.** "Brave" and the Brave Lion mark belong to Brave Software, Inc.

---

## 📦 Downloads & Installation

### Prebuilt Windows Binary (Recommended)
Download the latest release package from [**GitHub Releases**](https://github.com/AdhaRafi/brave-rust/releases/latest):

1. Download `brave-rust-v0.2.0-windows-x86_64.zip` and `brave-rust-v0.2.0-windows-x86_64.zip.sha256`.
2. *(Optional)* Verify the SHA-256 checksum in PowerShell:
   ```powershell
   $expected = (Get-Content .\brave-rust-v0.2.0-windows-x86_64.zip.sha256).Split()[0].ToUpper()
   $actual = (Get-FileHash .\brave-rust-v0.2.0-windows-x86_64.zip -Algorithm SHA256).Hash
   if ($actual -eq $expected) { "SHA-256 OK: $actual" } else { "MISMATCH!" }
   ```
3. Extract and launch `brave-rust.exe` (uses `%LOCALAPPDATA%\brave-rust` by default), or launch in **Portable Mode** to keep all data in `.\data`:
   ```powershell
   .\brave-rust.exe --portable
   ```

> **Requirements:** Windows 10/11 (x64) with Microsoft Edge WebView2 Runtime (pre-installed on Windows 11).

### Set as Default Browser (Windows, No Admin Required)
Install `brave-rust.exe` to `%LOCALAPPDATA%\BraveRust`, add a Start Menu shortcut, register per-user `HKCU` `http`/`https`/`.html` handlers, and open **Windows Settings → Default Apps**:
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\install-default-browser.ps1
```
Then select **Brave Rust** and click **Set default**. External links clicked in other apps automatically open as new tabs in your running Brave Rust window.

To uninstall the per-user registration and binary (preserving your `%LOCALAPPDATA%\brave-rust` profile unless `-RemoveData` is passed):
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\uninstall-default-browser.ps1
```

---

## ⚡ Highlights

- **Tiny Native Footprint** — **`4.34 MB`** stripped fat-LTO release executable; Rust host process uses just **`10.35 MB`** private RAM even with full compiled EasyList + EasyPrivacy loaded.
- **21st.dev Liquid Glassmorphism + Custom Wallpapers** — Native Win11 DWM Acrylic glass backdrop (`DWMSBT_TRANSIENTWINDOW`), 6 curated aurora presets + custom PNG/JPG/WEBP photo wallpaper upload with live dimmer & glass style (`Liquid` / `Subtle` / `Solid`), toggleable `42px` vertical Brave right sidebar rail, smooth 60fps GPU-composited micro-interactions, and **Google Search** by default (with one-click Google / Brave / DuckDuckGo switcher).
- **Real WebView2 Manifest V3 Extensions + Built-in Power-Ups** — Load unpacked Chrome/Brave MV3 extensions via `ICoreWebView2Profile7` (persisted across restarts) alongside 4 zero-RAM built-in power-ups (**Cookie Banner Blocker**, **Auto Dark Mode**, **YouTube Ad & Sponsor Skipper**, **Force Right-Click & Copy**).
- **Drastically Lower RAM & Process Count** — Cuts 6-tab multi-site browsing down to **`8 processes / 117.6 MB`** Working Set (`82 MB` Eco pill) after one-click **Free RAM Now**, versus `20 processes / 1,321 MB` on regular Brave Desktop.
- **Zero-WebView New Tab Page** — Opening 1 or 20 New Tabs spawns **0 extra WebView2 controllers, 0 processes, and 0 MB RAM**.
- **Native Brave Shields (`adblock-rust`)** — Real-time COM `WebResourceRequested` interception, `NetworkOnly` filter engine, bundled offline rules, 24h async EasyList + EasyPrivacy `.dat` cache over Windows SChannel, per-domain toggles, and automatic **HTTP → HTTPS** upgrades.
- **Zero Bloat** — Pure vanilla HTML/CSS/ES6 Chrome UI embedded at compile time via `include_str!`. **No Crypto wallet, Rewards, News feed, VPN upsells, or AI sidebars.**

---

## ✨ Showcase

### 1. Frosted Glass Brave Dark UI, 42px Sidebar Rail & Zero-WebView NTP
Windows 11 DWM Acrylic frosted glass backdrop & rounded corners, floating Brave Refresh pill tabs, permanent `42px` right vertical Brave Sidebar rail, Google-default Omnibox & interactive NTP engine switcher (`Google` / `Brave` / `DuckDuckGo`), exact Brave Lion SVG & embedded `64/48/32/16px` `.ico`, and integrated Zero-WebView NTP.

<img src="docs/screenshots/ntp-brave-ui.png" width="880" alt="Authentic Brave Dark UI and Zero-WebView NTP" />

### 2. Live Brave Shields Side Panel
Docked `320px` right panel (deterministic `WS_CLIPSIBLINGS` z-order, zero overlap with WebView2 content) with per-site Shields toggle, real-time blocked breakdown, and lifetime global stats.

<img src="docs/screenshots/shields-panel.png" width="880" alt="Brave Shields Side Panel live" />

### 3. Private Window Mode (`Ctrl+Shift+N`)
Isolated WebView2 `InPrivate` session (`IsInPrivateModeEnabled`), authentic Brave Private Purple chrome & NTP card, and strictly **zero SQLite writes** in Private Mode.

<img src="docs/screenshots/private-window.png" width="880" alt="Brave Private Window Mode" />

### 4. 6-Tab Multi-Site Browsing with Automatic LRU Sleep
Loading 6 real websites simultaneously (`example.com`, `rust-lang.org`, `en.wikipedia.org`, `github.com/brave/adblock-rust`, `docs.rs`, `news.ycombinator.com`): the 4-live-tab cap automatically unloads the oldest 2 background tabs (`🌙` badge) while holding total Working Set to **209.4 MB** (`203 MB` Eco pill).

<img src="docs/screenshots/multitab-active.png" width="880" alt="6-tab multi-site browsing with automatic LRU sleep" />

### 5. One-Click "Free RAM Now" (`82 MB` Eco Pill)
Clicking the toolbar `🍃 Eco` pill or **Free RAM Now** unloads all inactive background tabs and trims process-tree working sets via Win32 `K32EmptyWorkingSet`, dropping the 6-tab session to **8 processes / 117.6 MB WS** (**-48.8% Private RAM**).

<img src="docs/screenshots/multitab-eco-freed.png" width="880" alt="6-tab session after Free RAM Now" />

### 6. Authentic Brave Menu, Custom Wallpapers & MV3 Extensions
Everyday Brave Hamburger Menu (`Sidebar [On|Off]`, `Zoom [- 100% + ⛶]`, `Downloads`, `Print`, `Find in page`, `DevTools`, `Delete browsing data`), 6 Liquid Glass wallpaper presets + custom photo upload with live dimmer, and live **`MV3 Ready`** WebView2 Chromium Extensions + 4 Built-in Power-Ups.

<img src="docs/screenshots/brave-menu.png" width="880" alt="Liquid Glass Brave Hamburger Menu with Zoom and Sidebar controls" />

<img src="docs/screenshots/custom-wallpapers.png" width="880" alt="Categorized Settings Appearance tab with Sunset wallpaper active live" />

<img src="docs/screenshots/extensions-panel.png" width="880" alt="Extensions panel showing MV3 Ready WebView2 and 4 Built-in Power-Ups" />

---

## 📊 Benchmarks

Measured live on **Windows 11 x64** (`125%` DPI, `1600×1025` client, WebView2 Runtime `159.x`) using `target\release\brave-rust.exe --portable` with full EasyList + EasyPrivacy (`adblock.dat`) loaded:

| Scenario | Process Count | Total Working Set | Total Private Commit | Notes |
|---|---:|---:|---:|---|
| Brave Desktop *(Task Manager reference)* | 20 | 1,321.0 MB | — | Standard Chromium desktop browser |
| `brave-rust` — Pre-Optimization Baseline | 20 | 1,149.6 MB | — | Before shared env, flags, Zero-WebView NTP & LRU cap |
| **`brave-rust` — 1-Tab Idle (Zero-WebView NTP)** | **7** | **394.1 MB** | **305.4 MB** | Rust host: **10.35 MB** private / **36.34 MB** WS |
| **`brave-rust` — 6-Tab Multi-Site Browsing** | **11** | **209.4 MB** | **800.9 MB** | 4-live-tab LRU auto-unloaded 2 tabs (`203 MB` Eco pill) |
| **`brave-rust` — 6-Tab After Free RAM Now** | **8** | **117.6 MB** | **409.8 MB** | **-3 procs**, **-43.8% WS**, **-48.8% Private** (`82 MB` Eco pill) |

**Build & Quality Metrics:**
- **Release Binary**: `4.34 MB` (`4,550,144` bytes) — `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, Windows SChannel (`native-tls-no-default`).
- **Unit Tests**: `52 / 52` passing (`cargo test`).
- **Lint**: `0` warnings (`cargo clippy --all-targets -- -D warnings`).

---

## 📋 Feature Matrix & Roadmap

| Feature | Status | Details |
|---|:---:|---|
| Native Ad & Tracker Blocking (`adblock-rust`) | ✅ | WebView2 `WebResourceRequested`, EasyList + EasyPrivacy `.dat` cache, per-site toggle |
| Automatic HTTP → HTTPS Upgrade | ✅ | Skips `localhost`, `.local`, and private LAN IPs |
| Zero-WebView Integrated New Tab Page | ✅ | Rendered inside Chrome UI (`#ntp-view`) with 0 extra WebView2 processes |
| Hybrid Memory Saver + Win32 EcoQoS | ✅ | 60s `TrySuspend`, 5m / 4-tab LRU unload, `IsDocumentPlayingAudio` guard, `K32EmptyWorkingSet` |
| Live RAM & Process Meter + Free RAM Now | ✅ | Process-tree telemetry via `CreateToolhelp32Snapshot` + `K32GetProcessMemoryInfo` |
| Multi-Window Normal & Private Mode | ✅ | `Ctrl+Shift+N`, WebView2 `InPrivate`, strictly zero SQLite writes in Private Mode |
| Bookmarks, History & Omnibox Autocomplete | ✅ | Bundled SQLite (`WAL`, `prepare_cached`), frequency + recency ranking |
| Portable Mode (`--portable`) | ✅ | Self-contained `.\data` directory alongside standard `%LOCALAPPDATA%\brave-rust` |
| Frameless Brave Liquid Glass UI + Custom Wallpapers + Win11 DWM | ✅ | Win11 Acrylic glass, 6 wallpaper presets + custom PNG/JPG/WEBP upload (`<=8 MiB`), live dimmer, toggleable 42px right rail + docked 320px side panels, Google-default search switcher, real tab favicons, embedded `.ico` |
| WebView2 Manifest V3 Extensions + Built-in Power-Ups | ✅ | `ICoreWebView2Profile7` unpacked Chrome/Brave MV3 extensions (persisted in SQLite) + 4 zero-RAM built-ins (`Cookie Banner Blocker`, `Auto Dark Mode`, `YouTube Ad & Sponsor Skipper`, `Force Right-Click & Copy`) |
| Downloads Manager Panel (`Ctrl+J`) | ✅ | Live `ICoreWebView2_4::add_DownloadStarting` progress tracking & "Show in folder" |
| Find in Page (`Ctrl+F`), Zoom, Fullscreen, Print & DevTools | ✅ | Floating 40px Liquid Glass Find bar, `50–200%` Content Zoom (`Ctrl+/-/0`), `F11`, `Ctrl+P`, `F12`, `Ctrl+Shift+Del` Delete Browsing Data |
| Cosmetic CSS Element Hiding | 🗺️ | Planned — optional cosmetic filter injection toggle alongside `NetworkOnly` mode |
| macOS (`WKWebView`) & Linux (`WebKitGTK`) Backends | 🗺️ | Planned — clean platform boundary already isolated under `src/webview/windows.rs` |

---

## 🏗️ Architecture

```mermaid
flowchart LR
    Main["main.rs / tao EventLoop"] --> App["app.rs (Multi-Window State & Layout)"]
    App --> ChromeWV["Chrome UI WebView (chrome-ui:// + #ntp-view + 320px Side Panel)"]
    App --> ContentWV["Lazy Content WebViews (0 for NTP, <=4 live LRU)"]
    ChromeWV <-->|"JSON IPC (IpcCommand / UiEvent)"| App
    ContentWV -->|"WebResourceRequested COM"| Shields["ShieldsEngine (adblock-rust + adblock.dat)"]
    App --> MemSaver["MemorySaver (60s TrySuspend / 5m & 4-Tab Unload)"]
    App --> Win32["webview/windows.rs (DWM, EcoQoS, K32EmptyWorkingSet, RAM Meter)"]
    App --> SQLite["storage.rs (SQLite WAL: Bookmarks, History, Stats, Settings)"]
    Shields --> Updater["shields/updater.rs (24h Async SChannel EasyList/EasyPrivacy)"]
```

```text
brave-rust/
├── assets/brave-rust.svg        # Standalone exact Brave Lion vector logo
├── build.rs                     # Zero-dep 64/48/32/16px .ico generator + rc.exe linker hook
├── scripts/                     # Per-user Windows default browser install & uninstall scripts
├── src/
│   ├── main.rs / lib.rs         # Binary entry point & module exports
│   ├── types.rs                 # Shared domain types, AppSettings, MemoryInfo, IpcCommand & UiEvent
│   ├── config.rs                # CLI (--portable, startup URLs), data paths, omnibox parser, 4x-SSAA lion icon
│   ├── storage.rs               # Bundled SQLite (WAL, cached queries, bookmarks, history, autocomplete)
│   ├── memory_saver.rs          # Hybrid 60s Suspend / 5m & 4-tab LRU Unload + Force Unload policy
│   ├── shields/                 # adblock-rust engine, offline starter rules, async SChannel updater
│   ├── ui/                      # Compile-time embedded vanilla HTML/CSS/JS Chrome & NTP assets
│   ├── webview/                 # Cross-platform ChildWebView pool & Windows WebView2 COM hooks
│   └── app.rs                   # Multi-window event loop, non-overlapping layout, 150ms coalesced IPC
└── docs/screenshots/            # Verified live Windows 11 release screenshots
```

---

## 🛠️ Build & Run

### Prerequisites
- **Windows 10 / 11 (x64)** with **Microsoft Edge WebView2 Runtime**.
- **Rust toolchain** (`rustup`, MSVC target `x86_64-pc-windows-msvc`).

### Commands
```powershell
# Run all 52 unit tests
cargo test

# Lint check (0 warnings)
cargo clippy --all-targets -- -D warnings

# Build optimized release binary (~4.38 MB)
cargo build --release

# Launch (standard %LOCALAPPDATA%\brave-rust profile)
.\target\release\brave-rust.exe

# Launch in portable mode (stores DB, WebView2 profile & adblock.dat in .\data)
.\target\release\brave-rust.exe --portable

# Install per-user as an available Windows Default Browser (no Admin required)
powershell -ExecutionPolicy Bypass -File .\scripts\install-default-browser.ps1
```

### Keyboard Shortcuts
| Shortcut | Action |
|---|---|
| `Ctrl+T` | New Tab (Zero-WebView NTP) |
| `Ctrl+W` | Close active tab |
| `Ctrl+N` | New Normal Window |
| `Ctrl+Shift+N` | New Private Window (`InPrivate`) |
| `Ctrl+L` / `Alt+D` | Focus Omnibox |
| `Ctrl+F` | Find in Page |
| `Ctrl+J` | Downloads Panel |
| `Ctrl+P` | Print Page |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom In / Out / Reset (`100%`) |
| `F11` | Toggle Fullscreen |
| `F12` / `Ctrl+Shift+I` | Open Developer Tools |
| `Ctrl+Shift+Del` | Delete Browsing Data |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Switch next / previous tab |
| `F5` / `Ctrl+R` | Reload active tab |
| `Alt+Left` / `Alt+Right` | Navigate Back / Forward |

<details>
<summary><strong>📜 Engineering & Optimization Log (Phases 1–5)</strong></summary>

- **Phase 1 — Core Browser & Brave Shields MVP**: Multi-window `tao` + `wry` shell, WebView2 `WebResourceRequested` COM interception with `adblock-rust 0.13`, bundled offline rules + async EasyList/EasyPrivacy `.dat` updater, HTTP → HTTPS upgrades, SQLite bookmarks/history/autocomplete, Private Mode (`InPrivate`, zero SQLite writes), `--portable` mode.
- **Phase 2 — Authentic Brave UI & Binary/SQLite Optimization**: Brave Dark & Private Purple chrome, docked `320px` side panels, zero-flicker `#17171f`/`#241639` backdrops, Win11 DWM rounded corners, `opt-level = "z"` + `lto = "fat"` + Windows SChannel (`native-tls-no-default`), SQLite `WAL` + `prepare_cached`, `RuleTypes::NetworkOnly` (`~50%` smaller filter footprint), `150ms` coalesced stats/IPC batching.
- **Phase 3 — Extreme RAM & Process-Count Cut (`20 procs / 1,149.6 MB → 8 procs / 117.6 MB`)**: Zero-WebView integrated NTP, single shared `ICoreWebView2Environment`, disabled `BackForwardCache` / `SpareRendererForSitePerProcess` / `Prerender2`, `--renderer-process-limit=2` + `--js-flags=--optimize-for-size`, aggressive-smart Hybrid Memory Saver (`60s` `TrySuspend`, `5m` / `4`-tab LRU unload), Win32 `K32EmptyWorkingSet` + EcoQoS + live `🍃 Eco` RAM pill & one-click **Free RAM Now**.
- **Phase 4 — Exact Brave Lion Identity & Polish**: Pixel-accurate symmetric cubic-Bezier Brave Lion SVG (`99.58%` IoU) across UI + zero-dep 4×4 supersampled `64/48/32/16px` `.ico` embedded into `brave-rust.exe` via `build.rs` & window icon.
- **Phase 5 — Automated & Live Verification**: `40/40` unit tests, `0` clippy warnings, live Windows 11 multi-site benchmarks & screenshot verification (caught and fixed real release `ureq 3` TLS startup panic and CSS pill focus-ring specificity bug), verified 0 orphan processes on exit.

</details>

---

## ❓ FAQ

<details>
<summary><strong>Why WebView2 instead of a custom HTML/CSS/JS rendering engine?</strong></summary>

Building a modern web engine from scratch requires tens of millions of lines of code and years of security maintenance. Using Windows' built-in **WebView2 Runtime** keeps the `brave-rust` binary at **`4.10 MB`** while maintaining 100% compatibility with modern web apps (YouTube, GitHub, Google Docs, web games) and letting us focus entirely on native Rust orchestration, `adblock-rust` network blocking, and aggressive RAM control.

</details>

<details>
<summary><strong>How does brave-rust compare to official Brave Browser?</strong></summary>

Official Brave ships a complete custom Chromium fork with sync, extensions, DevTools, Tor, Leo AI, Brave Rewards, News, and Wallet. `brave-rust` is a minimalist, ultra-lightweight alternative focused purely on fast everyday browsing + native `adblock-rust` Shields + aggressive tab sleeping, stripping away all non-browsing features to cut process count and memory dramatically.

</details>

<details>
<summary><strong>Does Private Mode write anything to disk?</strong></summary>

No browsing data is persisted to SQLite in Private Windows (`Ctrl+Shift+N`) — history recording, bookmark mutations, and stats writes are skipped, and WebView2 runs with `IsInPrivateModeEnabled` (`with_incognito(true)`) so cookies, cache, and storage are discarded when the Private Window closes.

</details>

<details>
<summary><strong>How does Memory Saver handle YouTube or background audio?</strong></summary>

`MemorySaver` explicitly queries `ICoreWebView2_8::IsDocumentPlayingAudio` (and tracks `IsDocumentPlayingAudioChanged`) before suspending or unloading any tab. Active tabs, tabs playing audio, pinned tabs, and internal `brave://` tabs are **never** put to sleep or evicted by LRU.

</details>

<details>
<summary><strong>Why does Windows SmartScreen warn when running an unsigned release binary?</strong></summary>

Release binaries built on GitHub Actions are not yet signed with a paid Authenticode EV code-signing certificate. You can verify the `.sha256` checksum from the release page, inspect the CI/release workflow logs, or compile directly from source with `cargo build --release`.

</details>

---

## 🤝 Contributing & Community

Contributions, bug reports, and feature ideas are welcome! Please check out [CONTRIBUTING.md](CONTRIBUTING.md), [CHANGELOG.md](CHANGELOG.md), [SECURITY.md](SECURITY.md), and our [Code of Conduct](CODE_OF_CONDUCT.md).

## 📄 License

Licensed under the [MIT License](LICENSE) — Copyright (c) 2026 AdhaRafi.
