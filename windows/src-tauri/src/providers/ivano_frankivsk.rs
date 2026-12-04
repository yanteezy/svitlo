//! Prykarpattiaoblenergo (Ivano-Frankivsk): `be-svitlo.oe.if.ua/schedule-by-queue?queue=1.1`.
//! Port of Sources/Svitlo/Providers/IvanoFrankivsk.swift; formats after fastiuk/ukraine-energy-monitor (MIT).
//! Intervals are outages; an empty list on a listed day means power all day; a missing queue, no data.
//! No address lookup: the group is picked from the list.

use super::{twelve_groups, Choice, Net, Provider, Step, DEFAULT_MAX_BYTES};
use crate::schedule::*;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::HashMap;

const URL: &str = "https://be-svitlo.oe.if.ua/schedule-by-queue";

pub struct IvanoFrankivsk;

impl Provider for IvanoFrankivsk {
    fn steps(&self) -> Vec<Step> {
        vec![]
    }
    fn groups(&self) -> Vec<String> {
        twelve_groups()
    }
    fn options(&self, _: &dyn Net, _: &[Choice], _: &str) -> Result<Vec<Choice>, String> {
        Ok(vec![])
    }
    fn fetch(&self, net: &dyn Net, s: &Settings, now: DateTime<Utc>) -> Result<Schedule, String> {
        parse(&net.get(URL, &[("queue", &s.group)], &[], DEFAULT_MAX_BYTES)?, &s.group, now)
    }
}

#[derive(Deserialize)]
struct Span {
    from: String,
    to: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    event_date: String,
    queues: Option<HashMap<String, Vec<Span>>>,
    created_at: Option<String>,
    schedule_approved_since: Option<String>,
}

pub fn parse(data: &[u8], group: &str, now: DateTime<Utc>) -> Result<Schedule, String> {
    let items: Vec<Day> = serde_json::from_slice(data).map_err(|e| format!("Prykarpattia: {e}"))?;
    let mut updated = vec![];
    let mut days: Vec<DaySchedule> = items
        .iter()
        .filter_map(|item| {
            let date = kyiv_datetime(&item.event_date, "%d.%m.%Y")?;
            if let Some(u) = item.schedule_approved_since.as_ref().or(item.created_at.as_ref()).and_then(|t| kyiv_datetime(t, "%d.%m.%Y %H:%M")) {
                updated.push(u);
            }
            let Some(spans) = item.queues.as_ref().and_then(|q| q.get(group)) else {
                return Some(DaySchedule::new(date, DayStatus::Unknown));
            };
            let outages: Vec<Interval> = spans
                .iter()
                .filter_map(|s| Some(interval(date, minutes(&s.from)?, minutes(&s.to)?, SlotStatus::Off)))
                .collect();
            Some(DaySchedule::with_outages(date, &outages, false))
        })
        .collect();
    // Nothing published yet is not an error: show "no schedule yet" for today.
    if days.is_empty() {
        days.push(DaySchedule::new(start_of_day(now), DayStatus::Unknown));
    }
    days.sort_by_key(|d| d.date);
    Ok(Schedule { days, updated_at: updated.into_iter().max(), fetched_at: now, outage: None, house_groups: None })
}
