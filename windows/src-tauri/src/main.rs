//! Svitlo for Windows: tray app with a popover, same features as the macOS menu bar app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod providers;
mod schedule;
mod scraper;
mod store;
mod view;

use chrono::{DateTime, Utc};
use providers::{Choice, Net};
use schedule::{Settings, SlotStatus};
use scraper::{Pending, Scraper};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use store::AppData;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Rect, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_notification::NotificationExt as _;

const REFRESH_EVERY: Duration = Duration::from_secs(25 * 60);
const TICK_EVERY: Duration = Duration::from_secs(15);

static SCRAPER: Scraper = Scraper::new("scraper");
/// Separate hidden window for the address form, so it never races a schedule refresh.
static LOOKUP: Scraper = Scraper::new("lookup");

struct Shared {
    data: Mutex<AppData>,
    /// Where the tray icon was last clicked, to place the popover next to it.
    anchor: Mutex<Option<Rect>>,
    /// When the popover last hid itself on focus loss (a tray click right after must not reopen it).
    hidden_at: Mutex<Option<Instant>>,
}

fn now() -> DateTime<Utc> {
    Utc::now()
}

/// The network as providers see it: allow-listed HTTP, and DTEK pages in a hidden window.
/// Used from blocking threads only (`run_provider`).
struct LiveNet {
    app: AppHandle,
    scraper: &'static Scraper,
}

impl Net for LiveNet {
    fn get(&self, url: &str, query: &[(&str, &str)], headers: &[(&str, &str)], max_bytes: u64) -> Result<Vec<u8>, String> {
        providers::http_get(url, query, headers, max_bytes)
    }

    fn page(&self, host: &'static str, js: &str, args: serde_json::Value, reload: bool) -> Result<String, String> {
        tauri::async_runtime::block_on(self.scraper.evaluate(&self.app, host, js, args, reload))
    }
}

/// Runs a (blocking) provider call off the async runtime.
async fn run_provider<T: Send + 'static>(
    app: &AppHandle,
    scraper: &'static Scraper,
    region: &str,
    call: impl FnOnce(&'static dyn providers::Provider, &LiveNet) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let provider = providers::provider(region).ok_or_else(|| format!("unknown region {region}"))?;
    let net = LiveNet { app: app.clone(), scraper };
    tauri::async_runtime::spawn_blocking(move || call(provider, &net)).await.map_err(|e| e.to_string())?
}

// MARK: - Commands for the popover

#[tauri::command]
fn get_view(app: AppHandle) -> view::ViewModel {
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    view::build(&app.state::<Shared>().data.lock().unwrap(), autostart, now())
}

#[tauri::command]
async fn refresh(app: AppHandle) {
    refresh_schedule(&app).await;
}

#[tauri::command]
async fn change_address(app: AppHandle, settings: Settings) -> Result<(), String> {
    let settings = settings.trimmed();
    if !settings.is_complete() {
        return Err(schedule::tr("Виберіть область, адресу й групу", "Pick the region, address and group").into());
    }
    app.state::<Shared>().data.lock().unwrap().change_address(settings)?;
    publish(&app);
    tauri::async_runtime::spawn(async move { refresh_schedule(&app).await });
    Ok(())
}

#[tauri::command]
fn regions() -> Vec<view::RegionView> {
    view::regions()
}

/// Options of the next address step after `path` (see Provider::options).
#[tauri::command]
async fn lookup_options(app: AppHandle, region: String, path: Vec<Choice>, query: String) -> Result<Vec<Choice>, String> {
    run_provider(&app, &LOOKUP, &region, move |p, net| p.options(net, &path, &query)).await
}

/// Groups of the picked house.
#[tauri::command]
async fn lookup_house_groups(app: AppHandle, region: String, path: Vec<Choice>) -> Result<Vec<String>, String> {
    run_provider(&app, &LOOKUP, &region, move |p, net| p.house_groups(net, &path)).await
}

#[tauri::command]
fn set_notifications(app: AppHandle, on: bool) {
    let shared = app.state::<Shared>();
    let mut data = shared.data.lock().unwrap();
    data.settings_note = None;
    if on && app.notification().permission_state().map(|p| p != tauri_plugin_notification::PermissionState::Granted).unwrap_or(false) {
        if app.notification().request_permission().ok() != Some(tauri_plugin_notification::PermissionState::Granted) {
            data.settings_note = Some(schedule::tr("Дозвольте сповіщення для Svitlo: Параметри → Система → Сповіщення", "Allow notifications for Svitlo: Settings → System → Notifications").into());
            drop(data);
            publish(&app);
            return;
        }
    }
    data.notifications = on;
    let _ = data.save_settings();
    if on {
        // Already-due reminders from before don't fire retroactively.
        let n = now();
        let past: Vec<String> = data.reminders.iter().filter(|r| r.fire <= n).map(|r| r.id()).collect();
        data.sent.extend(past);
        notify(
            &app,
            schedule::tr("Сповіщення увімкнено", "Notifications on"),
            schedule::tr(
                "Нагадаю за 15 і 5 хв до відключення і повідомлю, якщо графік зміниться.",
                "I'll remind you 15 and 5 min before an outage and tell you when the schedule changes.",
            ),
        );
    }
    drop(data);
    publish(&app);
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) {
    let launcher = app.autolaunch();
    let result = if on { launcher.enable() } else { launcher.disable() };
    app.state::<Shared>().data.lock().unwrap().settings_note = result.err().map(|e| format!("{}: {e}", schedule::tr("Автозапуск", "Launch at login")));
    publish(&app);
}

#[tauri::command]
fn set_language(app: AppHandle, lang: String) {
    schedule::set_english(lang == "en");
    let _ = app.state::<Shared>().data.lock().unwrap().save_settings();
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("tray"), tray_menu(&app)) {
        let _ = tray.set_menu(Some(menu));
    }
    publish(&app);
}

/// The popover reports its content height; size the window to it and keep it next to the tray.
#[tauri::command]
fn fit_height(window: WebviewWindow, height: f64) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let _ = window.set_size(PhysicalSize::new((360.0 * scale).round() as u32, (height * scale).round() as u32));
    place_popover(&window);
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// Called by the injected script inside the hidden DTEK windows.
#[tauri::command]
fn scrape_result(app: AppHandle, id: u64, json: Option<String>) {
    app.state::<Pending>().deliver(id, json);
}

// MARK: - Refresh, ticking, notifications

async fn refresh_schedule(app: &AppHandle) {
    let settings = {
        let shared = app.state::<Shared>();
        let mut data = shared.data.lock().unwrap();
        if data.is_refreshing || data.settings.is_none() {
            return;
        }
        data.is_refreshing = true;
        data.settings.clone().unwrap()
    };
    publish(app);

    let s = settings.clone();
    let result = run_provider(app, &SCRAPER, &settings.region, move |p, net| p.fetch(net, &s, now())).await;
    {
        let shared = app.state::<Shared>();
        let mut data = shared.data.lock().unwrap();
        data.is_refreshing = false;
        // The address may have changed while we were fetching.
        if data.settings.as_ref() == Some(&settings) {
            match result {
                Ok(fresh) => {
                    let changed = data.accept(fresh, now());
                    let _ = data.save_schedule();
                    if data.notifications && !changed.is_empty() {
                        notify(app, &schedule::changed_title(&settings), &schedule::changed_body(&changed, now()));
                    }
                }
                // Keep the cached schedule; the UI shows its age.
                Err(e) => data.last_error = Some(e),
            }
        }
    }
    publish(app);
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Sends the view to the popover and updates the tray icon and tooltip.
fn publish(app: &AppHandle) {
    let (tooltip, kind, view) = {
        let shared = app.state::<Shared>();
        let data = shared.data.lock().unwrap();
        let (tooltip, kind) = view::tray(&data, now());
        let autostart = app.autolaunch().is_enabled().unwrap_or(false);
        (tooltip, kind, view::build(&data, autostart, now()))
    };
    let _ = app.emit_to("main", "view", view);
    if let Some(tray) = app.tray_by_id("tray") {
        let _ = tray.set_tooltip(Some(&tooltip));
        let _ = tray.set_icon(Some(tray_icon(kind)));
    }
}

fn tray_icon(kind: Option<SlotStatus>) -> Image<'static> {
    let bytes: &[u8] = match kind {
        Some(SlotStatus::On) => include_bytes!("../icons/tray-on.png"),
        Some(SlotStatus::Off) => include_bytes!("../icons/tray-off.png"),
        Some(SlotStatus::Possible) => include_bytes!("../icons/tray-possible.png"),
        None => include_bytes!("../icons/tray-unknown.png"),
    };
    Image::from_bytes(bytes).expect("bundled tray icon")
}

/// Every 15 s: refresh the countdown, fire due reminders, refresh every 25 min and after sleep.
fn start_loops(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_refresh = Instant::now();
        let mut last_tick = Utc::now();
        refresh_schedule(&app).await;
        loop {
            tokio::time::sleep(TICK_EVERY).await;
            let t = now();
            // A tick much later than expected means the PC slept: data may be stale.
            let woke = (t - last_tick).num_seconds() > 60;
            last_tick = t;
            let due = {
                let shared = app.state::<Shared>();
                let mut data = shared.data.lock().unwrap();
                let due = data.due_reminders(t);
                if data.notifications { due.into_iter().map(|r| (r.title(), data.settings.as_ref().map(|s| r.body(s)).unwrap_or_default())).collect() } else { vec![] }
            };
            for (title, body) in due {
                notify(&app, &title, &body);
            }
            if woke || last_refresh.elapsed() >= REFRESH_EVERY {
                last_refresh = Instant::now();
                let app = app.clone();
                tauri::async_runtime::spawn(async move { refresh_schedule(&app).await });
            }
            publish(&app);
        }
    });
}

// MARK: - Popover window

fn toggle_popover(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    let shared = app.state::<Shared>();
    let just_hidden = shared.hidden_at.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(300));
    if just_hidden {
        return; // this click is what took focus away; leave it closed
    }
    show_popover(app);
}

fn show_popover(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    place_popover(&window);
    let _ = window.show();
    let _ = window.set_focus();
    publish(app);
}

/// Next to the tray icon (above it with a bottom taskbar), inside the monitor's work area.
fn place_popover(window: &WebviewWindow) {
    let Ok(size) = window.outer_size() else { return };
    let anchor = *window.app_handle().state::<Shared>().anchor.lock().unwrap();
    let anchor = anchor.map(|r| {
        let scale = window.scale_factor().unwrap_or(1.0);
        let p = r.position.to_physical::<f64>(scale);
        let s = r.size.to_physical::<f64>(scale);
        (p.x, p.y, s.width, s.height)
    });
    let monitor = match anchor {
        Some((x, y, _, _)) => window.monitor_from_point(x, y).ok().flatten(),
        None => None,
    }
    .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else { return };
    let area = monitor.work_area();
    let (ax, ay, aw, aw_h) = (area.position.x as f64, area.position.y as f64, area.size.width as f64, area.size.height as f64);
    let (w, h) = (size.width as f64, size.height as f64);
    let margin = 12.0 * monitor.scale_factor();

    let (x, y) = match anchor {
        Some((x, y, iw, ih)) => {
            let x = x + iw / 2.0 - w / 2.0;
            let y = if y > ay + aw_h / 2.0 { ay + aw_h - h - margin } else { y + ih + margin };
            (x, y)
        }
        None => (ax + aw - w - margin, ay + aw_h - h - margin),
    };
    let x = x.clamp(ax + margin, ax + aw - w - margin);
    let y = y.clamp(ay + margin, (ay + aw_h - h - margin).max(ay + margin));
    let _ = window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
}

fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    use schedule::tr;
    let open = MenuItem::with_id(app, "open", tr("Відкрити", "Open"), true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", tr("Оновити", "Refresh"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", tr("Вийти", "Quit"), true, None::<&str>)?;
    Menu::with_items(app, &[&open, &refresh, &quit])
}

fn build_tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let menu = tray_menu(app)?;
    TrayIconBuilder::with_id("tray")
        .icon(tray_icon(None))
        .tooltip("Світло")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_popover(app),
            "refresh" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move { refresh_schedule(&app).await });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = event {
                let app = tray.app_handle();
                *app.state::<Shared>().anchor.lock().unwrap() = Some(rect);
                toggle_popover(app);
            }
        })
        .build(app)
}

// MARK: - Debug mode

/// `Svitlo.exe --scrape` fetches the saved address's schedule once, prints it and exits.
fn scrape_once(app: AppHandle) {
    #[cfg(windows)]
    unsafe {
        // A GUI-subsystem exe has no console; borrow the one it was started from.
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
    tauri::async_runtime::spawn(async move {
        let settings = app.state::<Shared>().data.lock().unwrap().settings.clone();
        let code = match settings {
            None => {
                eprintln!("scrape: no address saved yet, open the app first");
                2
            }
            Some(s) => match run_provider(&app, &SCRAPER, &s.region.clone(), move |p, net| p.fetch(net, &s, now())).await {
                Ok(schedule) => {
                    println!("{}", serde_json::to_string_pretty(&schedule).unwrap_or_default());
                    0
                }
                Err(e) => {
                    eprintln!("scrape failed: {e}");
                    1
                }
            },
        };
        app.exit(code);
    });
}

fn main() {
    let scrape = std::env::args().any(|a| a == "--scrape");
    let mut builder = tauri::Builder::default();
    if !scrape {
        // A second launch just opens the popover of the running one.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| show_popover(app)));
    }
    builder
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .manage(Pending::default())
        .invoke_handler(tauri::generate_handler![
            get_view,
            refresh,
            change_address,
            regions,
            lookup_options,
            lookup_house_groups,
            set_notifications,
            set_autostart,
            set_language,
            fit_height,
            quit,
            scrape_result
        ])
        .setup(move |app| {
            let dir = app.path().app_data_dir()?;
            app.manage(Shared { data: Mutex::new(AppData::load(&dir)), anchor: Mutex::new(None), hidden_at: Mutex::new(None) });
            if scrape {
                scrape_once(app.handle().clone());
                return Ok(());
            }
            build_tray(app.handle())?;
            if let Some(window) = app.get_webview_window("main") {
                let handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        if let Some(w) = handle.get_webview_window("main") {
                            let _ = w.hide();
                        }
                        *handle.state::<Shared>().hidden_at.lock().unwrap() = Some(Instant::now());
                    }
                });
            }
            // First launch: open the address form right away.
            if app.state::<Shared>().data.lock().unwrap().settings.is_none() {
                show_popover(app.handle());
            }
            start_loops(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Svitlo");
}
