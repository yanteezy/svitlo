<p align="center">
  <img src="windows/src-tauri/icons/128x128@2x.png" width="128" height="128" alt="Іконка Світло">
</p>

<h1 align="center">⚡ Світло</h1>

<p align="center">
  Графік відключень електроенергії ДТЕК для вашої адреси: у рядку меню macOS і в треї Windows.<br>
  Зворотний відлік до наступного вимкнення, сітка на сьогодні й завтра, нагадування за 15 і 5 хвилин.
</p>

<p align="center">
  <img alt="macOS 14+" src="https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white">
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows&logoColor=white">
  <img alt="Версія 1.0.0" src="https://img.shields.io/badge/версія-1.0.0-informational">
  <img alt="Ліцензія MIT" src="https://img.shields.io/badge/ліцензія-MIT-green">
</p>

<p align="center">
  <img src="docs/screenshots/popover-light.png" width="420" alt="Поповер Світло: поточний стан, відлік і графік на сьогодні">
</p>

<p align="center"><b>UA</b> | <a href="README.md">EN</a></p>

## Можливості

- **Відлік у рядку меню / треї.** Іконка показує стан (є світло, немає, можливе відключення), поруч час до наступної зміни, наприклад `⚡ 2г 15хв`.
- **Поточний стан.** «Зараз зі світлом» / «Зараз без світла», коли вимкнуть чи увімкнуть, прогрес поточного проміжку.
- **Сітка на добу.** Сьогодні й завтра, 24 години по два слоти по 30 хвилин, підсвічено поточний слот.
- **Екстрені відключення.** Якщо ДТЕК повідомляє про аварійне чи стабілізаційне відключення будинку, воно накладається на графік з точністю до хвилини.
- **Прогноз на завтра.** Поки ДТЕК не опублікував точний графік, показується тижневий прогноз з позначкою «прогноз».
- **Сповіщення.** За 15 і 5 хвилин до кожного відключення в найближчі 24 години та коли ДТЕК змінює графік.
- **Працює без інтернету.** Останній графік зберігається і показується одразу під час запуску.
- **Будь-яка адреса.** Під час першого запуску ви вказуєте населений пункт, вулицю й будинок з підказками з сайту ДТЕК, а групу застосунок визначає сам.
- **Українська або англійська.** Кнопка `EN` / `UA` у заголовку поповера перемикає мову інтерфейсу й сповіщень.
- **Автозапуск**, світла й темна тема, підписи для VoiceOver / читачів екрана.

| Темна тема | Вкладка «Завтра» | Windows |
|---|---|---|
| <img src="docs/screenshots/popover-dark.png" width="260" alt="Темна тема"> | <img src="docs/screenshots/tomorrow.png" width="260" alt="Прогноз на завтра"> | <img src="docs/screenshots/windows-popover.png" width="260" alt="Поповер у Windows"> |

<p>
  <img src="docs/screenshots/menubar.png" width="420" alt="Іконка з відліком у рядку меню">
  <img src="docs/screenshots/notification.png" width="380" alt="Сповіщення за 15 хвилин до відключення">
</p>

## Завантаження

Готові збірки лежать у розділі [**Releases**](https://github.com/yanteezy/svitlo/releases/latest):

| Платформа | Файл |
|---|---|
| macOS 14+ (Apple Silicon і Intel) | [Svitlo-1.0.0-macOS.dmg](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo-1.0.0-macOS.dmg) або [Svitlo-1.0.0-macOS.zip](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo-1.0.0-macOS.zip) |
| Windows 10/11 x64, інсталятор | [Svitlo_1.0.0_x64-setup.exe](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo_1.0.0_x64-setup.exe) |
| Windows 10/11 x64, без встановлення | [Svitlo_1.0.0_x64-portable.exe](https://github.com/yanteezy/svitlo/releases/latest/download/Svitlo_1.0.0_x64-portable.exe) |

### Перший запуск на macOS

Застосунок підписаний лише локально (ad-hoc) і не нотаризований Apple, тому macOS попередить про невідомого розробника.

1. Відкрийте `.dmg` і перетягніть **Svitlo** у **Applications**.
2. Клацніть по Svitlo правою кнопкою миші → **Відкрити** → **Відкрити**.
3. Якщо кнопки «Відкрити» немає (macOS 15 і новіші): **System Settings → Privacy & Security**, внизу біля повідомлення про Svitlo натисніть **Open Anyway**.

Альтернатива для Термінала:

```bash
xattr -dr com.apple.quarantine /Applications/Svitlo.app
```

Після запуску ⚡ з'явиться в рядку меню. Якщо його не видно, дозвольте Svitlo в **System Settings → Menu Bar** (macOS 26+) або звільніть місце біля «чубчика» MacBook.

### Перший запуск на Windows

Інсталятор не підписаний сертифікатом, тому SmartScreen покаже «Windows захистила ваш ПК»: натисніть **Докладніше → Усе одно запустити**. Потрібен Microsoft Edge WebView2. У Windows 11 він уже є, а для Windows 10 інсталятор завантажить його сам.

Після запуску іконка ⚡ з'явиться в треї (можливо, у прихованих значках під стрілкою `^`). Клацніть по ній, щоб відкрити графік. Правий клік відкриває меню «Відкрити / Оновити / Вийти».

## Як це працює

1. Сторінка [dtek-krem.com.ua/ua/shutdowns](https://www.dtek-krem.com.ua/ua/shutdowns) захищена Incapsula: звичайний HTTP-запит отримує лише JS-перевірку. Тому застосунок відкриває сторінку в **прихованому WebView** (WKWebView на macOS, WebView2 на Windows), як звичайний браузер. Cookie зберігаються між запусками.
2. Графік уже є на сторінці в JS-об'єкті `DisconSchedule`: фактичний графік на сьогодні (і на завтра, коли ДТЕК його опублікує) та тижневий прогноз для кожної групи. Скрипт читає дані для вашої групи.
3. Той самий запит, що й форма адреси на сайті (`POST /ua/ajax`, `getHomeNum`), повертає поточне відключення вашого будинку і його групу.
4. Коди ДТЕК (`yes`, `no`, `maybe`, `first`, `second`, `mfirst`, `msecond`) перетворюються на 48 слотів по 30 хвилин за київським часом. Невідомий код вважається «можливим відключенням», щоб не показати хибне «світло є».
5. Графік оновлюється **кожні 25 хвилин**, після виходу комп'ютера зі сну і кнопкою ↻. Останній успішний графік зберігається:
   - macOS: `~/Library/Application Support/Svitlo/schedule.json`, адреса в налаштуваннях `com.yan.svitlo`;
   - Windows: `%APPDATA%\com.yan.svitlo\schedule.json` і `settings.json`.
6. **Сповіщення** про відключення плануються лише для точного графіка (не для прогнозу) на 24 години вперед і переплановуються після кожного оновлення. На Windows вони приходять, поки Світло працює в треї.

### Легенда кольорів

| Колір | Значення |
|---|---|
| 🟩 зелений | світло є |
| 🟥 червоний | світла немає (за графіком або через екстрене відключення) |
| 🟨 жовтий з пунктиром | можливе відключення |
| обведений слот | поточні 30 хвилин |

## Збірка з вихідного коду

### macOS

Потрібні Xcode 26+ або Command Line Tools зі Swift 6 (окремий `.xcodeproj` не потрібен, проєкт на SwiftPM).

```bash
./scripts/test.sh                # тести
./scripts/bundle.sh              # build/Svitlo.app
./scripts/bundle.sh --install    # зібрати, скопіювати в /Applications і запустити
./scripts/release-macos.sh       # build/Svitlo-1.0.0-macOS.zip і .dmg
./scripts/screenshots.sh         # перегенерувати docs/screenshots
swift scripts/make-icons.swift   # перегенерувати іконки
```

Режими налагодження: `Svitlo --scrape` друкує сирий JSON з сайту ДТЕК для збереженої адреси, `Svitlo --snapshot <папка>` рендерить скриншоти з тестових даних без мережі.

### Windows

Потрібні [Rust](https://rustup.rs), Node.js 20+ і WebView2 (є в Windows 11).

```bash
cd windows
npm ci
npm run build    # src-tauri/target/release/bundle/nsis/Svitlo_1.0.0_x64-setup.exe
npm run dev      # запуск без встановлення
```

Тести логіки (працюють і на macOS/Linux):

```bash
cargo test --manifest-path windows/src-tauri/Cargo.toml
```

Крос-збірку `.exe` з macOS можна зробити так (потрібен `cargo install cargo-xwin` і `rustup target add x86_64-pc-windows-msvc`):

```bash
cd windows && npx tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc
```

Готовий інсталятор також збирає GitHub Actions (`.github/workflows/build-windows.yml`) після кожного push у `main`. Його можна завантажити як artifact.

## Структура проєкту

```
svitlo/
├── Package.swift                  # macOS: Swift Package (macOS 14+)
├── Sources/Svitlo/
│   ├── SvitloApp.swift            # MenuBarExtra, режими --scrape і --snapshot
│   ├── DTEKScraperService.swift   # прихований WKWebView, JS для сторінки ДТЕК
│   ├── PowerSlot.swift            # моделі, парсер кодів ДТЕК, timeline
│   ├── Settings.swift             # адреса й група
│   ├── ScheduleStore.swift        # стан, кеш, таймери, автозапуск
│   ├── NotificationManager.swift  # нагадування й «графік змінено»
│   ├── PopoverView.swift          # поповер і іконка з відліком
│   ├── AddressSetupView.swift     # екран «Вкажіть адресу»
│   └── Snapshot.swift             # рендер скриншотів
├── Resources/                     # Info.plist, AppIcon.icns
├── Tests/
│   ├── SvitloTests/               # тести Swift
│   └── Fixtures/                  # реальна відповідь ДТЕК, спільна для обох платформ
├── windows/                       # Windows: Tauri 2
│   ├── src/                       # поповер (HTML/CSS/JS)
│   └── src-tauri/src/
│       ├── main.rs                # трей, вікно, команди, таймери, сповіщення
│       ├── scraper.rs             # приховане вікно WebView2, той самий JS
│       ├── schedule.rs            # порт парсера й логіки + тести
│       ├── store.rs               # settings.json і schedule.json
│       └── view.rs                # готова модель для поповера
├── scripts/                       # збірка, тести, іконки, скриншоти
├── docs/                          # скриншоти, нотатки до релізу
└── .github/                       # CI, збірка Windows, шаблони issue/PR
```

## Обмеження

- Працює лише з **ДТЕК Київські регіональні електромережі** (Київська область, сайт `dtek-krem.com.ua`). Київ та інші області мають інші сайти.
- Застосунок залежить від верстки сайту ДТЕК. Якщо ДТЕК змінить сторінку, оновлення зупиняться: застосунок покаже останній збережений графік і «Не вдалося оновити».
- Якщо Incapsula почне показувати капчу, застосунок не обходить її.
- Збірки не підписані сертифікатами Apple Developer ID і Windows Authenticode.

## Відмова від відповідальності

Це **неофіційний** застосунок. Він не пов'язаний з ДТЕК і не схвалений компанією. Дані беруться з публічної сторінки ДТЕК як є. Фактичні відключення можуть відрізнятися від графіка. Офіційне джерело: [dtek-krem.com.ua](https://www.dtek-krem.com.ua/ua/shutdowns).

## Ліцензія

Світло — вільне програмне забезпечення за [ліцензією MIT](https://github.com/yanteezy/svitlo/blob/main/LICENSE).
Воно побудоване на [SwiftUI](https://developer.apple.com/xcode/swiftui/) на macOS і [Tauri 2](https://tauri.app) на Windows, з [serde](https://serde.rs), [chrono](https://github.com/chronotope/chrono), [chrono-tz](https://github.com/chronotope/chrono-tz) і [Tokio](https://tokio.rs). Графік береться з публічної сторінки ДТЕК [dtek-krem.com.ua](https://www.dtek-krem.com.ua/ua/shutdowns); застосунок не пов'язаний з ДТЕК (див. «Відмова від відповідальності» вище).
Реліз для macOS використовує лише системні фреймворки. Реліз для Windows не містить сторонніх бінарних файлів: Rust-бібліотеки (MIT / Apache-2.0 та подібні дозвільні ліцензії) скомпільовані в `svitlo.exe`, а вікно малює [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), який є у Windows 11, а у Windows 10 інсталятор завантажує його з сайту Microsoft.
Скриншоти згенеровані зі збереженої відповіді ДТЕК з вигаданою адресою.

Знайшли помилку чи маєте ідею? Відкрийте [issue](https://github.com/yanteezy/svitlo/issues). Як долучитися: [CONTRIBUTING.md](CONTRIBUTING.md).
