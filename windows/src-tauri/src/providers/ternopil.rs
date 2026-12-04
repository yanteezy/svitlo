//! Ternopiloblenergo: api-poweron.toe.com.ua, one address per request. Port of
//! Sources/Svitlo/Providers/Ternopil.swift; formats after fastiuk/ukraine-energy-monitor (MIT).
//!
//! `a_gpv_g?after=…&before=…&time=<cityId><streetId><house>` with `X-debug-key: base64("<city>/<street>/<house>")`
//! → `{"hydra:member": [{"dateGraph", "dateCreate", "dataJson": {"3.2": {"times": {"19:30": "1", …}}}}]}`;
//! `"0"` power, `"1"` none, `"10"` maybe none. The lookup is required: the schedule exists only per address.

use super::{json, lviv, step, Choice, Net, Provider, Step, StepKind, DEFAULT_MAX_BYTES};
use crate::schedule::*;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::Value;

const API: &str = "https://api-poweron.toe.com.ua/api";

pub struct Ternopil;

impl Provider for Ternopil {
    fn steps(&self) -> Vec<Step> {
        vec![step(StepKind::City, 3), step(StepKind::Street, 3), step(StepKind::House, 0)]
    }

    /// The city and street ids are needed for every request.
    fn accepts(&self, s: &Settings) -> bool {
        s.ids.len() >= 2 && !s.house.trim().is_empty()
    }

    fn options(&self, net: &dyn Net, path: &[Choice], query: &str) -> Result<Vec<Choice>, String> {
        #[derive(Deserialize)]
        struct Named {
            id: i64,
            name: String,
        }
        match path.len() {
            0 => {
                let cities: Vec<Named> = json(net, &format!("{API}/pw_cities"), &[("pagination", "false"), ("name", query)], DEFAULT_MAX_BYTES)?;
                Ok(cities.into_iter().map(|c| Choice::new(c.id.to_string(), c.name)).collect())
            }
            1 => {
                let q = [("pagination", "false"), ("city.id", path[0].id.as_str()), ("name", query)];
                let streets: Vec<Named> = json(net, &format!("{API}/pw_streets"), &q, DEFAULT_MAX_BYTES)?;
                Ok(streets.into_iter().map(|s| Choice::new(s.id.to_string(), s.name)).collect())
            }
            _ => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Building {
                    building_name: Option<String>,
                    cherg_gpv: Option<String>,
                }
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Buildings {
                    building_names: Option<Vec<Building>>,
                }
                let q = [("cityId", path[0].id.as_str()), ("streetId", path[1].id.as_str())];
                let list: Buildings = json(net, &format!("{API}/pw-accounts/building-names"), &q, 4 << 20)?;
                Ok(lviv::buildings(
                    list.building_names.unwrap_or_default().into_iter().map(|b| (b.building_name.unwrap_or_default(), b.cherg_gpv.unwrap_or_default())),
                ))
            }
        }
    }

    fn fetch(&self, net: &dyn Net, s: &Settings, now: DateTime<Utc>) -> Result<Schedule, String> {
        if !self.accepts(s) {
            return Err("Ternopil: address ids missing".into());
        }
        let key = format!("{}/{}/{}", s.ids[0], s.ids[1], s.house);
        let day = kyiv_date(now);
        // The same window the site asks for: yesterday noon to tomorrow, written as UTC.
        let after = format!("{}T12:00:00+00:00", (day - Duration::days(1)).format("%Y-%m-%d"));
        let before = format!("{}T00:00:00+00:00", (day + Duration::days(1)).format("%Y-%m-%d"));
        let time = key.replace('/', "");
        let header = base64(key.as_bytes());
        let data = net.get(
            &format!("{API}/a_gpv_g"),
            &[("after", &after), ("before", &before), ("time", &time)],
            &[("Accept", "application/ld+json"), ("X-debug-key", &header)],
            DEFAULT_MAX_BYTES,
        )?;
        parse(&data, &s.group, now)
    }
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes
        .chunks(3)
        .flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(move |i| if i <= c.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
        })
        .collect()
}

pub fn parse(data: &[u8], group: &str, now: DateTime<Utc>) -> Result<Schedule, String> {
    let root: Value = serde_json::from_slice(data).map_err(|e| format!("Ternopil: {e}"))?;
    // `hydra:member` is null when nothing is published.
    let members = root.get("hydra:member").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut updated = vec![];
    let mut days: Vec<DaySchedule> = vec![];
    for m in &members {
        let Some(date) = m.get("dateGraph").and_then(Value::as_str).and_then(|g| kyiv_datetime(g.get(..10)?, "%Y-%m-%d")) else { continue };
        let Some(groups) = m.get("dataJson").and_then(Value::as_object) else { continue };
        // Only the address's own group comes back; fall back to it if the saved label differs.
        let entry = groups.get(group).or_else(|| (groups.len() == 1).then(|| groups.values().next()).flatten());
        let Some(times) = entry.and_then(|e| e.get("times")).and_then(Value::as_object) else { continue };
        updated.extend(m.get("dateCreate").and_then(Value::as_str).and_then(iso_date));
        let outages: Vec<Interval> = times
            .iter()
            .filter_map(|(time, value)| {
                let from = minutes(time)?;
                let v = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
                match v.as_str() {
                    "1" => Some(interval(date, from, from + 30, SlotStatus::Off)),
                    "10" => Some(interval(date, from, from + 30, SlotStatus::Possible)),
                    _ => None,
                }
            })
            .collect();
        days.retain(|d| d.date != date);
        days.push(DaySchedule::with_outages(date, &outages, false));
    }
    if days.is_empty() {
        if members.is_empty() {
            return Ok(Schedule { days: vec![DaySchedule::new(start_of_day(now), DayStatus::Unknown)], updated_at: None, fetched_at: now, outage: None, house_groups: None });
        }
        return Err(format!("{} {group}", tr("у графіку джерела немає групи", "the source's schedule has no group")));
    }
    days.sort_by_key(|d| d.date);
    Ok(Schedule { days, updated_at: updated.into_iter().max(), fetched_at: now, outage: None, house_groups: None })
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_site() {
        assert_eq!(super::base64(b"1032/10035/1"), "MTAzMi8xMDAzNS8x");
        assert_eq!(super::base64(b"ab"), "YWI=");
        assert_eq!(super::base64(b"a"), "YQ==");
    }
}
