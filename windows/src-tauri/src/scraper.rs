//! Loads the DTEK shutdowns page in a hidden WebView2 window (the site sits behind Incapsula,
//! so a plain HTTP request gets only a JS challenge) and reads data straight from the page's
//! `DisconSchedule` object. Port of Sources/Svitlo/DTEKScraperService.swift: the JS below is
//! the same text; keep them in sync.
//!
//! `eval` cannot return a value, so the injected script hands its result back through one IPC
//! command, `scrape_result`, which only these hidden windows on dtek-krem.com.ua may call
//! (see capabilities/dtek-scraper.json).

use crate::schedule::Settings;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::oneshot;

pub const PAGE_URL: &str = "https://www.dtek-krem.com.ua/ua/shutdowns";
const ATTEMPTS: usize = 3;
const POLL_SECONDS: usize = 20;

/// Results of injected scripts, keyed by request id. Shared by all scrapers.
#[derive(Default)]
pub struct Pending(Mutex<HashMap<u64, oneshot::Sender<Option<String>>>>);

impl Pending {
    pub fn deliver(&self, id: u64, json: Option<String>) {
        if let Some(tx) = self.0.lock().unwrap().remove(&id) {
            let _ = tx.send(json);
        }
    }
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub struct Scraper {
    label: &'static str,
    busy: tokio::sync::Mutex<()>,
    page_loaded: AtomicBool,
}

impl Scraper {
    pub const fn new(label: &'static str) -> Self {
        Scraper { label, busy: tokio::sync::Mutex::const_new(()), page_loaded: AtomicBool::new(false) }
    }

    /// Raw schedule JSON for `Schedule::parse`.
    pub async fn fetch_raw(&self, app: &AppHandle, s: &Settings) -> Result<String, String> {
        let args = json!({ "group": s.site_group(), "city": s.city, "street": s.street, "house": s.house });
        self.evaluate(app, EXTRACT_JS, args, true).await
    }

    /// Every settlement DTEK knows, with its streets: `{city: [street]}`.
    pub async fn fetch_streets(&self, app: &AppHandle) -> Result<HashMap<String, Vec<String>>, String> {
        let json = self.evaluate(app, STREETS_JS, json!({}), false).await?;
        serde_json::from_str(&json).map_err(|e| e.to_string())
    }

    /// Houses on a street with the groups DTEK assigns them: `{house: ["GPV5.1", …]}`.
    pub async fn fetch_houses(&self, app: &AppHandle, city: &str, street: &str) -> Result<HashMap<String, Vec<String>>, String> {
        let json = self.evaluate(app, HOUSES_JS, json!({ "city": city, "street": street }), false).await?;
        serde_json::from_str(&json).map_err(|e| e.to_string())
    }

    /// Runs `js` (body of an async function that returns a string, or null while the page isn't ready),
    /// loading the page first when needed. Polls once a second, up to `ATTEMPTS` page loads.
    async fn evaluate(&self, app: &AppHandle, js: &str, args: Value, reload: bool) -> Result<String, String> {
        let _busy = self.busy.lock().await;
        let (window, created) = self.window(app)?;
        if !reload && !created && self.page_loaded.load(Ordering::Relaxed) {
            if let Some(json) = run(app, &window, js, &args).await {
                return Ok(json);
            }
        }
        let url = Url::parse(PAGE_URL).unwrap();
        for attempt in 0..ATTEMPTS {
            if attempt > 0 || !created {
                window.navigate(url.clone()).map_err(|e| e.to_string())?;
            }
            // Poll instead of waiting for page load: the Incapsula challenge may reload the page itself.
            for _ in 0..POLL_SECONDS {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if let Some(json) = run(app, &window, js, &args).await {
                    self.page_loaded.store(true, Ordering::Relaxed);
                    return Ok(json);
                }
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        self.page_loaded.store(false, Ordering::Relaxed);
        Err("сторінка ДТЕК не відкрилась (Incapsula або немає мережі)".into())
    }

    /// The hidden window, created on first use (cookies persist in the WebView2 profile).
    fn window(&self, app: &AppHandle) -> Result<(WebviewWindow, bool), String> {
        if let Some(w) = app.get_webview_window(self.label) {
            return Ok((w, false));
        }
        let w = WebviewWindowBuilder::new(app, self.label, WebviewUrl::External(Url::parse(PAGE_URL).unwrap()))
            .title("Svitlo DTEK")
            .inner_size(1280.0, 900.0)
            .visible(false)
            .skip_taskbar(true)
            .focused(false)
            .build()
            .map_err(|e| e.to_string())?;
        Ok((w, true))
    }
}

/// Injects the script once and waits for its answer (null = page not ready yet).
async fn run(app: &AppHandle, window: &WebviewWindow, js: &str, args: &Value) -> Option<String> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    let pending = app.state::<Pending>();
    pending.0.lock().unwrap().insert(id, tx);
    let script = wrap(id, js, args);
    let answer = if window.eval(&script).is_ok() {
        tokio::time::timeout(Duration::from_secs(5), rx).await.ok().and_then(Result::ok).flatten()
    } else {
        None
    };
    pending.0.lock().unwrap().remove(&id);
    answer
}

/// Same shape as WKWebView's callAsyncJavaScript: `js` sees `args` as local variables.
fn wrap(id: u64, js: &str, args: &Value) -> String {
    let names: Vec<&String> = args.as_object().map(|o| o.keys().collect()).unwrap_or_default();
    let params = names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", ");
    format!(
        r#"(async () => {{
  const reply = (json) => window.__TAURI_INTERNALS__?.invoke('scrape_result', {{ id: {id}, json }});
  try {{
    const {{ {params} }} = {args};
    const body = async () => {{
{HOME_NUM_JS}
{js}
    }};
    const out = await body();
    await reply(typeof out === 'string' ? out : null);
  }} catch (e) {{
    await reply(null);
  }}
}})();"#
    )
}

/// Shared helper: the same POST the site's own address form makes.
const HOME_NUM_JS: &str = r#"
async function homeNum(city, street) {
  const csrf = document.querySelector('[name="_csrf-dtek-krem"]')?.value ?? '';
  const body = new URLSearchParams({ method: 'getHomeNum', '_csrf-dtek-krem': csrf });
  [['city', city], ['street', street], ['updateFact', DisconSchedule.fact?.update ?? '']].forEach(([n, v], i) => {
    body.append(`data[${i}][name]`, n);
    body.append(`data[${i}][value]`, v);
  });
  const r = await fetch('/ua/ajax', { method: 'POST', body, headers: { 'X-Requested-With': 'XMLHttpRequest' } });
  return (await r.json()).data ?? {};
}
"#;

const EXTRACT_JS: &str = r#"
if (typeof DisconSchedule === 'undefined' || !DisconSchedule.fact || !DisconSchedule.fact.data) return null;
const f = DisconSchedule.fact, p = DisconSchedule.preset;
let houseInfo = null;
try { houseInfo = (await homeNum(city, street))[house] ?? null; } catch (e) {}
return JSON.stringify({
  today: f.today,
  update: f.update,
  fact: Object.fromEntries(Object.entries(f.data).map(([day, groups]) => [day, groups[group] ?? null])),
  preset: p?.data?.[group] ?? null,
  house: houseInfo
});
"#;

const STREETS_JS: &str = r#"
if (typeof DisconSchedule === 'undefined' || !DisconSchedule.streets || !Object.keys(DisconSchedule.streets).length) return null;
return JSON.stringify(DisconSchedule.streets);
"#;

const HOUSES_JS: &str = r#"
if (typeof DisconSchedule === 'undefined' || !DisconSchedule.fact) return null;
const data = await homeNum(city, street);
return JSON.stringify(Object.fromEntries(Object.entries(data).map(([h, v]) => [h, v?.sub_type_reason ?? []])));
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapper_passes_arguments_as_locals() {
        let script = wrap(7, "return city + group;", &json!({ "city": "м. Тестове", "group": "GPV3.2" }));
        assert!(script.contains("const { city, group } = {\"city\":\"м. Тестове\",\"group\":\"GPV3.2\"};"));
        assert!(script.contains("id: 7"));
        assert!(script.contains("return city + group;"));
    }
}
