# Security Policy

## Supported Versions

| Version | Supported |
| --- | :---: |
| `0.1.x` / `main` | ✅ |

## Security Architecture & Hardening Controls

`brave-rust` enforces defense-in-depth isolation between untrusted web content and the native Rust browser shell:

- **Chrome UI WebView Lockdown**: The privileged Chrome UI WebView (`chrome-ui://`) strictly restricts navigation (`with_navigation_handler`), blocks popups (`NewWindowResponse::Deny`), and verifies exact parsed origin/host (`is_chrome_ui_url`, rejecting port/userinfo/subdomain spoofing like `chrome-ui.localhost.evil.com`) before accepting any IPC command.
- **Content WebView Isolation**: External web pages run in separate Content WebViews with IPC restricted exclusively to exact internal `brave-ntp` origins; default DevTools, autofill, password autosave, and built-in error pages are disabled on the Chrome UI WebView.
- **Anti-Phishing & Network Protection**: Microsoft SmartScreen protection remains enabled in WebView2, paired with native `adblock-rust` network blocking (`WebResourceRequested`), automatic HTTP → HTTPS upgrades, and Windows SChannel OS certificate validation (`RootCerts::PlatformVerifier`) for filter-list updates.
- **XSS & URL Safety in Chrome UI**: All dynamic page/bookmark/history/autocomplete data renders via `textContent` / safe DOM nodes (never raw `innerHTML`); tab favicons are restricted to validated `http(s)://` or raster `data:image/*` URIs (blocking `javascript:`, `data:text/html`, and `data:image/svg+xml`); NTP shortcuts persisted in `localStorage` are sanitized to `http(s)://` only.
- **Private Mode Guarantees**: Private Windows (`Ctrl+Shift+N`) run with WebView2 `IsInPrivateModeEnabled` and strictly perform **zero SQLite writes**.

## Reporting a Vulnerability

If you discover a security or privacy vulnerability in **brave-rust** (for example: IPC privilege escalation from web content to Chrome UI, Private Mode disk/history leakage, XSS in Chrome UI, or unsafe COM handling), please **do not** open a public issue with exploit details.

Instead, report it privately via **GitHub Security Advisories** on [AdhaRafi/brave-rust](https://github.com/AdhaRafi/brave-rust/security/advisories/new) or contact the maintainer with:

- A clear description of the vulnerability and potential impact.
- Minimal steps to reproduce or a proof of concept.
- Your Windows version, WebView2 Runtime version, and `brave-rust` commit/release version.

We will acknowledge receipt promptly and coordinate a fix before public disclosure.
