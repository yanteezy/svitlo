<p align="center">
  <img src="windows/src-tauri/icons/128x128@2x.png" width="128" height="128" alt="Svitlo icon">
</p>

<h1 align="center">⚡ Svitlo</h1>

<p align="center">
  Power outage schedule for your address in Ukraine, in the macOS menu bar and the Windows tray.<br>
  Countdown to the next outage, today and tomorrow at a glance, reminders 15 and 5 minutes ahead.
</p>

<p align="center">
  <img alt="macOS 14+" src="https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white">
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows&logoColor=white">
  <img alt="Version 1.1.0" src="https://img.shields.io/badge/version-1.1.0-informational">
  <img alt="MIT license" src="https://img.shields.io/badge/license-MIT-green">
</p>

<p align="center">
  <img src="docs/screenshots/popover-en.png" width="420" alt="Svitlo popover in English: current state, countdown and today's schedule">
</p>

<p align="center"><a href="README.uk.md">UA</a> | <b>EN</b></p>

*The interface is in Ukrainian by default; the `EN` button in the popover header switches it (and notifications) to English. Addresses stay in Ukrainian, as the sources spell them.*

## Features

- **Countdown in the menu bar / tray**: an icon for the current state (power on, off, possible outage) and the time until the next change, e.g. `⚡ 2г 15хв`.
- **Current state card** with when power goes off or comes back and the progress of the current stretch.
- **Day grid** for today and tomorrow: 24 hours × two 30-minute slots, current slot highlighted.
- **9 regions** (see below): pick your region, then your address with suggestions from the source; the outage group is detected where the source allows, or picked from a list.
- **Source and freshness** under the grid: who published the schedule and when; marked as possibly outdated if the source hasn't changed it for over 72 hours.
- **Emergency outages** that DTEK reports for your house (Kyiv oblast, Odesa) are laid over the schedule to the minute; days of emergency shutdowns say so instead of showing a stale grid.
- **Tomorrow's forecast** from DTEK's weekly plan until the actual schedule is published.
- **Notifications** 15 and 5 minutes before each outage in the next 24 hours and when the schedule changes.
- **Works offline**: the last schedule is cached and shown at launch.
- Ukrainian or English UI, launch at login, light and dark themes, screen reader labels.

| Dark | Tomorrow | Windows |
|---|---|---|
| <img src="docs/screenshots/popover-dark.png" width="260" alt="Dark theme"> | <img src="docs/screenshots/tomorrow.png" width="260" alt="Tomorrow forecast"> | <img src="docs/screenshots/windows-popover.png" width="260" alt="Windows popover"> |

## Download

Get builds from [**Releases**](https://github.com/yanteezy/svitlo/releases/latest):

| Platform | File |
|---|---|
| macOS 14+ (Apple Silicon and Intel) | [Svitlo-1.1.0-macOS.dmg](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo-1.1.0-macOS.dmg) or [.zip](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo-1.1.0-macOS.zip) |
| Windows 10/11 x64 installer | [Svitlo_1.1.0_x64-setup.exe](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo_1.1.0_x64-setup.exe) |
| Windows 10/11 x64 portable | [Svitlo_1.1.0_x64-portable.exe](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo_1.1.0_x64-portable.exe) |

**macOS:** the app is ad-hoc signed, not notarized. Drag it to Applications, then right-click → **Open**. On macOS 15+ use **System Settings → Privacy & Security → Open Anyway**, or run `xattr -dr com.apple.quarantine /Applications/Svitlo.app`.

**Windows:** the installer is not code-signed, so SmartScreen warns: click **More info → Run anyway**. Requires Microsoft Edge WebView2 (built into Windows 11; the installer fetches it on Windows 10). The ⚡ icon lives in the tray, possibly under the `^` overflow.

## Supported regions

| Region | Source | Address search | Group |
|---|---|---|---|
| Kyiv oblast | DTEK Kyiv Regional Grids, [dtek-krem.com.ua](https://www.dtek-krem.com.ua/ua/shutdowns) | settlement, street, house | automatic |
| Kyiv city | YASNO (DTEK Kyiv Grids), [yasno.ua](https://yasno.ua) | street, house | automatic |
| Dnipropetrovsk oblast (DTEK) | YASNO (DTEK Dnipro Grids) | settlement, street, house | automatic |
| Dnipropetrovsk oblast (CEK) | YASNO (CEK) | settlement, street, house | automatic |
| Odesa oblast | DTEK Odesa Grids, [dtek-oem.com.ua](https://www.dtek-oem.com.ua/ua/shutdowns) | settlement, street, house | automatic |
| Lviv oblast | Lvivoblenergo, [poweron.loe.lviv.ua](https://poweron.loe.lviv.ua) | settlement, street, house | automatic |
| Mykolaiv oblast | Mykolaivoblenergo, [off.energy.mk.ua](https://off.energy.mk.ua) | district, settlement, street, house | automatic |
| Ternopil oblast | Ternopiloblenergo, [poweron.toe.com.ua](https://poweron.toe.com.ua) | settlement, street, house | automatic |
| Ivano-Frankivsk oblast | Prykarpattiaoblenergo, [svitlo.oe.if.ua](https://svitlo.oe.if.ua) | — | from the list 1.1–6.2 |

Settings saved by 1.0 keep working: they are read as Kyiv oblast.

<p align="center"><img src="docs/screenshots/setup.png" width="380" alt="Address screen: region picker and group buttons for a source without address search"></p>

## How it works

Each region has a provider that turns its source into one model: intervals with exact bounds (power, no power, possible outage) in Kyiv time, and a day status (schedule, no outages, emergency shutdowns, not published yet). The 48 half-hour cells are only for drawing; the countdown and reminders use the exact bounds.

- **DTEK sites** (Kyiv oblast, Odesa) sit behind Incapsula, so the app loads the page in a **hidden web view** (WKWebView / WebView2) like a browser and reads the `DisconSchedule` JS object already on it, plus the site's own `getHomeNum` lookup for the house's live outage and group.
- **YASNO, Lvivoblenergo, Mykolaivoblenergo, Ternopiloblenergo, Prykarpattiaoblenergo** publish JSON APIs that the app reads over HTTPS. Requests go only to these hosts, with timeouts and response size limits. For address search the app sends what you type (settlement, street, house) to the source, as its own website does.

It refreshes every 25 minutes, after wake and on ↻, and caches the last good schedule (macOS: `~/Library/Application Support/Svitlo/`, Windows: `%APPDATA%\com.yan.svitlo\`). Reminders cover the next 24 hours of the actual (not forecast) schedule; on Windows they fire while the app runs in the tray.

## Building from source

**macOS** (Xcode 26+ or Command Line Tools with Swift 6):

```bash
./scripts/test.sh            # tests
./scripts/bundle.sh          # build/Svitlo.app (--install copies it to /Applications)
./scripts/release-macos.sh   # build/Svitlo-1.1.0-macOS.zip and .dmg
```

**Windows** (Rust, Node.js 20+, WebView2):

```bash
cd windows && npm ci && npm run build
cargo test --manifest-path windows/src-tauri/Cargo.toml
```

GitHub Actions builds the Windows installer on every push to `main` (artifact `Svitlo-windows`).

## Limitations

- **Not covered:** Kherson, Luhansk oblasts and Crimea (no public schedule); Donetsk and Vinnytsia oblasts (their sources are behind bot protection, which the app does not bypass); other regions not listed above.
- Depends on each source's format; if it changes, the app keeps showing the last schedule and reports that the update failed.
- Lvivoblenergo's schedule is read from the text on its site; Ivano-Frankivsk has no address search, so you need to know your group.
- No CAPTCHA or bot-protection bypassing; builds are not signed with Apple Developer ID / Authenticode.

## Disclaimer

Unofficial app, not affiliated with or endorsed by DTEK, YASNO or any oblenergo. Data comes from their public pages and APIs as is; actual outages may differ from the schedule.

## License

Svitlo is free software under the [MIT License](https://github.com/yanteezy/svitlo/blob/main/LICENSE).
It stands on [SwiftUI](https://developer.apple.com/xcode/swiftui/) on macOS and [Tauri 2](https://tauri.app) on Windows, with [serde](https://serde.rs), [chrono](https://github.com/chronotope/chrono), [chrono-tz](https://github.com/chronotope/chrono-tz), [Tokio](https://tokio.rs) and [ureq](https://github.com/algesten/ureq). Schedules come from the sources' public pages and APIs listed above; the app is not affiliated with them (see Disclaimer above).
The formats of the YASNO, Lvivoblenergo, Mykolaivoblenergo, Ternopiloblenergo and Prykarpattiaoblenergo APIs were worked out with the help of [ukraine-energy-monitor](https://github.com/fastiuk/ukraine-energy-monitor) (MIT, © 2026 Yevhen Fastiuk).
The macOS release uses only system frameworks. The Windows release bundles no third-party binaries: the Rust crates (MIT / Apache-2.0 and similar permissive licences) are compiled into `svitlo.exe`, and the window is drawn by [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), which ships with Windows 11 and which the installer fetches from Microsoft on Windows 10.
Screenshots are rendered from a saved DTEK response with a fictional address; the tests use saved answers of every source, which hold no addresses.

Found a bug or have an idea? Open an [issue](https://github.com/yanteezy/svitlo/issues). How to contribute: [CONTRIBUTING.md](CONTRIBUTING.md).
