//! Loads a DTEK shutdowns page (dtek-krem, dtek-oem) in a hidden WebView2 window (the sites sit
//! behind Incapsula, so a plain HTTP request may get only a JS challenge) and runs scripts in it
//! that read the page's `DisconSchedule` object. Port of Sources/Svitlo/DTEKScraperService.swift:
//! the JS here and in providers/dtek.rs is the same text; keep them in sync.
//!
//! `eval` cannot return a value, so the injected script hands its result back through one IPC
//! command, `scrape_result`, which only these hidden windows on the DTEK sites may call
//! (see capabilities/dtek-scraper.json).

use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::oneshot;

const ATTEMPTS: usize = 3;
const SITES: [&str; 2] = [crate::providers::dtek::KREM, crate::providers::dtek::OEM];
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
    /// Which DTEK site the window shows.
    host: Mutex<&'static str>,
}

impl Scraper {
    pub const fn new(label: &'static str) -> Self {
        Scraper { label, busy: tokio::sync::Mutex::const_new(()), page_loaded: AtomicBool::new(false), host: Mutex::new("") }
    }

    /// Runs `js` (body of an async function that returns a string, or null while the page isn't ready)
    /// in the shutdowns page of `host`, loading it first when needed. Polls once a second, up to
    /// `ATTEMPTS` page loads.
    pub async fn evaluate(&self, app: &AppHandle, host: &'static str, js: &str, args: Value, reload: bool) -> Result<String, String> {
        if !SITES.contains(&host) {
            return Err(format!("host not allowed: {host}"));
        }
        let _busy = self.busy.lock().await;
        let page = format!("https://{host}/ua/shutdowns");
        let (window, created) = self.window(app, &page)?;
        let same_site = std::mem::replace(&mut *self.host.lock().unwrap(), host) == host;
        if !reload && !created && same_site && self.page_loaded.load(Ordering::Relaxed) {
            if let Some(json) = run(app, &window, js, &args).await {
                return Ok(json);
            }
        }
        let url = Url::parse(&page).map_err(|e| e.to_string())?;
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
        Err(crate::schedule::tr("сторінка ДТЕК не відкрилась (захист від ботів або немає мережі)", "the DTEK page did not open (bot protection or no network)").into())
    }

    /// The hidden window, created on first use (cookies persist in the WebView2 profile).
    fn window(&self, app: &AppHandle, page: &str) -> Result<(WebviewWindow, bool), String> {
        if let Some(w) = app.get_webview_window(self.label) {
            return Ok((w, false));
        }
        let w = WebviewWindowBuilder::new(app, self.label, WebviewUrl::External(Url::parse(page).map_err(|e| e.to_string())?))
            .title("Svitlo DTEK")
            .inner_size(1280.0, 900.0)
            .visible(false)
            .skip_taskbar(true)
            .focused(false)
            // Only the DTEK sites (and their own redirects between www and bare host) may load here.
            .on_navigation(|url| {
                url.scheme() == "https"
                    && url.host_str().is_some_and(|h| SITES.contains(&h) || SITES.iter().any(|s| s.strip_prefix("www.") == Some(h)))
            })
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

/// Shared helper: the same POST the site's own address form makes. The CSRF field is named
/// after the site ("_csrf-dtek-krem", "_csrf-dtek-oem"); the page announces it in a meta tag.
const HOME_NUM_JS: &str = r#"
async function homeNum(city, street) {
  const param = document.querySelector('meta[name="csrf-param"]')?.content || document.querySelector('input[name^="_csrf"]')?.name || '';
  const csrf = document.querySelector(`input[name="${param}"]`)?.value || document.querySelector('meta[name="csrf-token"]')?.content || '';
  const body = new URLSearchParams({ method: 'getHomeNum', [param]: csrf });
  [['city', city], ['street', street], ['updateFact', DisconSchedule.fact?.update ?? '']].forEach(([n, v], i) => {
    body.append(`data[${i}][name]`, n);
    body.append(`data[${i}][value]`, v);
  });
  const r = await fetch('/ua/ajax', { method: 'POST', body, headers: { 'X-Requested-With': 'XMLHttpRequest' } });
  return (await r.json()).data ?? {};
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wrapper_passes_arguments_as_locals() {
        let script = wrap(7, "return city + group;", &json!({ "city": "м. Тестове", "group": "GPV3.2" }));
        assert!(script.contains("const { city, group } = {\"city\":\"м. Тестове\",\"group\":\"GPV3.2\"};"));
        assert!(script.contains("id: 7"));
        assert!(script.contains("return city + group;"));
    }
}
