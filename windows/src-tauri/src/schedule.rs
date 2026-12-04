//! Schedule model and the time logic. A line-by-line port of Sources/Svitlo/PowerSlot.swift,
//! Settings.swift and NotificationManager.swift (macOS); the tests at the bottom mirror
//! Tests/SvitloTests/ParserTests.swift on the same fixture. Parsers live in providers/.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Europe::Kyiv;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

// MARK: - UI language (same switch as Sources/Svitlo/Language.swift)

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// The string for the current UI language.
pub fn tr<'a>(uk: &'a str, en: &'a str) -> &'a str {
    if is_english() { en } else { uk }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlotStatus {
    On,
    Off,
    Possible,
}

impl SlotStatus {
    /// The more severe status wins where two overlap.
    fn severity(self) -> u8 {
        match self {
            SlotStatus::On => 0,
            SlotStatus::Possible => 1,
            SlotStatus::Off => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DayStatus {
    Scheduled, // hourly schedule applies (intervals below)
    NoOutages, // power all day
    Emergency, // emergency shutdowns: schedules do not apply
    Unknown,   // nothing published, or not recognised
}

/// A stretch of one status with exact bounds: countdowns and reminders use these.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Interval {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub status: SlotStatus,
}

/// One 30-minute cell of the grid (drawing only).
#[derive(Clone, Debug, PartialEq)]
pub struct PowerSlot {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub status: SlotStatus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DaySchedule {
    pub date: DateTime<Utc>,      // 00:00 in Kyiv
    pub status: DayStatus,
    pub intervals: Vec<Interval>, // cover the whole day for Scheduled / NoOutages, empty otherwise
    pub is_forecast: bool,        // a weekly plan, not the published schedule yet
}

impl DaySchedule {
    pub fn new(date: DateTime<Utc>, status: DayStatus) -> DaySchedule {
        DaySchedule { date, status, intervals: vec![], is_forecast: false }
    }

    /// A day from the stretches without power (Off / Possible); the rest of the day has power.
    /// Overlaps keep the more severe status.
    pub fn with_outages(date: DateTime<Utc>, outages: &[Interval], is_forecast: bool) -> DaySchedule {
        let end = at(date, 1440);
        let clipped: Vec<Interval> = outages
            .iter()
            .filter_map(|o| {
                let (s, e) = (o.start.max(date), o.end.min(end));
                (s < e).then_some(Interval { start: s, end: e, status: o.status })
            })
            .collect();
        let mut cuts: Vec<DateTime<Utc>> = [date, end].into_iter().chain(clipped.iter().flat_map(|i| [i.start, i.end])).collect();
        cuts.sort();
        cuts.dedup();
        let pieces = cuts
            .windows(2)
            .map(|w| {
                let status = clipped
                    .iter()
                    .filter(|i| i.start <= w[0] && w[1] <= i.end)
                    .map(|i| i.status)
                    .max_by_key(|s| s.severity())
                    .unwrap_or(SlotStatus::On);
                Interval { start: w[0], end: w[1], status }
            })
            .collect();
        DaySchedule {
            date,
            status: if clipped.is_empty() { DayStatus::NoOutages } else { DayStatus::Scheduled },
            intervals: merge(pieces),
            is_forecast,
        }
    }

    /// 48 half-hour cells, each with the most severe status that touches it.
    pub fn slots(&self) -> Vec<PowerSlot> {
        let day = kyiv_date(self.date);
        (0..48u32)
            .map(|i| {
                let start = kyiv_at(day, i / 2, i % 2 * 30);
                let end = start + Duration::minutes(30);
                let status = self
                    .intervals
                    .iter()
                    .filter(|iv| iv.start < end && iv.end > start)
                    .map(|iv| iv.status)
                    .max_by_key(|s| s.severity())
                    .unwrap_or(SlotStatus::On);
                PowerSlot { start, end, status }
            })
            .collect()
    }
}

/// Live outage for the house from the source's address lookup (often an emergency one).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outage {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub days: Vec<DaySchedule>,
    pub updated_at: Option<DateTime<Utc>>, // when the source last changed the schedule
    pub fetched_at: DateTime<Utc>,
    #[serde(default)]
    pub outage: Option<Outage>,
    #[serde(default)]
    pub house_groups: Option<Vec<String>>, // groups the source lists for the address
}

/// Wall-clock time in Kyiv; the earlier instant on ambiguous (DST) hours, the next hour in a gap.
pub fn kyiv_at(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Utc> {
    let naive = date.and_hms_opt(hour, minute, 0).expect("valid time");
    Kyiv.from_local_datetime(&naive)
        .earliest()
        .unwrap_or_else(|| Kyiv.from_local_datetime(&(naive + Duration::hours(1))).earliest().expect("valid"))
        .with_timezone(&Utc)
}

pub fn kyiv_date(t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&Kyiv).date_naive()
}

/// Kyiv midnight of the day containing `t`.
pub fn start_of_day(t: DateTime<Utc>) -> DateTime<Utc> {
    kyiv_at(kyiv_date(t), 0, 0)
}

/// Kyiv wall-clock `minutes` after the start of `day` (1440 is the next midnight).
pub fn at(day: DateTime<Utc>, minutes: i64) -> DateTime<Utc> {
    let d = kyiv_date(day);
    if minutes >= 1440 {
        return kyiv_at(d + Duration::days(1), 0, 0);
    }
    let m = minutes.max(0) as u32;
    kyiv_at(d, m / 60, m % 60)
}

/// Minutes from midnight in "07:45" or "7:45:00"; "24:00" is 1440.
pub fn minutes(text: &str) -> Option<i64> {
    let mut parts = text.trim().split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    ((0..=24).contains(&h) && (0..60).contains(&m) && h * 60 + m <= 1440).then_some(h * 60 + m)
}

/// Kyiv-time interval of `day` between two minute marks; an end before the start runs past midnight.
pub fn interval(day: DateTime<Utc>, from: i64, to: i64, status: SlotStatus) -> Interval {
    let end = if to > from { to } else { to + 1440 };
    let finish = if end > 1440 { at(at(day, 1440), end - 1440) } else { at(day, end) };
    Interval { start: at(day, from), end: finish, status }
}

/// A Kyiv-time date in the given chrono format, e.g. "%H:%M %d.%m.%Y" or "%d.%m.%Y".
pub fn kyiv_datetime(text: &str, format: &str) -> Option<DateTime<Utc>> {
    let text = text.trim();
    let naive = NaiveDateTime::parse_from_str(text, format)
        .ok()
        .or_else(|| NaiveDate::parse_from_str(text, format).ok().and_then(|d| d.and_hms_opt(0, 0, 0)))?;
    Some(Kyiv.from_local_datetime(&naive).earliest()?.with_timezone(&Utc))
}

/// ISO 8601 with or without fractional seconds ("2026-12-03T21:00:01+00:00", "…00.000000Z").
pub fn iso_date(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text.trim()).ok().map(|d| d.with_timezone(&Utc))
}

impl Schedule {
    /// Intervals of all days merged, with the live outage laid over them. Days without a schedule leave gaps.
    pub fn timeline(&self) -> Vec<Interval> {
        let mut base = merge(self.days.iter().flat_map(|d| d.intervals.iter().copied()).collect());
        if let Some(o) = &self.outage {
            base = base
                .into_iter()
                .flat_map(|i| {
                    if i.end <= o.start || i.start >= o.end {
                        return vec![i];
                    }
                    let mut parts = vec![];
                    if i.start < o.start {
                        parts.push(Interval { start: i.start, end: o.start, status: i.status });
                    }
                    if i.end > o.end {
                        parts.push(Interval { start: o.end, end: i.end, status: i.status });
                    }
                    parts
                })
                .collect();
            base.push(Interval { start: o.start, end: o.end, status: SlotStatus::Off });
            base.sort_by_key(|i| i.start);
            base = merge(base);
        }
        base
    }

    /// Current interval and the one right after it (None when the schedule does not cover `date`).
    pub fn now(&self, date: DateTime<Utc>) -> Option<(Interval, Option<Interval>)> {
        let t = self.timeline();
        let idx = t.iter().position(|i| i.start <= date && date < i.end)?;
        Some((t[idx], t.get(idx + 1).copied().filter(|n| n.start == t[idx].end)))
    }

    /// The day `offset` days after the one containing `date` (0 = today, 1 = tomorrow), if fetched.
    /// Picked by date, so after midnight a cached "tomorrow" becomes "today".
    pub fn day(&self, offset: i64, from: DateTime<Utc>) -> Option<&DaySchedule> {
        let target = kyiv_date(from) + Duration::days(offset);
        self.days.iter().find(|d| kyiv_date(d.date) == target)
    }
}

pub fn merge(intervals: Vec<Interval>) -> Vec<Interval> {
    let mut acc: Vec<Interval> = vec![];
    for i in intervals {
        match acc.last_mut() {
            Some(last) if last.status == i.status && last.end == i.start => last.end = i.end,
            _ => acc.push(i),
        }
    }
    acc
}

// MARK: - Settings

pub const DEFAULT_REGION: &str = "dtek-krem";

fn default_region() -> String {
    DEFAULT_REGION.into()
}

/// The user's region, address and outage group. Nothing is hard-coded: the app asks on first launch.
/// Settings saved by 1.0 have no `region` or `ids`: they were all DTEK Kyiv Regional Grids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_region")]
    pub region: String, // provider id, e.g. "dtek-krem" (see providers::REGIONS)
    pub city: String,   // as the source spells it; may be empty
    pub street: String, // may be empty when the source has no address lookup
    pub house: String,
    pub group: String, // the source's own form: "5.1", "60.1", "7"
    #[serde(default)]
    pub ids: Vec<String>, // source ids of the picked address steps, when the provider needs them
    #[serde(default)]
    pub district: String, // first lookup step of some sources (Mykolaiv); not shown in the address
}

impl Settings {
    /// Any non-empty short label; each source has its own scheme.
    pub fn is_valid_group(text: &str) -> bool {
        let t = text.trim();
        !t.is_empty() && t.chars().count() <= 12
    }

    pub fn is_complete(&self) -> bool {
        Self::is_valid_group(&self.group) && crate::providers::provider(&self.region).is_some_and(|p| p.accepts(self))
    }

    pub fn trimmed(&self) -> Settings {
        Settings {
            region: self.region.trim().into(),
            city: self.city.trim().into(),
            street: self.street.trim().into(),
            house: self.house.trim().into(),
            group: self.group.trim().into(),
            ids: self.ids.clone(),
            district: self.district.trim().into(),
        }
    }

    fn place(&self) -> String {
        [&self.street, &self.house].iter().filter(|s| !s.is_empty()).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
    }

    pub fn address_line(&self) -> String {
        [self.city.clone(), self.place()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }

    pub fn short_address(&self) -> String {
        let place = self.place();
        if place.is_empty() { self.city.clone() } else { place }
    }
}

// MARK: - Reminders and change detection

pub const LEAD_MINUTES: [i64; 2] = [15, 5];

#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    pub fire: DateTime<Utc>,
    pub outage_start: DateTime<Utc>,
    pub lead: i64,
}

impl Reminder {
    pub fn id(&self) -> String {
        format!("off-{}-{}", self.outage_start.timestamp(), self.lead)
    }

    pub fn title(&self) -> String {
        if is_english() { format!("Power goes off in {} min", self.lead) } else { format!("Світло вимкнуть через {} хв", self.lead) }
    }

    pub fn body(&self, settings: &Settings) -> String {
        format!("{} {} · {} · {} {}", tr("О", "At"), hm(self.outage_start), settings.short_address(), tr("група", "group"), settings.group)
    }
}

/// Reminder times before each upcoming switch to `Off` in the next 24 h.
/// Forecast days are skipped: they are a weekly guess, not a plan.
pub fn reminders(schedule: &Schedule, now: DateTime<Utc>) -> Vec<Reminder> {
    let horizon = now + Duration::hours(24);
    let forecast_days: Vec<NaiveDate> =
        schedule.days.iter().filter(|d| d.is_forecast).map(|d| kyiv_date(d.date)).collect();
    schedule
        .timeline()
        .into_iter()
        .filter(|i| {
            i.status == SlotStatus::Off
                && i.start > now
                && i.start <= horizon
                && !forecast_days.contains(&kyiv_date(i.start))
        })
        .flat_map(|i| {
            LEAD_MINUTES.iter().filter_map(move |&lead| {
                let fire = i.start - Duration::minutes(lead);
                (fire > now).then_some(Reminder { fire, outage_start: i.start, lead })
            })
        })
        .collect()
}

/// Days whose actual (non-forecast) schedule differs from the previous fetch,
/// including a day that turned from a forecast into the published schedule.
pub fn changed_days(old: &Schedule, new: &Schedule) -> Vec<DateTime<Utc>> {
    new.days
        .iter()
        .filter(|day| {
            !day.is_forecast
                && old
                    .days
                    .iter()
                    .find(|b| b.date == day.date)
                    .is_some_and(|before| before.is_forecast || before.status != day.status || before.intervals != day.intervals)
        })
        .map(|d| d.date)
        .collect()
}

pub fn changed_title(settings: &Settings) -> String {
    format!("{} {} {}", tr("Графік для групи", "Schedule for group"), settings.group, tr("змінено", "changed"))
}

pub fn changed_body(days: &[DateTime<Utc>], now: DateTime<Utc>) -> String {
    let names: Vec<&str> =
        days.iter().map(|d| if kyiv_date(*d) == kyiv_date(now) { tr("сьогодні", "today") } else { tr("завтра", "tomorrow") }).collect();
    if is_english() {
        format!("Updated schedule for {}. Open ⚡ to see it.", names.join(" and "))
    } else {
        format!("Оновлено графік на {}. Відкрийте ⚡, щоб переглянути.", names.join(" і "))
    }
}

// MARK: - Formatting (same strings as the macOS app)

/// "2г 15хв", "45хв", "3г". Rounds up so the label never shows "0хв" while time remains.
pub fn countdown_text(seconds: i64) -> String {
    let minutes = ((seconds as f64) / 60.0).ceil().max(0.0) as i64;
    let (h, m) = (minutes / 60, minutes % 60);
    let (hu, mu) = (tr("г", "h"), tr("хв", "m"));
    match (h, m) {
        (0, m) => format!("{m}{mu}"),
        (h, 0) => format!("{h}{hu}"),
        (h, m) => format!("{h}{hu} {m}{mu}"),
    }
}

/// "2:15" for the tray tooltip.
pub fn clock_text(seconds: i64) -> String {
    let minutes = ((seconds as f64) / 60.0).ceil().max(0.0) as i64;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

pub fn hm(t: DateTime<Utc>) -> String {
    t.with_timezone(&Kyiv).format("%H:%M").to_string()
}

/// "щойно", "1 хвилину тому", "3 години тому" … ("just now", "3 hours ago" in English).
pub fn relative_text(seconds: i64) -> String {
    if is_english() {
        let (n, unit) = match seconds.max(0) {
            s if s < 60 => return "just now".into(),
            s if s < 3600 => (s / 60, "minute"),
            s if s < 86400 => (s / 3600, "hour"),
            s => (s / 86400, "day"),
        };
        return format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    }
    fn plural(n: i64, one: &str, few: &str, many: &str) -> String {
        let word = match (n % 10, n % 100) {
            (1, r) if r != 11 => one,
            (2..=4, r) if !(12..=14).contains(&r) => few,
            _ => many,
        };
        format!("{n} {word} тому")
    }
    match seconds.max(0) {
        s if s < 60 => "щойно".into(),
        s if s < 3600 => plural(s / 60, "хвилину", "хвилини", "хвилин"),
        s if s < 86400 => plural(s / 3600, "годину", "години", "годин"),
        s => plural(s / 86400, "день", "дні", "днів"),
    }
}

impl SlotStatus {
    pub fn title(self) -> &'static str {
        match self {
            SlotStatus::On => tr("Зараз зі світлом", "Power is on"),
            SlotStatus::Off => tr("Зараз без світла", "Power is off"),
            SlotStatus::Possible => tr("Можливе відключення", "Possible outage"),
        }
    }

    pub fn spoken(self) -> &'static str {
        match self {
            SlotStatus::On => tr("світло є", "power on"),
            SlotStatus::Off => tr("світла немає", "power off"),
            SlotStatus::Possible => tr("можливе відключення", "possible outage"),
        }
    }
}

/// Text under the status title, e.g. "Вимкнуть о 18:00 · через 2г 15хв".
pub fn next_text(next: Option<SlotStatus>, end: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let left = countdown_text((end - now).num_seconds());
    if is_english() {
        return match next {
            Some(SlotStatus::Off) => format!("Off at {} · in {left}", hm(end)),
            Some(SlotStatus::On) => format!("On at {} · in {left}", hm(end)),
            Some(SlotStatus::Possible) => format!("Possible outage from {} · in {left}", hm(end)),
            None => format!("No data after {} yet", hm(end)),
        };
    }
    match next {
        Some(SlotStatus::Off) => format!("Вимкнуть о {} · через {left}", hm(end)),
        Some(SlotStatus::On) => format!("Увімкнуть о {} · через {left}", hm(end)),
        Some(SlotStatus::Possible) => format!("Можливе відключення з {} · через {left}", hm(end)),
        None => format!("Даних після {} ще немає", hm(end)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::dtek;

    // Real payload captured from dtek-krem.com.ua on 2026-12-03 (Thursday); shared with the macOS tests.
    const FIXTURE: &str = include_str!("../../../Tests/Fixtures/dtek-2026-12-03.json");
    const TODAY: i64 = 1796248800;

    fn at(h: i64, m: i64, day: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(TODAY + day * 86400 + h * 3600 + m * 60, 0).unwrap()
    }

    fn parsed() -> Schedule {
        dtek::parse(FIXTURE, "5.1", Utc::now()).unwrap()
    }

    pub fn sample() -> Settings {
        Settings {
            region: DEFAULT_REGION.into(),
            city: "м. Тестове".into(),
            street: "вул. Вигадана".into(),
            house: "1А".into(),
            group: "3.2".into(),
            ids: vec![],
            district: String::new(),
        }
    }

    #[test]
    fn parses_today_fact_and_tomorrow_forecast() {
        let s = parsed();
        assert_eq!(s.days.len(), 2);
        assert!(s.days[0].date == at(0, 0, 0) && !s.days[0].is_forecast);
        assert!(s.days[1].date == at(0, 0, 1) && s.days[1].is_forecast);
        assert_eq!(s.days[0].status, DayStatus::Scheduled);
        assert!(s.days.iter().all(|d| d.slots().len() == 48));
        assert_eq!(s.updated_at, kyiv_datetime("03.12.2026 16:32", "%d.%m.%Y %H:%M"));
        assert_eq!(s.house_groups, Some(vec!["5.1".to_string()]));

        let slots = s.days[0].slots();
        assert!(slots[0].start == at(0, 0, 0) && slots[0].status == SlotStatus::Off);
        assert!(slots[2].start == at(1, 0, 0) && slots[2].status == SlotStatus::On);
        assert!(slots[34].status == SlotStatus::On && slots[35].status == SlotStatus::Off);
        assert_eq!(slots[35].start, at(17, 30, 0));
    }

    #[test]
    fn parses_live_outage() {
        let o = parsed().outage.unwrap();
        assert!(o.start == at(17, 43, 0) && o.end == at(21, 43, 0));
    }

    #[test]
    fn current_and_next_interval() {
        let s = parsed();
        let (cur, next) = s.now(at(16, 0, 0)).unwrap();
        assert!(cur.status == SlotStatus::On && cur.start == at(14, 0, 0));
        let next = next.unwrap();
        assert!(next.start == at(17, 30, 0) && next.status == SlotStatus::Off);

        let (evening, _) = s.now(at(19, 0, 0)).unwrap();
        assert!(evening.status == SlotStatus::Off && evening.start == at(17, 30, 0));
        assert!(s.now(at(0, 0, 3)).is_none());
    }

    #[test]
    fn outage_splits_an_on_interval() {
        let s = Schedule {
            days: vec![DaySchedule::with_outages(at(0, 0, 0), &[], false)],
            updated_at: None,
            fetched_at: at(0, 0, 0),
            outage: Some(Outage { start: at(10, 15, 0), end: at(11, 0, 0), kind: String::new() }),
            house_groups: None,
        };
        assert_eq!(
            s.timeline(),
            vec![
                Interval { start: at(0, 0, 0), end: at(10, 15, 0), status: SlotStatus::On },
                Interval { start: at(10, 15, 0), end: at(11, 0, 0), status: SlotStatus::Off },
                Interval { start: at(11, 0, 0), end: at(24, 0, 0), status: SlotStatus::On },
            ]
        );
    }

    #[test]
    fn outages_become_intervals() {
        let iv = |a, b, status| Interval { start: a, end: b, status };
        let day = DaySchedule::with_outages(
            at(0, 0, 0),
            &[
                iv(at(10, 0, 0), at(12, 0, 0), SlotStatus::Possible),
                iv(at(11, 0, 0), at(11, 15, 0), SlotStatus::Off), // overlap: the worse status wins
                iv(at(23, 0, 0), at(1, 0, 1), SlotStatus::Off),  // runs past midnight: clipped
            ],
            false,
        );
        assert_eq!(day.status, DayStatus::Scheduled);
        assert_eq!(
            day.intervals,
            vec![
                iv(at(0, 0, 0), at(10, 0, 0), SlotStatus::On),
                iv(at(10, 0, 0), at(11, 0, 0), SlotStatus::Possible),
                iv(at(11, 0, 0), at(11, 15, 0), SlotStatus::Off),
                iv(at(11, 15, 0), at(12, 0, 0), SlotStatus::Possible),
                iv(at(12, 0, 0), at(23, 0, 0), SlotStatus::On),
                iv(at(23, 0, 0), at(24, 0, 0), SlotStatus::Off),
            ]
        );
        let slots = day.slots();
        assert!(slots[22].status == SlotStatus::Off && slots[23].status == SlotStatus::Possible);
        assert_eq!(DaySchedule::with_outages(at(0, 0, 0), &[], false).status, DayStatus::NoOutages);
        assert_eq!(interval(at(0, 0, 0), 22 * 60, 60, SlotStatus::Off).end, at(1, 0, 1));
        assert_eq!((minutes("7:45:00"), minutes("24:00"), minutes("25:00")), (Some(465), Some(1440), None));
    }

    #[test]
    fn countdown_formatting() {
        assert_eq!(countdown_text(45 * 60), "45хв");
        assert_eq!(countdown_text(2 * 3600 + 15 * 60), "2г 15хв");
        assert_eq!(countdown_text(3 * 3600), "3г");
        assert_eq!(countdown_text(20), "1хв");
        assert_eq!(countdown_text(-5), "0хв");
        assert_eq!(hm(at(17, 43, 0)), "17:43");
        assert_eq!(clock_text(2 * 3600 + 15 * 60), "2:15");
        assert_eq!(clock_text(40 * 60), "0:40");
    }

    #[test]
    fn reminders_before_next_outage() {
        let s = parsed();
        let r = reminders(&s, at(16, 0, 0));
        assert_eq!(r.iter().map(|r| r.fire).collect::<Vec<_>>(), vec![at(17, 15, 0), at(17, 25, 0)]);
        assert!(r.iter().all(|r| r.outage_start == at(17, 30, 0)));
        assert_eq!(reminders(&s, at(17, 20, 0)).iter().map(|r| r.lead).collect::<Vec<_>>(), vec![5]);
        assert!(reminders(&s, at(19, 0, 0)).is_empty());
        assert_eq!(r[0].body(&sample()), "О 17:30 · вул. Вигадана, 1А · група 3.2");
    }

    #[test]
    fn detects_schedule_changes() {
        let old = parsed();
        assert!(changed_days(&old, &old).is_empty());

        let mut edited = old.clone();
        let mut outages: Vec<Interval> = edited.days[0].intervals.iter().copied().filter(|i| i.status != SlotStatus::On).collect();
        outages.push(Interval { start: at(5, 0, 0), end: at(5, 30, 0), status: SlotStatus::Off });
        edited.days[0] = DaySchedule::with_outages(at(0, 0, 0), &outages, false);
        assert_eq!(changed_days(&old, &edited), vec![at(0, 0, 0)]);

        let mut published = old.clone();
        published.days[1].is_forecast = false;
        assert_eq!(changed_days(&old, &published), vec![at(0, 0, 1)]);
        assert_eq!(changed_title(&sample()), "Графік для групи 3.2 змінено");
    }

    #[test]
    fn midnight_rollover() {
        let s = parsed();
        assert_eq!(s.day(0, at(23, 59, 0)).unwrap().date, at(0, 0, 0));
        assert_eq!(s.day(1, at(23, 59, 0)).unwrap().date, at(0, 0, 1));
        assert_eq!(s.day(0, at(0, 1, 1)).unwrap().date, at(0, 0, 1));
        assert!(s.day(1, at(0, 1, 1)).is_none());
        let (late, _) = s.now(at(23, 59, 0)).unwrap();
        assert!(late.status == SlotStatus::Off && late.end == at(0, 0, 1));
        assert_eq!(s.now(at(0, 1, 1)).unwrap().0.start, at(0, 0, 1));
    }

    #[test]
    fn group_format() {
        assert!(Settings::is_valid_group("5.1") && Settings::is_valid_group("60.1") && Settings::is_valid_group("7"));
        assert!(!Settings::is_valid_group("") && !Settings::is_valid_group("   ") && !Settings::is_valid_group(&"1".repeat(13)));
        assert!(sample().is_complete());
        assert!(!Settings { street: " ".into(), house: " ".into(), ..sample() }.is_complete());
        assert!(!Settings { region: "nowhere".into(), ..sample() }.is_complete());
        let no_lookup = Settings { region: "ivano-frankivsk".into(), city: "".into(), street: "".into(), house: "".into(), ..sample() };
        assert!(no_lookup.is_complete());
        assert!(!Settings { region: "ternopil".into(), ..sample() }.is_complete()); // needs city and street ids
        assert_eq!(sample().address_line(), "м. Тестове · вул. Вигадана, 1А");
        assert_eq!(no_lookup.address_line(), "");
    }

    #[test]
    fn migrates_settings_without_region() {
        let old = r#"{"city":"м. Тестове","street":"вул. Вигадана","house":"1А","group":"3.2"}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(s, sample());
    }

    #[test]
    fn relative_time_in_ukrainian() {
        assert_eq!(relative_text(10), "щойно");
        assert_eq!(relative_text(60), "1 хвилину тому");
        assert_eq!(relative_text(3 * 60), "3 хвилини тому");
        assert_eq!(relative_text(11 * 60), "11 хвилин тому");
        assert_eq!(relative_text(21 * 3600), "21 годину тому");
    }

    #[test]
    fn next_text_matches_macos() {
        assert_eq!(next_text(Some(SlotStatus::Off), at(17, 30, 0), at(16, 0, 0)), "Вимкнуть о 17:30 · через 1г 30хв");
        assert_eq!(next_text(None, at(0, 0, 1), at(23, 0, 0)), "Даних після 00:00 ще немає");
    }
}
