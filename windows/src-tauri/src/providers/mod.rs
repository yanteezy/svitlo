//! Schedule sources, one per region. Port of Sources/Svitlo/Providers/*.swift: every provider
//! returns the same `Schedule` model; the tests replay the real answers in Tests/Fixtures.
//!
//! Providers are blocking (they run on a blocking thread): plain HTTP goes through `http_get`
//! (allow-listed hosts, timeouts, size caps), DTEK pages through the hidden WebView (`Net::page`).

pub mod dtek;
#[cfg(test)]
mod fixture_tests;
pub mod ivano_frankivsk;
pub mod lviv;
pub mod mykolaiv;
pub mod ternopil;
pub mod yasno;

use crate::schedule::{tr, Schedule, Settings};
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::time::Duration;

pub trait Provider: Sync {
    /// Address lookup steps; empty when the source has none (the group is then picked from `groups`).
    fn steps(&self) -> Vec<Step>;
    /// Groups to pick by hand, when known in advance (no lookup, or the lookup failed).
    fn groups(&self) -> Vec<String> {
        vec![]
    }
    /// Options for the next step after `path`. Steps with `min_query` > 0 are searched on the server
    /// by `query`; the others return the whole list and the form filters it.
    fn options(&self, net: &dyn Net, path: &[Choice], query: &str) -> Result<Vec<Choice>, String>;
    /// Groups of the picked house.
    fn house_groups(&self, _net: &dyn Net, path: &[Choice]) -> Result<Vec<String>, String> {
        Ok(path.last().map(|c| c.groups.clone()).unwrap_or_default())
    }
    fn fetch(&self, net: &dyn Net, settings: &Settings, now: DateTime<Utc>) -> Result<Schedule, String>;
    /// Whether `settings` hold everything `fetch` needs.
    fn accepts(&self, s: &Settings) -> bool {
        self.steps().is_empty() || !s.house.trim().is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    District,
    City,
    Street,
    House,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    pub min_query: usize,
}

pub const fn step(kind: StepKind, min_query: usize) -> Step {
    Step { kind, min_query }
}

impl Step {
    pub fn title(&self) -> &'static str {
        match self.kind {
            StepKind::District => tr("Район (філія)", "District"),
            StepKind::City => tr("Населений пункт", "Settlement"),
            StepKind::Street => tr("Вулиця", "Street"),
            StepKind::House => tr("Будинок", "House"),
        }
    }
}

/// One option of a lookup step. `groups` is filled when the source lists the house's groups right away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub groups: Vec<String>,
}

impl Choice {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Choice {
        Choice { id: id.into(), label: label.into(), groups: vec![] }
    }
}

/// Groups "1.1" … "6.2", for sources that use them and have no (or a failed) address lookup.
pub fn twelve_groups() -> Vec<String> {
    (1..=6).flat_map(|q| [1, 2].map(|h| format!("{q}.{h}"))).collect()
}

// MARK: - Regions

pub struct Region {
    pub id: &'static str,
    pub name_uk: &'static str,
    pub name_en: &'static str,
    pub source_uk: &'static str,
    pub source_en: &'static str,
    pub provider: &'static dyn Provider,
    /// City for sources without a city step (YASNO Kyiv).
    pub city: &'static str,
}

impl Region {
    pub fn name(&self) -> &'static str {
        tr(self.name_uk, self.name_en)
    }
    pub fn source(&self) -> &'static str {
        tr(self.source_uk, self.source_en)
    }
}

pub static REGIONS: [Region; 9] = [
    Region { id: "dtek-krem", name_uk: "Київська область", name_en: "Kyiv oblast",
             source_uk: "ДТЕК Київські регіональні електромережі", source_en: "DTEK Kyiv Regional Grids",
             provider: &dtek::Dtek { host: dtek::KREM }, city: "" },
    Region { id: "dtek-kem", name_uk: "м. Київ", name_en: "Kyiv city", source_uk: "YASNO", source_en: "YASNO",
             provider: &yasno::Yasno { region: 25, dso: 902, has_cities: false }, city: "м. Київ" },
    Region { id: "dtek-dnem", name_uk: "Дніпропетровська (ДТЕК)", name_en: "Dnipropetrovsk (DTEK)",
             source_uk: "YASNO", source_en: "YASNO", provider: &yasno::Yasno { region: 3, dso: 301, has_cities: true }, city: "" },
    Region { id: "cek", name_uk: "Дніпропетровська (ЦЕК)", name_en: "Dnipropetrovsk (CEK)",
             source_uk: "YASNO", source_en: "YASNO", provider: &yasno::Yasno { region: 3, dso: 303, has_cities: true }, city: "" },
    Region { id: "dtek-oem", name_uk: "Одеська", name_en: "Odesa",
             source_uk: "ДТЕК Одеські електромережі", source_en: "DTEK Odesa Grids", provider: &dtek::Dtek { host: dtek::OEM }, city: "" },
    Region { id: "lviv", name_uk: "Львівська", name_en: "Lviv",
             source_uk: "Львівобленерго", source_en: "Lvivoblenergo", provider: &lviv::Lviv, city: "" },
    Region { id: "mykolaiv", name_uk: "Миколаївська", name_en: "Mykolaiv",
             source_uk: "Миколаївобленерго", source_en: "Mykolaivoblenergo", provider: &mykolaiv::Mykolaiv, city: "" },
    Region { id: "ternopil", name_uk: "Тернопільська", name_en: "Ternopil",
             source_uk: "Тернопільобленерго", source_en: "Ternopiloblenergo", provider: &ternopil::Ternopil, city: "" },
    Region { id: "ivano-frankivsk", name_uk: "Івано-Франківська", name_en: "Ivano-Frankivsk",
             source_uk: "Прикарпаттяобленерго", source_en: "Prykarpattiaoblenergo", provider: &ivano_frankivsk::IvanoFrankivsk, city: "" },
];

pub fn region(id: &str) -> Option<&'static Region> {
    REGIONS.iter().find(|r| r.id == id)
}

pub fn provider(id: &str) -> Option<&'static dyn Provider> {
    region(id).map(|r| r.provider)
}

// MARK: - Network

/// The only hosts the app sends HTTP requests to (DTEK pages load in the WebView instead).
pub const HTTP_HOSTS: [&str; 6] = [
    "app.yasno.ua",
    "api.loe.lviv.ua",
    "power-api.loe.lviv.ua",
    "off.energy.mk.ua",
    "api-poweron.toe.com.ua",
    "be-svitlo.oe.if.ua",
];

pub const DEFAULT_MAX_BYTES: u64 = 1 << 20;

/// What providers may do on the network. The app's implementation lives in main.rs.
pub trait Net {
    fn get(&self, url: &str, query: &[(&str, &str)], headers: &[(&str, &str)], max_bytes: u64) -> Result<Vec<u8>, String>;
    /// Runs `js` in the DTEK page on `host` (see scraper.rs) and returns the string it produces.
    fn page(&self, host: &'static str, js: &str, args: serde_json::Value, reload: bool) -> Result<String, String>;
}

pub fn json<T: DeserializeOwned>(net: &dyn Net, url: &str, query: &[(&str, &str)], max_bytes: u64) -> Result<T, String> {
    let body = net.get(url, query, &[], max_bytes)?;
    serde_json::from_slice(&body).map_err(|e| format!("{}{url}: {e}", tr("незрозуміла відповідь ", "unexpected answer from ")))
}

/// Percent-encodes everything but RFC 3986 unreserved characters ("+" must not reach the server as is).
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `url` with `query` appended, if it is https on an allowed host.
pub fn build_url(url: &str, query: &[(&str, &str)]) -> Result<String, String> {
    let rest = url.strip_prefix("https://").ok_or_else(|| format!("not https: {url}"))?;
    let host = rest.split(['/', '?', ':', '#']).next().unwrap_or("");
    if !HTTP_HOSTS.contains(&host) || rest.contains('@') {
        return Err(format!("host not allowed: {host}"));
    }
    if query.is_empty() {
        return Ok(url.into());
    }
    let q: Vec<String> = query.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect();
    Ok(format!("{url}{}{}", if url.contains('?') { "&" } else { "?" }, q.join("&")))
}

/// GET with the allow-list, no redirects (they could leave the list), 20 s to connect, 40 s in all,
/// and at most `max_bytes` read.
pub fn http_get(url: &str, query: &[(&str, &str)], headers: &[(&str, &str)], max_bytes: u64) -> Result<Vec<u8>, String> {
    let full = build_url(url, query)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(40)))
        .user_agent(concat!("Svitlo/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut req = agent.get(&full).header("Accept", "application/json");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut resp = req.call().map_err(|e| e.to_string())?;
    if resp.status().as_u16() != 200 {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let mut body = Vec::new();
    resp.body_mut().as_reader().take(max_bytes + 1).read_to_end(&mut body).map_err(|e| e.to_string())?;
    if body.len() as u64 > max_bytes {
        return Err(tr("завелика відповідь", "response too large").into());
    }
    Ok(body)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Replays saved answers by URL prefix; records what was asked.
    pub struct Replay(pub HashMap<&'static str, &'static str>);

    impl Net for Replay {
        fn get(&self, url: &str, query: &[(&str, &str)], _: &[(&str, &str)], _: u64) -> Result<Vec<u8>, String> {
            build_url(url, query)?;
            self.0.iter().find(|(k, _)| url.starts_with(*k)).map(|(_, v)| v.as_bytes().to_vec()).ok_or(format!("no fixture for {url}"))
        }
        fn page(&self, _: &'static str, _: &str, _: serde_json::Value, _: bool) -> Result<String, String> {
            Err("no page".into())
        }
    }

    #[test]
    fn only_allowed_hosts() {
        assert!(build_url("https://app.yasno.ua/api/x", &[]).is_ok());
        assert!(build_url("http://app.yasno.ua/api/x", &[]).is_err());
        assert!(build_url("https://evil.example/api", &[]).is_err());
        assert!(build_url("https://app.yasno.ua.evil.example/", &[]).is_err());
        assert!(build_url("https://app.yasno.ua@evil.example/", &[]).is_err());
        assert_eq!(
            build_url("https://api-poweron.toe.com.ua/api/a", &[("after", "2026-12-03T12:00:00+00:00"), ("city.id", "1 2")]).unwrap(),
            "https://api-poweron.toe.com.ua/api/a?after=2026-12-03T12%3A00%3A00%2B00%3A00&city.id=1%202"
        );
    }

    #[test]
    fn every_region_has_a_provider() {
        let mut ids: Vec<_> = REGIONS.iter().map(|r| r.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 9);
        assert!(region(crate::schedule::DEFAULT_REGION).is_some());
    }

    /// Hits the real sources. `cargo test -- --ignored live` from a machine with network.
    #[test]
    #[ignore = "network"]
    fn live_sources() {
        struct Live;
        impl Net for Live {
            fn get(&self, url: &str, q: &[(&str, &str)], h: &[(&str, &str)], max: u64) -> Result<Vec<u8>, String> {
                http_get(url, q, h, max)
            }
            fn page(&self, _: &'static str, _: &str, _: serde_json::Value, _: bool) -> Result<String, String> {
                Err("no WebView in tests".into())
            }
        }
        let now = Utc::now();
        let s = |region: &str, group: &str| Settings {
            region: region.into(), city: String::new(), street: String::new(), house: String::new(),
            group: group.into(), ids: vec![], district: String::new(),
        };
        for (region, group) in [("dtek-kem", "1.1"), ("dtek-dnem", "1.1"), ("cek", "1.1"), ("lviv", "1.1"), ("mykolaiv", "1.1"), ("ivano-frankivsk", "1.1")] {
            let r = provider(region).unwrap().fetch(&Live, &s(region, group), now);
            println!("{region}: {:?}", r.as_ref().map(|x| (x.days.len(), x.updated_at)));
            assert!(r.is_ok(), "{region}: {r:?}");
        }
        // Ternopil: a public address (Тернопіль, вул. Руська, 1).
        let t = Settings { house: "1".into(), ids: vec!["1032".into(), "10035".into()], ..s("ternopil", "3.2") };
        assert!(ternopil::Ternopil.fetch(&Live, &t, now).is_ok());
        let found = yasno::Yasno { region: 25, dso: 902, has_cities: false }.options(&Live, &[], "Хрещатик").unwrap();
        assert!(!found.is_empty());
    }
}
