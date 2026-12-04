//! YASNO public API: Kyiv (DTEK KEM) and Dnipropetrovsk oblast (DTEK DnEM, CEK). Port of
//! Sources/Svitlo/Providers/Yasno.swift; formats after fastiuk/ukraine-energy-monitor (MIT).
//!
//! `regions/{region}/dsos/{dso}/planned-outages` → `{"1.1": {"today": {"slots": [{"start": 0, "end": 300,
//! "type": "NotPlanned"}, …], "date": "2026-12-04T00:00:00+02:00", "status": "ScheduleApplies"}, "tomorrow": …,
//! "updatedOn": "…"}}`; slot bounds are minutes from Kyiv midnight. Address search:
//! `addresses/v2/{cities,streets,houses}?query=` and `addresses/v2/group` → `{"group": 13, "subgroup": 1}`.

use super::{json, step, Choice, Net, Provider, Step, StepKind, DEFAULT_MAX_BYTES};
use crate::schedule::*;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::HashMap;

const BASE: &str = "https://app.yasno.ua/api/blackout-service/public/shutdowns";

pub struct Yasno {
    pub region: u32,
    pub dso: u32,
    pub has_cities: bool,
}

impl Yasno {
    fn params(&self, path: &[Choice]) -> Vec<(String, String)> {
        let names = if self.has_cities { vec!["cityId", "streetId", "houseId"] } else { vec!["streetId", "houseId"] };
        [("regionId".to_string(), self.region.to_string()), ("dsoId".to_string(), self.dso.to_string())]
            .into_iter()
            .chain(names.into_iter().zip(path).map(|(n, c)| (n.to_string(), c.id.clone())))
            .collect()
    }
}

fn pairs(v: &[(String, String)]) -> Vec<(&str, &str)> {
    v.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect()
}

impl Provider for Yasno {
    fn steps(&self) -> Vec<Step> {
        let mut steps = if self.has_cities { vec![step(StepKind::City, 3)] } else { vec![] };
        steps.extend([step(StepKind::Street, 3), step(StepKind::House, 1)]);
        steps
    }

    fn options(&self, net: &dyn Net, path: &[Choice], query: &str) -> Result<Vec<Choice>, String> {
        let kind = self.steps().get(path.len()).ok_or("no such step")?.kind;
        let endpoint = match kind {
            StepKind::City => "cities",
            StepKind::Street => "streets",
            _ => "houses",
        };
        // The directory writes "8А" where people type "8-а": search houses by the number.
        let digits: String = query.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
        let term = if kind == StepKind::House && !digits.is_empty() { digits } else { query.to_string() };
        let mut params = self.params(path);
        params.push(("query".into(), term));
        #[derive(Deserialize)]
        struct Item {
            id: i64,
            value: String,
        }
        let items: Vec<Item> = json(net, &format!("{BASE}/addresses/v2/{endpoint}"), &pairs(&params), DEFAULT_MAX_BYTES)?;
        Ok(items.into_iter().map(|i| Choice::new(i.id.to_string(), i.value.trim())).collect())
    }

    fn house_groups(&self, net: &dyn Net, path: &[Choice]) -> Result<Vec<String>, String> {
        #[derive(Deserialize)]
        struct Group {
            group: i64,
            subgroup: i64,
        }
        let g: Group = json(net, &format!("{BASE}/addresses/v2/group"), &pairs(&self.params(path)), DEFAULT_MAX_BYTES)?;
        Ok(vec![format!("{}.{}", g.group, g.subgroup)])
    }

    fn fetch(&self, net: &dyn Net, s: &Settings, now: DateTime<Utc>) -> Result<Schedule, String> {
        let url = format!("{BASE}/regions/{}/dsos/{}/planned-outages", self.region, self.dso);
        parse(&net.get(&url, &[], &[], DEFAULT_MAX_BYTES)?, &s.group, now)
    }
}

#[derive(Deserialize)]
struct Slot {
    start: i64,
    end: i64,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Day {
    slots: Option<Vec<Slot>>,
    date: Option<String>,
    status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    today: Option<Day>,
    tomorrow: Option<Day>,
    updated_on: Option<String>,
}

pub fn parse(data: &[u8], group: &str, fetched_at: DateTime<Utc>) -> Result<Schedule, String> {
    let mut payload: HashMap<String, Entry> = serde_json::from_slice(data).map_err(|e| format!("YASNO: {e}"))?;
    let entry = payload
        .remove(group)
        .ok_or_else(|| format!("{} {group}", tr("у графіку джерела немає групи", "the source's schedule has no group")))?;
    let days: Vec<DaySchedule> = [entry.today, entry.tomorrow]
        .into_iter()
        .flatten()
        .filter_map(|raw| {
            let date = start_of_day(iso_date(raw.date.as_deref()?)?);
            Some(match raw.status.as_deref() {
                Some("ScheduleApplies") => {
                    let mut outages = vec![];
                    for slot in raw.slots.unwrap_or_default() {
                        if !(0 <= slot.start && slot.start < slot.end && slot.end <= 1440) {
                            return Some(DaySchedule::new(date, DayStatus::Unknown));
                        }
                        match slot.kind.as_str() {
                            "NotPlanned" => {}
                            "Definite" => outages.push(interval(date, slot.start, slot.end, SlotStatus::Off)),
                            t if t.starts_with("Possib") || t.starts_with("Probab") => {
                                outages.push(interval(date, slot.start, slot.end, SlotStatus::Possible))
                            }
                            _ => return Some(DaySchedule::new(date, DayStatus::Unknown)),
                        }
                    }
                    DaySchedule::with_outages(date, &outages, false)
                }
                Some("NoOutages") => DaySchedule::with_outages(date, &[], false),
                Some("EmergencyShutdowns") => DaySchedule::new(date, DayStatus::Emergency),
                _ => DaySchedule::new(date, DayStatus::Unknown), // WaitingForSchedule and anything new
            })
        })
        .collect();
    if days.is_empty() {
        return Err("YASNO: no days".into());
    }
    Ok(Schedule { days, updated_at: entry.updated_on.as_deref().and_then(iso_date), fetched_at, outage: None, house_groups: None })
}
