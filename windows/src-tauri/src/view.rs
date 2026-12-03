//! Ready-to-render view model for the popover (all logic and wording stay in Rust,
//! the web frontend only draws it). Same texts as Sources/Svitlo/PopoverView.swift.

use crate::schedule::*;
use crate::store::AppData;
use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewModel {
    pub settings: Option<Settings>,
    pub header: Option<String>,
    pub group_warning: Option<String>,
    pub status: Option<StatusView>,
    pub today: Option<DayView>,
    pub tomorrow: Option<DayView>,
    pub site_update: Option<String>,
    pub checked: Option<String>,
    pub stale: bool,
    pub last_error: Option<String>,
    pub is_refreshing: bool,
    pub notifications: bool,
    pub autostart: bool,
    pub settings_note: Option<String>,
    /// "uk" or "en": the frontend translates its own static labels.
    pub language: &'static str,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusView {
    pub kind: SlotStatus,
    pub title: &'static str,
    pub next: String,
    pub progress: f64,
    pub start: String,
    pub end: String,
    pub outage_kind: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayView {
    pub is_forecast: bool,
    pub hours: Vec<HourView>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HourView {
    pub label: String,
    pub slots: Vec<SlotView>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotView {
    pub status: SlotStatus,
    pub is_now: bool,
    pub label: String,
}

pub fn build(data: &AppData, autostart: bool, now: DateTime<Utc>) -> ViewModel {
    let schedule = data.schedule.as_ref();
    let settings = data.settings.as_ref();

    let status = schedule.and_then(|s| s.now(now)).map(|(cur, next)| {
        let total = (cur.end - cur.start).num_seconds().max(1) as f64;
        let outage = schedule.and_then(|s| s.outage.as_ref()).filter(|o| o.start <= now && now < o.end);
        StatusView {
            kind: cur.status,
            title: cur.status.title(),
            next: next_text(next.map(|n| n.status), cur.end, now),
            progress: ((now - cur.start).num_seconds() as f64 / total).clamp(0.0, 1.0),
            start: hm(cur.start),
            end: hm(cur.end),
            outage_kind: outage.map(|o| o.kind.clone()),
        }
    });

    let day_view = |offset: i64| {
        let s = schedule?;
        let day = s.day(offset, now)?;
        Some(DayView {
            is_forecast: day.is_forecast,
            hours: day
                .slots
                .chunks(2)
                .enumerate()
                .map(|(h, pair)| HourView {
                    label: format!("{h:02}"),
                    slots: pair
                        .iter()
                        .map(|slot| {
                            // The live outage wins over the planned status for any slot it touches.
                            let status = match &s.outage {
                                Some(o) if o.start < slot.end() && o.end > slot.start => SlotStatus::Off,
                                _ => slot.status,
                            };
                            SlotView {
                                status,
                                is_now: slot.start <= now && now < slot.end(),
                                label: format!("{}–{}, {}", hm(slot.start), hm(slot.end()), status.spoken()),
                            }
                        })
                        .collect(),
                })
                .collect(),
        })
    };

    let group_warning = match (settings, schedule.and_then(|s| s.house_groups.as_ref())) {
        (Some(st), Some(groups)) if !groups.is_empty() && !groups.contains(&st.site_group()) => Some(format!(
            "{}{}",
            tr("ДТЕК вказує для будинку іншу групу: ", "DTEK lists another group for this house: "),
            groups.iter().map(|g| Settings::group_from_site(g)).collect::<Vec<_>>().join(", ")
        )),
        _ => None,
    };

    ViewModel {
        settings: data.settings.clone(),
        header: settings.map(|s| format!("{} · {} {}", s.address_line(), tr("Група", "Group"), s.group)),
        group_warning,
        status,
        today: day_view(0),
        tomorrow: day_view(1),
        site_update: schedule.map(|s| format!("{} {}", tr("Графік ДТЕК від", "DTEK schedule of"), s.site_update)),
        checked: schedule.map(|s| format!("{} {}", tr("Перевірено", "Checked"), relative_text((now - s.fetched_at).num_seconds()))),
        stale: schedule.is_some_and(|s| (now - s.fetched_at).num_seconds() > 3 * 3600),
        last_error: data.last_error.clone(),
        is_refreshing: data.is_refreshing,
        notifications: data.notifications,
        autostart,
        settings_note: data.settings_note.clone(),
        language: if is_english() { "en" } else { "uk" },
    }
}

/// Tray tooltip and icon state, e.g. ("Світло є ще 2:15", Some(On)).
pub fn tray(data: &AppData, now: DateTime<Utc>) -> (String, Option<SlotStatus>) {
    match data.schedule.as_ref().and_then(|s| s.now(now)) {
        Some((cur, _)) => {
            let left = clock_text((cur.end - now).num_seconds());
            let text = match cur.status {
                SlotStatus::On => tr("Світло є ще", "Power on for"),
                SlotStatus::Off => tr("Без світла ще", "Power off for"),
                SlotStatus::Possible => tr("Можливе відключення ще", "Possible outage for"),
            };
            let text = format!("{text} {left}");
            (text, Some(cur.status))
        }
        None if data.settings.is_none() => (tr("Світло: вкажіть адресу", "Svitlo: enter your address").into(), None),
        None => (tr("Світло: немає даних", "Svitlo: no data").into(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../Tests/Fixtures/dtek-2026-12-03.json");

    #[test]
    fn view_at_seven_pm() {
        let at = |h: i64, m: i64| DateTime::from_timestamp(1796248800 + h * 3600 + m * 60, 0).unwrap();
        let mut data = AppData::default();
        data.settings = Some(Settings { city: "м. Тестове".into(), street: "вул. Вигадана".into(), house: "1А".into(), group: "5.1".into() });
        data.schedule = Some(Schedule::parse(FIXTURE, at(18, 58)).unwrap());

        let v = build(&data, false, at(19, 0));
        assert_eq!(v.header.as_deref(), Some("м. Тестове · вул. Вигадана, 1А · Група 5.1"));
        let st = v.status.unwrap();
        assert_eq!(st.title, "Зараз без світла");
        assert_eq!((st.start.as_str(), st.end.as_str()), ("17:30", "00:00"));
        assert!(st.outage_kind.unwrap().starts_with("Екстренні"));
        let today = v.today.unwrap();
        assert_eq!(today.hours.len(), 24);
        assert!(today.hours[19].slots[0].is_now);
        assert_eq!(today.hours[17].slots[1].label, "17:30–18:00, світла немає");
        assert!(v.tomorrow.unwrap().is_forecast);
        assert!(v.group_warning.is_none());
        assert_eq!(v.checked.as_deref(), Some("Перевірено 2 хвилини тому"));

        let (tip, kind) = tray(&data, at(19, 0));
        assert_eq!((tip.as_str(), kind), ("Без світла ще 5:00", Some(SlotStatus::Off)));
    }

    /// Data for docs/screenshots/windows-popover.png (see scripts/screenshots.sh).
    #[test]
    #[ignore = "writes target/windows-preview.json for the screenshot script"]
    fn write_preview() {
        let at = |h: i64, m: i64| DateTime::from_timestamp(1796248800 + h * 3600 + m * 60, 0).unwrap();
        let mut data = AppData::default();
        data.settings = Some(Settings { city: "м. Ірпінь".into(), street: "вул. Садова".into(), house: "1".into(), group: "5.1".into() });
        data.schedule = Some(Schedule::parse(FIXTURE, at(15, 18)).unwrap());
        data.notifications = true;
        let json = serde_json::to_string(&build(&data, true, at(15, 20))).unwrap();
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/target/windows-preview.json"), json).unwrap();
    }
}
