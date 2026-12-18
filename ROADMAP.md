# MoeFlyout Roadmap

## v0.1.0 (Initial MVP)
- Fluent 2 Volume & Lock Keys flyouts with Windows Core Audio and `WH_KEYBOARD_LL`
- Volume key interception to hide duplicate native Windows OSD
- System tray, light/dark & Windows accent sync, Moebyte branding, GitHub Actions CI

## v0.2.0 – v0.2.2 (Zero-WebView2 Dual-Process Architecture)
- Rebuilt flyout & tray as pure Win32 + Direct2D/DirectWrite + always-active Acrylic daemon (**~2.6 MB idle RAM**)
- On-demand `--ui` Tauri Settings window (100% WebView2 memory freed on close)
- Direct mouse edge/corner drag-to-resize, custom font size, golden-ratio Lock Key flyout
- Tray quick entries for Check for Updates & About, upgrade-safe NSIS uninstall hook

## v0.3.0 (Polish, Extra Native Modules & Verified Auto-Update)
- Smooth Direct2D micro-slide & fade animations
- One-click audio output device switcher (volume flyout right-click / device click / tray submenu)
- Fullscreen game/presentation Do-Not-Disturb mode (`allow` / `compact` / `hide`)
- Live `WM_SETTINGCHANGE` / `WM_DWMCOLORIZATIONCOLORCHANGED` theme & accent sync
- Microphone mute hotkey + native Direct2D flyout (`eCapture`)
- Native Win32 `\\.\LCD` screen brightness flyout (zero overhead on desktop PCs)
- Optional ultra-light Direct2D + WinRT GSMTC media controls flyout (with WIC album art)
- Elevated Task Scheduler auto-start option for admin-window hotkey compatibility
- Native WinHTTP one-click updater with pure-Rust SHA-256 verification against `SHA256SUMS.txt`
- Automated Rust unit tests (`cargo test --lib`) gated in GitHub Actions

## v0.4.0+ (Distribution & Trust)
- Bilingual English/Chinese README, `PRIVACY.md`, `CODE_SIGNING_POLICY.md`
- SignPath Foundation open-source code signing integration
- MSIX packaging for Microsoft Store & WinGet submission
