//! Lvivoblenergo: the text schedule in `rawHtml` of the "Today" / "Tomorrow" menu items on
//! api.loe.lviv.ua. Port of Sources/Svitlo/Providers/Lviv.swift; formats after
//! fastiuk/ukraine-energy-monitor (MIT).
//!
//! ```text
//! Графік погодинних відключень на 04.12.2026
//! Інформація станом на 20:50 03.12.2026
//! Група 1.1. Електроенергії немає з 11:00 до 14:30.
//! Група 1.2. Електроенергія є.
//! ```
//! Address lookup on power-api.loe.lviv.ua: `pw_cities`, `pw_streets`, `pw_accounts` (one row per consumer).

use super::{json, step, twelve_groups, Choice, Net, Provider, Step, StepKind, DEFAULT_MAX_BYTES};
use crate::schedule::*;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::HashMap;

const API: &str = "https://api.loe.lviv.ua/api";
const DIRECTORY: &str = "https://power-api.loe.lviv.ua/api";
/// The two fixed menu items; the whole menu (with a multi-megabyte archive) is read only if they move.
const ITEMS: [(&str, u32); 2] = [("Today", 238), ("Tomorrow", 256)];
const BIG: u64 = 8 << 20;

pub struct Lviv;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    name: Option<String>,
    raw_html: Option<String>,
}

impl Provider for Lviv {
    fn steps(&self) -> Vec<Step> {
        vec![step(StepKind::City, 3), step(StepKind::Street, 3), step(StepKind::House, 0)]
    }
    fn groups(&self) -> Vec<String> {
        twelve_groups()
    }

    fn options(&self, net: &dyn Net, path: &[Choice], query: &str) -> Result<Vec<Choice>, String> {
        #[derive(Deserialize)]
        struct Otg {
            name: Option<String>,
        }
        #[derive(Deserialize)]
        struct Named {
            id: i64,
            name: String,
            otg: Option<Otg>,
        }
        match path.len() {
            0 => {
                let cities: Vec<Named> = json(net, &format!("{DIRECTORY}/pw_cities"), &[("pagination", "false"), ("name", query)], DEFAULT_MAX_BYTES)?;
                Ok(cities
                    .iter()
                    .map(|c| {
                        let namesakes = cities.iter().filter(|o| o.name == c.name).count() > 1;
                        let otg = c.otg.as_ref().and_then(|o| o.name.clone()).unwrap_or_default();
                        Choice::new(c.id.to_string(), if namesakes { format!("{} ({otg})", c.name) } else { c.name.clone() })
                    })
                    .collect())
            }
            1 => {
                let q = [("pagination", "false"), ("city.id", path[0].id.as_str()), ("name", query)];
                let streets: Vec<Named> = json(net, &format!("{DIRECTORY}/pw_streets"), &q, DEFAULT_MAX_BYTES)?;
                Ok(streets.into_iter().map(|s| Choice::new(s.id.to_string(), s.name)).collect())
            }
            _ => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Account {
                    building_name: Option<String>,
                    cherg_gpv: Option<String>,
                }
                // One row per consumer: ~2 MB for a long street.
                let q = [("pagination", "false"), ("city.id", path[0].id.as_str()), ("street.id", path[1].id.as_str())];
                let rows: Vec<Account> = json(net, &format!("{DIRECTORY}/pw_accounts"), &q, BIG)?;
                Ok(buildings(rows.into_iter().map(|r| (r.building_name.unwrap_or_default(), r.cherg_gpv.unwrap_or_default()))))
            }
        }
    }

    fn fetch(&self, net: &dyn Net, s: &Settings, now: DateTime<Utc>) -> Result<Schedule, String> {
        // Cloudflare caches these answers for up to 2 h; a unique query fetches a fresh copy.
        let fresh = now.timestamp().to_string();
        let mut items: Vec<Item> = vec![];
        for (name, id) in ITEMS {
            match json::<Item>(net, &format!("{API}/menu_items/{id}"), &[("_", &fresh)], DEFAULT_MAX_BYTES) {
                Ok(item) if item.name.as_deref() == Some(name) => items.push(item),
                _ => {
                    items.clear();
                    break;
                }
            }
        }
        if items.is_empty() {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Menu {
                #[serde(rename = "type")]
                kind: Option<String>,
                menu_items: Option<Vec<Item>>,
            }
            let menus: Vec<Menu> = json(net, &format!("{API}/menus"), &[("page", "1"), ("type", "photo-grafic"), ("_", &fresh)], BIG)?;
            items = menus
                .into_iter()
                .find(|m| m.kind.as_deref() == Some("photo-grafic"))
                .and_then(|m| m.menu_items)
                .unwrap_or_default()
                .into_iter()
                .filter(|i| matches!(i.name.as_deref(), Some("Today" | "Tomorrow")))
                .collect();
        }
        let htmls: Vec<String> = items.into_iter().map(|i| i.raw_html.unwrap_or_default()).collect();
        parse(&htmls, &s.group, now)
    }
}

/// Buildings with their groups, the most common first ("Не входить" and other non-groups dropped).
pub fn buildings(rows: impl IntoIterator<Item = (String, String)>) -> Vec<Choice> {
    let mut counts: HashMap<String, HashMap<String, usize>> = HashMap::new();
    for (building, group) in rows {
        if building.is_empty() {
            continue;
        }
        let group = group.trim().to_string();
        let valid = group_label(&group).is_some_and(|(g, rest)| g == group && rest.is_empty());
        *counts.entry(building).or_default().entry(group).or_default() += valid as usize;
    }
    counts
        .into_iter()
        .map(|(building, groups)| {
            let mut g: Vec<(String, usize)> = groups.into_iter().filter(|(_, n)| *n > 0).collect();
            g.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            Choice { id: building.clone(), label: building, groups: g.into_iter().map(|(k, _)| k).collect() }
        })
        .collect()
}

// MARK: - Text parsing (no regex crate: a few small scanners)

/// `s` split after 1–`max` (at least `min`) ASCII digits.
fn digits(s: &str, min: usize, max: usize) -> Option<(&str, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    (min..=max).contains(&n).then(|| s.split_at(n))
}

/// `s` without leading whitespace, if there was some.
fn ws(s: &str) -> Option<&str> {
    let t = s.trim_start();
    (t.len() < s.len()).then_some(t)
}

/// "11:00…" → (660, "…").
fn take_time(s: &str) -> Option<(i64, &str)> {
    let (h, r) = digits(s, 1, 2)?;
    let (m, r) = digits(r.strip_prefix(':')?, 2, 2)?;
    Some((minutes(&format!("{h}:{m}"))?, r))
}

/// "4.12.2026…" → (Kyiv midnight, "…").
fn take_date(s: &str) -> Option<(DateTime<Utc>, &str)> {
    let (d, r) = digits(s, 1, 2)?;
    let (m, r) = digits(r.strip_prefix('.')?, 1, 2)?;
    let (y, r) = digits(r.strip_prefix('.')?, 4, 4)?;
    Some((kyiv_datetime(&format!("{d:0>2}.{m:0>2}.{y}"), "%d.%m.%Y")?, r))
}

/// "5.1…" (spaces around the dot allowed) → ("5.1", "…").
fn group_label(s: &str) -> Option<(String, &str)> {
    let (a, r) = digits(s, 1, 2)?;
    let (b, r) = digits(r.trim_start().strip_prefix('.')?.trim_start(), 1, 2)?;
    Some((format!("{a}.{b}"), r))
}

/// Text of the HTML: paragraphs and line breaks become new lines, other tags vanish.
fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('>') else { break };
        let tag = rest[i + 1..i + j].trim().to_lowercase();
        if tag.starts_with("br") || tag == "/p" || tag == "/div" {
            out.push('\n');
        }
        rest = &rest[i + j + 1..];
    }
    if !rest.contains('<') {
        out.push_str(rest);
    }
    out.replace("&nbsp;", " ")
}

/// Parses the `rawHtml` of each item (today, tomorrow); an empty one means not published yet.
pub fn parse(htmls: &[String], group: &str, now: DateTime<Utc>) -> Result<Schedule, String> {
    let mut days: Vec<DaySchedule> = vec![];
    let mut updated = vec![];
    let mut saw_group = false;
    for html in htmls.iter().filter(|h| h.len() <= 200_000) {
        let text = html_text(html);
        let Some(date) = text.match_indices("на").find_map(|(i, w)| Some(take_date(ws(&text[i + w.len()..])?)?.0)) else { continue };
        let stamp = text.match_indices("станом").find_map(|(i, w)| {
            let r = ws(ws(&text[i + w.len()..])?.strip_prefix("на")?)?;
            let (time, r) = take_time(r)?;
            Some(at(take_date(ws(r)?)?.0, time))
        });
        updated.extend(stamp);
        let line = text.lines().find(|line| {
            line.match_indices("Груп").any(|(i, w)| {
                let r = &line[i + w.len()..];
                let r = r.strip_prefix('а').or_else(|| r.strip_prefix('и'));
                r.and_then(ws).and_then(group_label).is_some_and(|(g, _)| g == group)
            })
        });
        let Some(line) = line else {
            days.push(DaySchedule::new(date, DayStatus::Unknown));
            continue;
        };
        saw_group = true;
        let spans: Vec<Interval> = line
            .match_indices('з')
            .filter_map(|(i, w)| {
                let (from, r) = take_time(ws(&line[i + w.len()..])?)?;
                let (to, _) = take_time(ws(ws(r)?.strip_prefix("до")?)?)?;
                Some(interval(date, from, to, SlotStatus::Off))
            })
            .collect();
        let plain = line.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
        days.push(if !spans.is_empty() {
            DaySchedule::with_outages(date, &spans, false)
        } else if plain.contains("електроенергія є") || plain.contains("відключень не") {
            DaySchedule::with_outages(date, &[], false)
        } else {
            DaySchedule::new(date, DayStatus::Unknown)
        });
    }
    if days.is_empty() {
        return Err("LOE: no schedule".into());
    }
    if !saw_group {
        return Err(format!("{} {group}", tr("у графіку джерела немає групи", "the source's schedule has no group")));
    }
    days.sort_by_key(|d| d.date);
    Ok(Schedule { days, updated_at: updated.into_iter().max(), fetched_at: now, outage: None, house_groups: None })
}
