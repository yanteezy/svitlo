//! Ready-to-render view model for the popover (all logic and wording stay in Rust,
//! the web frontend only draws it). Same texts as Sources/Svitlo/PopoverView.swift.

use crate::providers::{self, Step};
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
    /// Shown instead of the status card when there is no current interval.
    pub empty: String,
    pub today: Option<DayView>,
    pub tomorrow: Option<DayView>,
    /// "YASNO", then "Оновлено 04.12.2026 00:00", orange when that is over 72 h old.
    pub source: Option<String>,
    pub updated: Option<String>,
    pub source_stale: bool,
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
    /// Said instead of the grid when the day has no hourly schedule (then `hours` is empty).
    pub message: Option<String>,
    pub hours: Vec<HourView>,
}

/// A region for the address form, with its source's lookup steps.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionView {
    pub id: &'static str,
    pub name: &'static str,
    pub source: &'static str,
    pub city: &'static str,
    pub steps: Vec<StepView>,
    pub groups: Vec<String>,
    /// The source fetches by the picked address ids, so a typed address isn't enough.
    pub needs_ids: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    pub kind: providers::StepKind,
    pub title: &'static str,
    pub min_query: usize,
}

pub fn regions() -> Vec<RegionView> {
    providers::REGIONS
        .iter()
        .map(|r| RegionView {
            id: r.id,
            name: r.name(),
            source: r.source(),
            city: r.city,
            steps: r.provider.steps().iter().map(|s: &Step| StepView { kind: s.kind, title: s.title(), min_query: s.min_query }).collect(),
            groups: r.provider.groups(),
            needs_ids: {
                let typed = Settings {
                    region: r.id.into(), city: "x".into(), street: "x".into(), house: "x".into(), group: "1.1".into(),
                    ids: vec![], district: String::new(),
                };
                !r.provider.accepts(&typed)
            },
        })
        .collect()
}

/// What to say instead of the grid for a day without an hourly schedule.
pub fn day_message(status: Option<DayStatus>) -> &'static str {
    match status {
        Some(DayStatus::Emergency) => tr("Екстрені відключення: графіки не діють.", "Emergency shutdowns: schedules do not apply."),
        Some(DayStatus::NoOutages) => tr("Відключень не заплановано.", "No outages planned."),
        _ => tr("Джерело ще не опублікувало графік на цей день.", "The source hasn't published a schedule for this day yet."),
    }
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
        if !matches!(day.status, DayStatus::Scheduled | DayStatus::NoOutages) {
            return Some(DayView { is_forecast: false, message: Some(day_message(Some(day.status)).into()), hours: vec![] });
        }
        Some(DayView {
            is_forecast: day.is_forecast,
            message: None,
            hours: day
                .slots()
                .chunks(2)
                .enumerate()
                .map(|(h, pair)| HourView {
                    label: format!("{h:02}"),
                    slots: pair
                        .iter()
                        .map(|slot| {
                            // The live outage wins over the planned status for any slot it touches.
                            let status = match &s.outage {
                                Some(o) if o.start < slot.end && o.end > slot.start => SlotStatus::Off,
                                _ => slot.status,
                            };
                            SlotView {
                                status,
                                is_now: slot.start <= now && now < slot.end,
                                label: format!("{}–{}, {}", hm(slot.start), hm(slot.end), status.spoken()),
                            }
                        })
                        .collect(),
                })
                .collect(),
        })
    };

    let group_warning = match (settings, schedule.and_then(|s| s.house_groups.as_ref())) {
        (Some(st), Some(groups)) if !groups.is_empty() && !groups.contains(&st.group) => Some(format!(
            "{}{}",
            tr("Джерело вказує для будинку іншу групу: ", "The source lists another group for this house: "),
            groups.join(", ")
        )),
        _ => None,
    };

    ViewModel {
        settings: data.settings.clone(),
        header: settings.map(|s| {
            let group = format!("{} {}", tr("Група", "Group"), s.group);
            let region = providers::region(&s.region).map(|r| r.name()).unwrap_or_default();
            let place = if s.address_line().is_empty() { region.to_string() } else { s.address_line() };
            format!("{place} · {group}")
        }),
        group_warning,
        status,
        empty: if data.is_refreshing {
            tr("Завантажую графік…", "Loading the schedule…").into()
        } else if let Some(s) = schedule {
            day_message(s.day(0, now).map(|d| d.status)).into()
        } else {
            tr("Натисніть ↻, щоб завантажити графік.", "Press ↻ to load the schedule.").into()
        },
        today: day_view(0),
        tomorrow: day_view(1),
        source: schedule.and(settings).and_then(|st| providers::region(&st.region)).map(|r| r.source().to_string()),
        updated: schedule.and_then(|s| s.updated_at).map(|u| {
            format!(
                "{} {}{}",
                tr("Оновлено", "Updated"),
                u.with_timezone(&chrono_tz::Europe::Kyiv).format("%d.%m.%Y %H:%M"),
                if (now - u).num_hours() >= 72 { tr(" · можливо застарілий", " · may be outdated") } else { "" }
            )
        }),
        source_stale: schedule.and_then(|s| s.updated_at).is_some_and(|u| (now - u).num_hours() >= 72),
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
    use crate::providers::dtek;

    const FIXTURE: &str = include_str!("../../../Tests/Fixtures/dtek-2026-12-03.json");

    fn at(h: i64, m: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1796248800 + h * 3600 + m * 60, 0).unwrap()
    }

    fn settings(region: &str, city: &str, street: &str, house: &str, group: &str) -> Settings {
        Settings {
            region: region.into(), city: city.into(), street: street.into(), house: house.into(), group: group.into(),
            ids: vec![], district: String::new(),
        }
    }

    #[test]
    fn view_at_seven_pm() {
        let mut data = AppData::default();
        data.settings = Some(settings(DEFAULT_REGION, "м. Тестове", "вул. Вигадана", "1А", "5.1"));
        data.schedule = Some(dtek::parse(FIXTURE, "5.1", at(18, 58)).unwrap());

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
        assert_eq!(v.source.as_deref(), Some("ДТЕК Київські регіональні електромережі"));
        assert_eq!(v.updated.as_deref(), Some("Оновлено 03.12.2026 16:32"));
        assert!(!v.source_stale);

        let (tip, kind) = tray(&data, at(19, 0));
        assert_eq!((tip.as_str(), kind), ("Без світла ще 5:00", Some(SlotStatus::Off)));

        // Three days later the source still hasn't changed it.
        let later = build(&data, false, at(19 + 72, 0));
        assert!(later.source_stale && later.updated.unwrap().ends_with("можливо застарілий"));
    }

    #[test]
    fn days_without_a_schedule_say_why() {
        let mut data = AppData::default();
        data.settings = Some(settings("ivano-frankivsk", "", "", "", "1.1"));
        data.schedule = Some(Schedule {
            days: vec![DaySchedule::new(at(0, 0), DayStatus::Emergency), DaySchedule::new(at(24, 0), DayStatus::Unknown)],
            updated_at: None,
            fetched_at: at(10, 0),
            outage: None,
            house_groups: Some(vec!["2.1".into()]),
        });
        let v = build(&data, false, at(10, 0));
        assert_eq!(v.header.as_deref(), Some("Івано-Франківська · Група 1.1"));
        assert!(v.status.is_none());
        assert_eq!(v.empty, "Екстрені відключення: графіки не діють.");
        assert!(v.today.as_ref().unwrap().hours.is_empty());
        assert_eq!(v.tomorrow.unwrap().message.as_deref(), Some("Джерело ще не опублікувало графік на цей день."));
        assert_eq!(v.group_warning.as_deref(), Some("Джерело вказує для будинку іншу групу: 2.1"));
        assert_eq!(v.source.as_deref(), Some("Прикарпаттяобленерго"));
    }

    #[test]
    fn regions_for_the_form() {
        let r = regions();
        assert_eq!(r.len(), 9);
        let iff = r.iter().find(|r| r.id == "ivano-frankivsk").unwrap();
        assert!(iff.steps.is_empty() && iff.groups.len() == 12);
        let kyiv = r.iter().find(|r| r.id == "dtek-kem").unwrap();
        assert_eq!(kyiv.city, "м. Київ");
        assert_eq!(kyiv.steps.iter().map(|s| s.min_query).collect::<Vec<_>>(), vec![3, 1]);
        assert_eq!(r.iter().filter(|r| r.needs_ids).map(|r| r.id).collect::<Vec<_>>(), vec!["ternopil"]);
    }

    /// Data for docs/screenshots/windows-popover.png (see scripts/screenshots.sh).
    #[test]
    #[ignore = "writes target/windows-preview.json for the screenshot script"]
    fn write_preview() {
        let mut data = AppData::default();
        data.settings = Some(settings(DEFAULT_REGION, "м. Ірпінь", "вул. Садова", "1", "5.1"));
        data.schedule = Some(dtek::parse(FIXTURE, "5.1", at(15, 18)).unwrap());
        data.notifications = true;
        let json = serde_json::to_string(&build(&data, true, at(15, 20))).unwrap();
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/target/windows-preview.json"), json).unwrap();
    }
}
