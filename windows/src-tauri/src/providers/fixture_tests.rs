//! Same checks as Tests/SvitloTests/ProviderTests.swift, on the same real answers captured on
//! 2026-12-04 (Tests/Fixtures/*-2026-12-04.json). They hold per-group schedules, no addresses.

use super::tests::Replay;
use super::*;
use crate::schedule::*;
use std::collections::HashMap;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../../../Tests/Fixtures/", $name, "-2026-12-04.json"))
    };
}

const DEC4: i64 = 1796248800 + 86400; // 00:00 Kyiv

fn t(h: i64, m: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(DEC4 + h * 3600 + m * 60, 0).unwrap()
}
fn fetched() -> DateTime<Utc> {
    t(3, 0)
}
fn iv(a: DateTime<Utc>, b: DateTime<Utc>, status: SlotStatus) -> Interval {
    Interval { start: a, end: b, status }
}
use SlotStatus::{Off, On, Possible};

#[test]
fn yasno_kyiv() {
    let s = yasno::parse(fixture!("yasno-kem").as_bytes(), "1.1", fetched()).unwrap();
    assert_eq!(s.days.len(), 2);
    assert!(s.days[0].date == t(0, 0) && s.days[0].status == DayStatus::Scheduled);
    assert_eq!(
        s.days[0].intervals,
        vec![iv(t(0, 0), t(5, 0), On), iv(t(5, 0), t(9, 30), Off), iv(t(9, 30), t(13, 0), On), iv(t(13, 0), t(20, 0), Off), iv(t(20, 0), t(24, 0), On)]
    );
    // "WaitingForSchedule": tomorrow isn't published yet.
    assert!(s.days[1].date == t(24, 0) && s.days[1].status == DayStatus::Unknown && s.days[1].intervals.is_empty());
    assert_eq!(s.updated_at, iso_date("2026-12-03T21:00:01+00:00"));
    assert!(yasno::parse(fixture!("yasno-kem").as_bytes(), "99.9", fetched()).is_err());
}

#[test]
fn yasno_dnipro_and_cek() {
    for (data, count) in [(fixture!("yasno-dnem"), 18), (fixture!("yasno-cek"), 12)] {
        let all: HashMap<String, serde_json::Value> = serde_json::from_str(data).unwrap();
        assert_eq!(all.len(), count);
        for group in all.keys() {
            let s = yasno::parse(data.as_bytes(), group, fetched()).unwrap();
            assert!(s.days[0].date == t(0, 0) && s.days[0].status == DayStatus::Scheduled);
            assert!(s.days[0].intervals.first().unwrap().start == t(0, 0) && s.days[0].intervals.last().unwrap().end == t(24, 0));
        }
    }
}

#[test]
fn yasno_day_statuses() {
    let json = r#"{"7": {"today": {"slots": [], "date": "2026-12-04T00:00:00+02:00", "status": "EmergencyShutdowns"},
                         "tomorrow": {"slots": [], "date": "2026-12-05T00:00:00+02:00", "status": "NoOutages"}}}"#;
    let s = yasno::parse(json.as_bytes(), "7", fetched()).unwrap();
    assert_eq!(s.days.iter().map(|d| d.status).collect::<Vec<_>>(), vec![DayStatus::Emergency, DayStatus::NoOutages]);
    assert!(s.updated_at.is_none());
    assert!(s.now(t(12, 0)).is_none()); // no countdown, no reminders on an emergency day
}

#[test]
fn yasno_lookup_asks_the_right_endpoints() {
    let net = Replay(HashMap::from([
        ("https://app.yasno.ua/api/blackout-service/public/shutdowns/addresses/v2/streets", r#"[{"id": 5, "value": " вул. Вигадана "}]"#),
        ("https://app.yasno.ua/api/blackout-service/public/shutdowns/addresses/v2/group", r#"{"group": 13, "subgroup": 1}"#),
    ]));
    let kyiv = yasno::Yasno { region: 25, dso: 902, has_cities: false };
    assert_eq!(kyiv.options(&net, &[], "Вига").unwrap(), vec![Choice::new("5", "вул. Вигадана")]);
    assert_eq!(kyiv.house_groups(&net, &[Choice::new("5", ""), Choice::new("9", "")]).unwrap(), vec!["13.1"]);
}

#[test]
fn lviv() {
    let html = |data: &str| serde_json::from_str::<serde_json::Value>(data).unwrap()["rawHtml"].as_str().unwrap_or("").to_string();
    let pages = [html(fixture!("loe-today")), html(fixture!("loe-tomorrow"))]; // tomorrow's item is still empty
    let s = lviv::parse(&pages, "3.2", fetched()).unwrap();
    assert_eq!(s.days.len(), 1);
    assert_eq!(s.days[0].date, t(0, 0));
    assert_eq!(s.days[0].intervals, vec![iv(t(0, 0), t(11, 0), On), iv(t(11, 0), t(14, 30), Off), iv(t(14, 30), t(24, 0), On)]);
    assert_eq!(s.updated_at, kyiv_datetime("20:50 03.12.2026", "%H:%M %d.%m.%Y"));
    assert!(lviv::parse(&pages, "9.9", fetched()).is_err());

    let more = "<p>Графік погодинних відключень на 4.12.2026</p><p>Група 4.2. Електроенергії немає з 10:00 до 12:00, з 21:00 до 22:30.</p><p>Група 1.2. Електроенергія є.</p>";
    let s = lviv::parse(&[more.into()], "4.2", fetched()).unwrap();
    assert_eq!(s.days[0].intervals.iter().filter(|i| i.status == Off).count(), 2);
    assert_eq!(lviv::parse(&[more.into()], "1.2", fetched()).unwrap().days[0].status, DayStatus::NoOutages);
}

#[test]
fn lviv_building_groups() {
    let rows = [("1", "3.2"), ("1", "3.2"), ("1", "4.1"), ("2А", "Не входить"), ("2А", "1.1")].map(|(a, b)| (a.to_string(), b.to_string()));
    let mut choices = lviv::buildings(rows);
    choices.sort_by(|a, b| a.label.cmp(&b.label));
    assert_eq!(choices.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), vec!["1", "2А"]);
    assert_eq!(choices[0].groups, vec!["3.2", "4.1"]); // most accounts first
    assert_eq!(choices[1].groups, vec!["1.1"]);
}

#[test]
fn mykolaiv() {
    let (q, sr, a) = (fixture!("mk-queues").as_bytes(), fixture!("mk-series").as_bytes(), fixture!("mk-active").as_bytes());
    let s = mykolaiv::parse(q, sr, a, "2.1", fetched()).unwrap();
    assert!(s.days.len() == 1 && s.days[0].date == t(0, 0));
    assert_eq!(
        s.days[0].intervals,
        vec![
            iv(t(0, 0), t(5, 30), On), iv(t(5, 30), t(6, 0), Possible), iv(t(6, 0), t(8, 30), Off), iv(t(8, 30), t(9, 0), Possible),
            iv(t(9, 0), t(16, 0), On), iv(t(16, 0), t(16, 30), Possible), iv(t(16, 30), t(19, 0), Off), iv(t(19, 0), t(19, 30), Possible),
            iv(t(19, 30), t(23, 0), On), iv(t(23, 0), t(23, 30), Possible), iv(t(23, 30), t(24, 0), Off),
        ]
    );
    assert_eq!(s.updated_at, iso_date("2026-12-03T21:44:11Z"));
    assert!(mykolaiv::parse(q, sr, a, "9.9", fetched()).is_err());
}

#[test]
fn ternopil() {
    let s = ternopil::parse(fixture!("toe").as_bytes(), "3.2", fetched()).unwrap();
    assert!(s.days.len() == 1 && s.days[0].date == t(0, 0));
    assert_eq!(
        s.days[0].intervals,
        vec![iv(t(0, 0), t(17, 30), On), iv(t(17, 30), t(18, 0), Possible), iv(t(18, 0), t(21, 0), Off), iv(t(21, 0), t(21, 30), Possible), iv(t(21, 30), t(24, 0), On)]
    );
    assert_eq!(s.updated_at, iso_date("2026-12-03T21:49:52Z"));
    let empty = ternopil::parse(br#"{"hydra:member": []}"#, "3.2", fetched()).unwrap();
    assert_eq!(empty.days.iter().map(|d| d.status).collect::<Vec<_>>(), vec![DayStatus::Unknown]);
}

#[test]
fn ivano_frankivsk() {
    let s = ivano_frankivsk::parse(fixture!("if-1.1").as_bytes(), "1.1", fetched()).unwrap();
    assert!(s.days.len() == 1 && s.days[0].date == t(0, 0));
    assert_eq!(s.days[0].intervals, vec![iv(t(0, 0), t(18, 30), On), iv(t(18, 30), t(21, 0), Off), iv(t(21, 0), t(24, 0), On)]);
    assert_eq!(s.updated_at, kyiv_datetime("03.12.2026 21:09", "%d.%m.%Y %H:%M"));
    let other = ivano_frankivsk::parse(fixture!("if-1.1").as_bytes(), "6.2", fetched()).unwrap();
    assert_eq!(other.days[0].status, DayStatus::Unknown);
}
