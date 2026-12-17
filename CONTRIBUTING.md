# Contributing to brave-rust

Thank you for your interest in contributing to **brave-rust**! Our goal is to keep the browser fast, minimal, privacy-respecting, and lightweight on RAM and binary size.

## Development Setup

1. Install the [Rust toolchain](https://rustup.rs/) (`x86_64-pc-windows-msvc`).
2. Ensure **Microsoft Edge WebView2 Runtime** is installed (pre-installed on Windows 11).
3. Clone and verify your environment:
   ```powershell
   git clone https://github.com/AdhaRafi/brave-rust.git
   cd brave-rust
   cargo test
   cargo clippy --all-targets -- -D warnings
   ```

## Guidelines

- **Stay lean & zero-bloat**: Avoid adding heavy dependencies or non-browsing features (no telemetry, crypto, ads, or heavy JS frameworks in Chrome UI).
- **Respect platform boundaries**: Keep Windows-specific Win32/WebView2 COM code inside `src/webview/windows.rs` (`#[cfg(target_os = "windows")]`) so future macOS/Linux backends remain clean.
- **Protect Private Mode**: Never introduce SQLite or disk writes when `is_private == true`.
- **Keep CI green**: Before opening a PR, verify:
  - `cargo test` passes with 0 failures.
  - `cargo clippy --all-targets -- -D warnings` passes with 0 warnings.
  - `cargo build --release` builds cleanly.
  - Pure JS edits in `src/ui/` pass `node --check`.

## Submitting a Pull Request

1. Fork the repo and create a focused feature branch (`git checkout -b feat/my-change`).
2. Write clear unit tests for new logic (`config`, `storage`, `shields`, `memory_saver`, `ui`).
3. Open a Pull Request describing the motivation, changes, and verification steps.
