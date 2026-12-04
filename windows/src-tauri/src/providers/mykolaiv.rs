//! Mykolaivoblenergo: the off.energy.mk.ua JSON API. Port of Sources/Svitlo/Providers/Mykolaiv.swift;
//! formats after fastiuk/ukraine-energy-monitor (MIT).
//!
//! `outage-queue/by-type/3` → queues `[{"id": 14, "name": "1.1"}]`, `schedule/time-series` → half-hours,
//! `v2/schedule/active` → one item per day: `{"from": "<Kyiv midnight in UTC>", "series": [{"time_series_id",
//! "outage_queue_id", "type": "OFF" | "SURE_OFF" | "PROBABLY_OFF", "updated_at"}]}`.
//! Address lookup: `addr/filii` → `filii/{id}/ns` → `ns/{id}/street` → `street/{id}/dom` → `dom/{id}/outage-queue`.

use super::{json, step, twelve_groups, Choice, Net, Provider, Step, StepKind, DEFAULT_MAX_BYTES};
use crate::schedule::*;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

const BASE: &str = "https://off.energy.mk.ua/api";
const LARGE: u64 = 4 << 20;

pub struct Mykolaiv;

impl Provider for Mykolaiv {
    fn steps(&self) -> Vec<Step> {
        vec![step(StepKind::District, 0), step(StepKind::City, 0), step(StepKind::Street, 0), step(StepKind::House, 0)]
    }
    fn groups(&self) -> Vec<String> {
        twelve_groups()
    }

    fn options(&self, net: &dyn Net, path: &[Choice], _query: &str) -> Result<Vec<Choice>, String> {
        let levels = [("addr/filii", "idfilial", "fullname"), ("addr/filii/{}/ns", "idnaspunkt", "naznaspunkt"),
                      ("addr/ns/{}/street", "idstreet", "nazstreet"), ("addr/street/{}/dom", "iddom", "nazdom")];
        let (template, id_field, name_field) = *levels.get(path.len()).ok_or("no such step")?;
        let url = format!("{BASE}/{}", template.replace("{}", path.last().map(|c| c.id.as_str()).unwrap_or("")));
        let rows: Vec<HashMap<String, Value>> = json(net, &url, &[], LARGE)?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                let id = match row.get(id_field)? {
                    Value::String(s) => s.clone(),
                    Value::Null => return None,
                    v => v.to_string(),
                };
                let name = row.get(name_field)?.as_str()?.trim();
                (!name.is_empty()).then(|| Choice::new(id, name))
            })
            .collect())
    }

    fn house_groups(&self, net: &dyn Net, path: &[Choice]) -> Result<Vec<String>, String> {
        #[derive(Deserialize)]
        struct Named {
            name: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Row {
            outage: Option<Named>,
            outage_type: Option<Named>,
        }
        let id = path.last().map(|c| c.id.as_str()).unwrap_or("");
        let rows: Vec<Row> = json(net, &format!("{BASE}/addr/dom/{id}/outage-queue"), &[], DEFAULT_MAX_BYTES)?;
        // Only hourly schedules (ГПВ) count; the same house may also be in emergency queues.
        Ok(rows
            .into_iter()
            .filter(|r| r.outage_type.as_ref().and_then(|t| t.name.as_deref()) == Some("ГПВ"))
            .filter_map(|r| r.outage?.name)
            .collect())
    }

    fn fetch(&self, net: &dyn Net, s: &Settings, now: DateTime<Utc>) -> Result<Schedule, String> {
        let queues = net.get(&format!("{BASE}/outage-queue/by-type/3"), &[], &[], DEFAULT_MAX_BYTES)?;
        let series = net.get(&format!("{BASE}/schedule/time-series"), &[], &[], DEFAULT_MAX_BYTES)?;
        let active = net.get(&format!("{BASE}/v2/schedule/active"), &[], &[], LARGE)?;
        parse(&queues, &series, &active, &s.group, now)
    }
}

#[derive(Deserialize)]
struct Queue {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
struct TimeSlot {
    id: i64,
    start: String,
    end: String,
}

#[derive(Deserialize)]
struct Cell {
    time_series_id: i64,
    outage_queue_id: i64,
    #[serde(rename = "type")]
    kind: String,
    updated_at: Option<String>,
}

#[derive(Deserialize)]
struct Day {
    from: String,
    series: Vec<Cell>,
}

pub fn parse(queues: &[u8], series: &[u8], active: &[u8], group: &str, now: DateTime<Utc>) -> Result<Schedule, String> {
    let bad = |e: serde_json::Error| format!("Mykolaiv: {e}");
    let q: Vec<Queue> = serde_json::from_slice(queues).map_err(bad)?;
    let t: Vec<TimeSlot> = serde_json::from_slice(series).map_err(bad)?;
    let a: Vec<Day> = serde_json::from_slice(active).map_err(bad)?;
    let queue = q
        .iter()
        .find(|x| x.name == group)
        .ok_or_else(|| format!("{} {group}", tr("у графіку джерела немає групи", "the source's schedule has no group")))?
        .id;
    let slots: HashMap<i64, (i64, i64)> = t
        .iter()
        .filter_map(|s| {
            let (from, to) = (minutes(&s.start)?, minutes(&s.end)?);
            Some((s.id, (from, if to == 0 { 1440 } else { to })))
        })
        .collect();

    let mut updated = vec![];
    let mut days: Vec<DaySchedule> = a
        .iter()
        .filter_map(|item| {
            // `from` is Kyiv midnight written in UTC.
            let date = start_of_day(iso_date(&item.from)? + Duration::hours(1));
            let outages: Vec<Interval> = item
                .series
                .iter()
                .filter(|c| c.outage_queue_id == queue)
                .filter_map(|c| {
                    updated.extend(c.updated_at.as_deref().and_then(iso_date));
                    let (from, to) = *slots.get(&c.time_series_id)?;
                    match c.kind.as_str() {
                        "OFF" | "SURE_OFF" => Some(interval(date, from, to, SlotStatus::Off)),
                        "PROBABLY_OFF" => Some(interval(date, from, to, SlotStatus::Possible)),
                        _ => None,
                    }
                })
                .collect();
            Some(DaySchedule::with_outages(date, &outages, false))
        })
        .collect();
    if days.is_empty() {
        return Err("Mykolaiv: no days".into());
    }
    days.sort_by_key(|d| d.date);
    Ok(Schedule { days, updated_at: updated.into_iter().max(), fetched_at: now, outage: None, house_groups: None })
}
