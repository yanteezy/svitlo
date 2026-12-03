//! Schedule model, DTEK parser and the time logic. A line-by-line port of
//! Sources/Svitlo/PowerSlot.swift, Settings.swift and NotificationManager.swift (macOS);
//! the tests at the bottom mirror Tests/SvitloTests/ParserTests.swift on the same fixture.

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Europe::Kyiv;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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

/// One 30-minute slot of the schedule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PowerSlot {
    pub start: DateTime<Utc>,
    pub status: SlotStatus,
}

impl PowerSlot {
    pub fn end(&self) -> DateTime<Utc> {
        self.start + Duration::minutes(30)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DaySchedule {
    pub date: DateTime<Utc>, // 00:00 in Kyiv
    pub slots: Vec<PowerSlot>, // 48 slots
    pub is_forecast: bool,   // weekly preset, DTEK has not published the actual schedule yet
}

/// Live outage for the house from the site's address lookup (often an emergency one).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outage {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub kind: String,
}

/// A continuous stretch of one status, used for "now" and countdowns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub status: SlotStatus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub days: Vec<DaySchedule>,
    pub site_update: String, // DTEK's own "updated at", e.g. "03.12.2026 16:32"
    pub fetched_at: DateTime<Utc>,
    pub outage: Option<Outage>,
    pub house_groups: Option<Vec<String>>, // should contain Settings::site_group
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

/// Wall-clock time in Kyiv; the earlier instant on ambiguous (DST) hours, the next hour in a gap.
fn kyiv_at(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Utc> {
    let naive = date.and_hms_opt(hour, minute, 0).expect("valid time");
    Kyiv.from_local_datetime(&naive)
        .earliest()
        .unwrap_or_else(|| Kyiv.from_local_datetime(&(naive + Duration::hours(1))).earliest().expect("valid"))
        .with_timezone(&Utc)
}

fn kyiv_date(t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&Kyiv).date_naive()
}

/// "17:43 03.12.2026" in Kyiv time.
pub fn parse_site_date(text: &str) -> Option<DateTime<Utc>> {
    let naive = NaiveDateTime::parse_from_str(text, "%H:%M %d.%m.%Y").ok()?;
    Some(Kyiv.from_local_datetime(&naive).earliest()?.with_timezone(&Utc))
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

impl Schedule {
    /// Parses the JSON produced by the scraper's extract JS.
    pub fn parse(json: &str, fetched_at: DateTime<Utc>) -> Result<Schedule, String> {
        let raw: Raw = serde_json::from_str(json).map_err(|e| format!("bad JSON: {e}"))?;
        let today_utc = DateTime::from_timestamp(raw.today, 0).ok_or("bad today")?;
        let today = kyiv_date(today_utc);

        let day = |date: NaiveDate, hours: &HashMap<String, String>, forecast: bool| DaySchedule {
            date: kyiv_at(date, 0, 0),
            slots: (0..24u32)
                .flat_map(|h| {
                    let (first, second) = halves(hours.get(&(h + 1).to_string()).map(String::as_str).unwrap_or(""));
                    [
                        PowerSlot { start: kyiv_at(date, h, 0), status: first },
                        PowerSlot { start: kyiv_at(date, h, 30), status: second },
                    ]
                })
                .collect(),
            is_forecast: forecast,
        };

        let day_from_fact_or_preset = |date: NaiveDate| -> Option<DaySchedule> {
            let key = kyiv_at(date, 0, 0).timestamp().to_string();
            if let Some(Some(hours)) = raw.fact.get(&key) {
                return Some(day(date, hours, false));
            }
            // Preset keys: 1 = Monday … 7 = Sunday.
            let weekday = date.weekday().number_from_monday().to_string();
            raw.preset.as_ref()?.get(&weekday).map(|hours| day(date, hours, true))
        };

        let days: Vec<DaySchedule> = [Some(today), today.succ_opt()]
            .into_iter()
            .flatten()
            .filter_map(day_from_fact_or_preset)
            .collect();
        if days.is_empty() {
            return Err("no days in the schedule".into());
        }

        let outage = raw.house.as_ref().and_then(|h| {
            let start = parse_site_date(h.start_date.as_deref()?)?;
            let end = parse_site_date(h.end_date.as_deref()?)?;
            (start < end).then(|| Outage { start, end, kind: h.sub_type.clone().unwrap_or_default() })
        });

        Ok(Schedule {
            days,
            site_update: raw.update,
            fetched_at,
            outage,
            house_groups: raw.house.and_then(|h| h.sub_type_reason),
        })
    }

    /// Slots merged into continuous intervals, with the live outage laid over them.
    pub fn timeline(&self) -> Vec<Interval> {
        let slots = self.days.iter().flat_map(|d| &d.slots);
        let mut base = merge(slots.map(|s| Interval { start: s.start, end: s.end(), status: s.status }).collect());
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

    /// Current interval and the one after it (None when the schedule does not cover `date`).
    pub fn now(&self, date: DateTime<Utc>) -> Option<(Interval, Option<Interval>)> {
        let t = self.timeline();
        let idx = t.iter().position(|i| i.start <= date && date < i.end)?;
        Some((t[idx], t.get(idx + 1).copied()))
    }

    /// The day `offset` days after the one containing `date` (0 = today, 1 = tomorrow), if fetched.
    /// Picked by date, so after midnight a cached "tomorrow" becomes "today".
    pub fn day(&self, offset: i64, from: DateTime<Utc>) -> Option<&DaySchedule> {
        let target = kyiv_date(from) + Duration::days(offset);
        self.days.iter().find(|d| kyiv_date(d.date) == target)
    }
}

fn merge(intervals: Vec<Interval>) -> Vec<Interval> {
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

/// The user's address and outage group. Nothing is hard-coded: the app asks on first launch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub city: String,   // as DTEK spells it, e.g. "м. Бровари"
    pub street: String, // e.g. "вул. Київська"
    pub house: String,
    pub group: String, // UI form, e.g. "5.1"
}

impl Settings {
    /// DTEK's key for the group, e.g. "5.1" → "GPV5.1".
    pub fn site_group(&self) -> String {
        format!("GPV{}", self.group)
    }

    /// "GPV5.1" → "5.1".
    pub fn group_from_site(key: &str) -> String {
        key.strip_prefix("GPV").unwrap_or(key).to_string()
    }

    pub fn is_valid_group(text: &str) -> bool {
        let digits = |s: &str| (1..=2).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit());
        matches!(text.split_once('.'), Some((a, b)) if digits(a) && digits(b))
    }

    pub fn is_complete(&self) -> bool {
        [&self.city, &self.street, &self.house].iter().all(|s| !s.trim().is_empty()) && Self::is_valid_group(&self.group)
    }

    pub fn trimmed(&self) -> Settings {
        Settings {
            city: self.city.trim().into(),
            street: self.street.trim().into(),
            house: self.house.trim().into(),
            group: self.group.trim().into(),
        }
    }

    pub fn address_line(&self) -> String {
        format!("{} · {}, {}", self.city, self.street, self.house)
    }

    pub fn short_address(&self) -> String {
        format!("{}, {}", self.street, self.house)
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
/// Forecast days are skipped: they are DTEK's weekly guess, not a plan.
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

/// Days whose actual (non-forecast) slots differ from the previous fetch,
/// including a day that turned from forecast into DTEK's published schedule.
pub fn changed_days(old: &Schedule, new: &Schedule) -> Vec<DateTime<Utc>> {
    new.days
        .iter()
        .filter(|day| {
            !day.is_forecast
                && old
                    .days
                    .iter()
                    .find(|b| b.date == day.date)
                    .is_some_and(|before| before.is_forecast || before.slots != day.slots)
        })
        .map(|d| d.date)
        .collect()
}

pub fn changed_title(settings: &Settings) -> String {
    format!("{} {}", tr("ДТЕК змінив графік для групи", "DTEK changed the schedule for group"), settings.group)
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

    // Real payload captured from dtek-krem.com.ua on 2026-12-03 (Thursday); shared with the macOS tests.
    const FIXTURE: &str = include_str!("../../../Tests/Fixtures/dtek-2026-12-03.json");
    const TODAY: i64 = 1796248800;

    fn at(h: i64, m: i64, day: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(TODAY + day * 86400 + h * 3600 + m * 60, 0).unwrap()
    }

    fn parsed() -> Schedule {
        Schedule::parse(FIXTURE, Utc::now()).unwrap()
    }

    fn sample() -> Settings {
        Settings { city: "м. Тестове".into(), street: "вул. Вигадана".into(), house: "1А".into(), group: "3.2".into() }
    }

    #[test]
    fn parses_today_fact_and_tomorrow_forecast() {
        let s = parsed();
        assert_eq!(s.days.len(), 2);
        assert!(s.days[0].date == at(0, 0, 0) && !s.days[0].is_forecast);
        assert!(s.days[1].date == at(0, 0, 1) && s.days[1].is_forecast);
        assert!(s.days.iter().all(|d| d.slots.len() == 48));
        assert_eq!(s.site_update, "03.12.2026 16:32");
        assert_eq!(s.house_groups, Some(vec!["GPV5.1".to_string()]));

        let slots = &s.days[0].slots;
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
        let slots = (0..48).map(|i| PowerSlot { start: at(0, i * 30, 0), status: SlotStatus::On }).collect();
        let s = Schedule {
            days: vec![DaySchedule { date: at(0, 0, 0), slots, is_forecast: false }],
            site_update: String::new(),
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
    fn unknown_code_is_possible() {
        assert_eq!(halves("???"), (SlotStatus::Possible, SlotStatus::Possible));
        assert_eq!(halves("mfirst"), (SlotStatus::Possible, SlotStatus::On));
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
        edited.days[0].slots[10].status = SlotStatus::Off;
        assert_eq!(changed_days(&old, &edited), vec![at(0, 0, 0)]);

        let mut published = old.clone();
        published.days[1].is_forecast = false;
        assert_eq!(changed_days(&old, &published), vec![at(0, 0, 1)]);
        assert_eq!(changed_title(&sample()), "ДТЕК змінив графік для групи 3.2");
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
        assert_eq!(sample().site_group(), "GPV3.2");
        assert_eq!(Settings::group_from_site("GPV5.1"), "5.1");
        assert!(Settings::is_valid_group("5.1") && Settings::is_valid_group("12.2"));
        assert!(!Settings::is_valid_group("5") && !Settings::is_valid_group("GPV5.1") && !Settings::is_valid_group(""));
        assert!(sample().is_complete());
        assert!(!Settings { street: " ".into(), ..sample() }.is_complete());
        assert_eq!(sample().address_line(), "м. Тестове · вул. Вигадана, 1А");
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
