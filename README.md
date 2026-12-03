<p align="center">
  <img src="windows/src-tauri/icons/128x128@2x.png" width="128" height="128" alt="Svitlo icon">
</p>

<h1 align="center">⚡ Svitlo</h1>

<p align="center">
  DTEK power outage schedule for your address, in the macOS menu bar and the Windows tray.<br>
  Countdown to the next outage, today and tomorrow at a glance, reminders 15 and 5 minutes ahead.
</p>

<p align="center">
  <img alt="macOS 14+" src="https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white">
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows&logoColor=white">
  <img alt="Version 1.0.0" src="https://img.shields.io/badge/version-1.0.0-informational">
  <img alt="MIT license" src="https://img.shields.io/badge/license-MIT-green">
</p>

<p align="center">
  <img src="docs/screenshots/popover-en.png" width="420" alt="Svitlo popover in English: current state, countdown and today's schedule">
</p>

<p align="center"><a href="README.uk.md">UA</a> | <b>EN</b></p>

*The interface is in Ukrainian by default; the `EN` button in the popover header switches it (and notifications) to English. Addresses stay in Ukrainian, as DTEK spells them.*

## Features

- **Countdown in the menu bar / tray**: an icon for the current state (power on, off, possible outage) and the time until the next change, e.g. `⚡ 2г 15хв`.
- **Current state card** with when power goes off or comes back and the progress of the current stretch.
- **Day grid** for today and tomorrow: 24 hours × two 30-minute slots, current slot highlighted.
- **Emergency outages** that DTEK reports for your house are laid over the schedule to the minute.
- **Tomorrow's forecast** from DTEK's weekly plan until the actual schedule is published.
- **Notifications** 15 and 5 minutes before each outage in the next 24 hours and when DTEK changes the schedule.
- **Works offline**: the last schedule is cached and shown at launch.
- **Any address**: on first launch you pick your settlement, street and house with suggestions from DTEK's site; the outage group is detected automatically.
- Ukrainian or English UI, launch at login, light and dark themes, screen reader labels.

| Dark | Tomorrow | Windows |
|---|---|---|
| <img src="docs/screenshots/popover-dark.png" width="260" alt="Dark theme"> | <img src="docs/screenshots/tomorrow.png" width="260" alt="Tomorrow forecast"> | <img src="docs/screenshots/windows-popover.png" width="260" alt="Windows popover"> |

## Download

Get builds from [**Releases**](https://github.com/yanteezy/svitlo/releases/latest):

| Platform | File |
|---|---|
| macOS 14+ (Apple Silicon and Intel) | [Svitlo-1.0.0-macOS.dmg](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo-1.0.0-macOS.dmg) or [.zip](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo-1.0.0-macOS.zip) |
| Windows 10/11 x64 installer | [Svitlo_1.0.0_x64-setup.exe](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo_1.0.0_x64-setup.exe) |
| Windows 10/11 x64 portable | [Svitlo_1.0.0_x64-portable.exe](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo_1.0.0_x64-portable.exe) |

**macOS:** the app is ad-hoc signed, not notarized. Drag it to Applications, then right-click → **Open**. On macOS 15+ use **System Settings → Privacy & Security → Open Anyway**, or run `xattr -dr com.apple.quarantine /Applications/Svitlo.app`.

**Windows:** the installer is not code-signed, so SmartScreen warns: click **More info → Run anyway**. Requires Microsoft Edge WebView2 (built into Windows 11; the installer fetches it on Windows 10). The ⚡ icon lives in the tray, possibly under the `^` overflow.

## How it works

DTEK's page [dtek-krem.com.ua/ua/shutdowns](https://www.dtek-krem.com.ua/ua/shutdowns) sits behind Incapsula, so the app loads it in a **hidden web view** (WKWebView / WebView2) like a browser and keeps its cookies. The schedule is already on the page in the `DisconSchedule` JS object; the app reads your group's actual schedule and weekly forecast, and asks the same `getHomeNum` endpoint as the site's address form for your house's live outage and group. DTEK's hourly codes become 48 half-hour slots in Kyiv time; unknown codes count as "possible outage". It refreshes every 25 minutes, after wake and on ↻, and caches the last good schedule (macOS: `~/Library/Application Support/Svitlo/`, Windows: `%APPDATA%\com.yan.svitlo\`). Reminders cover the next 24 hours of the actual (not forecast) schedule; on Windows they fire while the app runs in the tray.

## Building from source

**macOS** (Xcode 26+ or Command Line Tools with Swift 6):

```bash
./scripts/test.sh            # tests
./scripts/bundle.sh          # build/Svitlo.app (--install copies it to /Applications)
./scripts/release-macos.sh   # build/Svitlo-1.0.0-macOS.zip and .dmg
```

**Windows** (Rust, Node.js 20+, WebView2):

```bash
cd windows && npm ci && npm run build
cargo test --manifest-path windows/src-tauri/Cargo.toml
```

GitHub Actions builds the Windows installer on every push to `main` (artifact `Svitlo-windows`).

## Limitations

- Only **DTEK Kyiv Regional Grids** (Kyiv oblast, `dtek-krem.com.ua`).
- Depends on the layout of DTEK's page; if it changes, the app keeps showing the last schedule and reports that the update failed.
- No CAPTCHA bypassing; builds are not signed with Apple Developer ID / Authenticode.

## Disclaimer

Unofficial app, not affiliated with or endorsed by DTEK. Data comes from DTEK's public page as is; actual outages may differ from the schedule.

## License

Svitlo is free software under the [MIT License](https://github.com/yanteezy/svitlo/blob/main/LICENSE).
It stands on [SwiftUI](https://developer.apple.com/xcode/swiftui/) on macOS and [Tauri 2](https://tauri.app) on Windows, with [serde](https://serde.rs), [chrono](https://github.com/chronotope/chrono), [chrono-tz](https://github.com/chronotope/chrono-tz) and [Tokio](https://tokio.rs). The schedule comes from DTEK's public page [dtek-krem.com.ua](https://www.dtek-krem.com.ua/ua/shutdowns); the app is not affiliated with DTEK (see Disclaimer above).
The macOS release uses only system frameworks. The Windows release bundles no third-party binaries: the Rust crates (MIT / Apache-2.0 and similar permissive licences) are compiled into `svitlo.exe`, and the window is drawn by [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), which ships with Windows 11 and which the installer fetches from Microsoft on Windows 10.
Screenshots are rendered from a saved DTEK response with a fictional address.

Found a bug or have an idea? Open an [issue](https://github.com/yanteezy/svitlo/issues). How to contribute: [CONTRIBUTING.md](CONTRIBUTING.md).
