//! DTEK sites with the `DisconSchedule` page (Kyiv Regional Grids, Odesa Grids), read in the
//! hidden WebView. Port of Sources/Svitlo/Providers/DTEK.swift; the JS is the same text.
//!
//! `fact.data["<Kyiv midnight, unix>"]["GPV5.1"]["1".."24"]` and the weekly `preset.data["GPV5.1"]["1".."7"]`
//! hold one code per hour; `first` / `second` mean no power in that half of it.

use super::{step, Choice, Net, Provider, Step, StepKind};
use crate::schedule::*;
use chrono::{DateTime, Datelike, Duration, Utc};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

pub const KREM: &str = "www.dtek-krem.com.ua";
pub const OEM: &str = "www.dtek-oem.com.ua";

pub struct Dtek {
    pub host: &'static str,
}

impl Provider for Dtek {
    fn steps(&self) -> Vec<Step> {
        vec![step(StepKind::City, 0), step(StepKind::Street, 0), step(StepKind::House, 0)]
    }

    fn options(&self, net: &dyn Net, path: &[Choice], _query: &str) -> Result<Vec<Choice>, String> {
        if path.len() < 2 {
            let raw = net.page(self.host, STREETS_JS, json!({}), false)?;
            let streets: HashMap<String, Vec<String>> = serde_json::from_str(&raw).map_err(|e| format!("DisconSchedule.streets: {e}"))?;
            let names: Vec<String> = match path.first() {
                None => streets.into_keys().collect(),
                Some(city) => streets.get(&city.id).cloned().unwrap_or_default(),
            };
            return Ok(names.into_iter().map(|n| Choice::new(n.clone(), n)).collect());
        }
        let raw = net.page(self.host, HOUSES_JS, json!({ "city": path[0].id, "street": path[1].id }), false)?;
        let houses: HashMap<String, Vec<String>> = serde_json::from_str(&raw).map_err(|e| format!("getHomeNum: {e}"))?;
        Ok(houses
            .into_iter()
            .map(|(h, groups)| Choice { id: h.clone(), label: h, groups: groups.iter().map(|g| group_from_site(g)).collect() })
            .collect())
    }

    fn fetch(&self, net: &dyn Net, s: &Settings, now: DateTime<Utc>) -> Result<Schedule, String> {
        let args = json!({ "group": format!("GPV{}", s.group), "city": s.city, "street": s.street, "house": s.house });
        parse(&net.page(self.host, EXTRACT_JS, args, true)?, &s.group, now)
    }
}

/// "GPV5.1" → "5.1".
pub fn group_from_site(key: &str) -> String {
    key.strip_prefix("GPV").unwrap_or(key).to_string()
}

/// Statuses for the two halves of an hour, per DTEK's `preset.time_type` codes.
pub fn halves(code: &str) -> (SlotStatus, SlotStatus) {
    use SlotStatus::*;
    match code {
        "yes" => (On, On),
        "no" => (Off, Off),
        "maybe" => (Possible, Possible),
        "first" => (Off, On),
        "second" => (On, Off),
        "mfirst" => (Possible, On),
        "msecond" => (On, Possible),
        _ => (Possible, Possible), // unknown code: warn rather than claim there is power
    }
}

#[derive(Deserialize)]
struct RawHouse {
    start_date: Option<String>,
    end_date: Option<String>,
    sub_type: Option<String>,
    sub_type_reason: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Raw {
    today: i64,
    update: String,
    fact: HashMap<String, Option<HashMap<String, String>>>,
    preset: Option<HashMap<String, HashMap<String, String>>>,
    house: Option<RawHouse>,
}

/// Parses the JSON produced by `EXTRACT_JS`.
pub fn parse(json: &str, group: &str, fetched_at: DateTime<Utc>) -> Result<Schedule, String> {
    let raw: Raw = serde_json::from_str(json).map_err(|e| format!("DisconSchedule: {e}"))?;
    let today = start_of_day(DateTime::from_timestamp(raw.today, 0).ok_or("bad today")?);

    let day = |date: DateTime<Utc>, hours: &HashMap<String, String>, forecast: bool| {
        let outages: Vec<Interval> = (0..24i64)
            .flat_map(|h| {
                let (first, second) = halves(hours.get(&(h + 1).to_string()).map(String::as_str).unwrap_or(""));
                [interval(date, h * 60, h * 60 + 30, first), interval(date, h * 60 + 30, h * 60 + 60, second)]
            })
            .filter(|i| i.status != SlotStatus::On)
            .collect();
        DaySchedule::with_outages(date, &outages, forecast)
    };
    let from_fact_or_preset = |date: DateTime<Utc>| -> Option<DaySchedule> {
        if let Some(Some(hours)) = raw.fact.get(&date.timestamp().to_string()) {
            return Some(day(date, hours, false));
        }
        // Preset keys: 1 = Monday … 7 = Sunday.
        let weekday = kyiv_date(date).weekday().number_from_monday().to_string();
        raw.preset.as_ref()?.get(&weekday).map(|hours| day(date, hours, true))
    };
    let tomorrow = start_of_day(today + Duration::hours(36));
    let days: Vec<DaySchedule> = [today, tomorrow].into_iter().filter_map(from_fact_or_preset).collect();
    if days.is_empty() {
        return Err(format!("{} {group}", tr("у графіку джерела немає групи", "the source's schedule has no group")));
    }

    let outage = raw.house.as_ref().and_then(|h| {
        let start = kyiv_datetime(h.start_date.as_deref()?, "%H:%M %d.%m.%Y")?;
        let end = kyiv_datetime(h.end_date.as_deref()?, "%H:%M %d.%m.%Y")?;
        (start < end).then(|| Outage { start, end, kind: h.sub_type.clone().unwrap_or_default() })
    });
    Ok(Schedule {
        days,
        updated_at: kyiv_datetime(&raw.update, "%d.%m.%Y %H:%M"),
        fetched_at,
        outage,
        house_groups: raw.house.and_then(|h| h.sub_type_reason).map(|g| g.iter().map(|k| group_from_site(k)).collect()),
    })
}

pub const EXTRACT_JS: &str = r#"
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

pub const STREETS_JS: &str = r#"
if (typeof DisconSchedule === 'undefined' || !DisconSchedule.streets || !Object.keys(DisconSchedule.streets).length) return null;
return JSON.stringify(DisconSchedule.streets);
"#;

pub const HOUSES_JS: &str = r#"
if (typeof DisconSchedule === 'undefined' || !DisconSchedule.fact) return null;
const data = await homeNum(city, street);
return JSON.stringify(Object.fromEntries(Object.entries(data).map(([h, v]) => [h, v?.sub_type_reason ?? []])));
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_code_is_possible() {
        assert_eq!(halves("???"), (SlotStatus::Possible, SlotStatus::Possible));
        assert_eq!(halves("mfirst"), (SlotStatus::Possible, SlotStatus::On));
        assert_eq!(group_from_site("GPV5.1"), "5.1");
    }

    #[test]
    fn missing_group_is_an_error() {
        let json = r#"{"today": 1796248800, "update": "03.12.2026 16:32", "fact": {"1796248800": null}, "preset": null, "house": null}"#;
        assert!(parse(json, "9.9", Utc::now()).is_err());
    }
}
