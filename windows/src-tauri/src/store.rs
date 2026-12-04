//! App state and its files in the app data dir (%APPDATA%\com.yan.svitlo on Windows):
//! settings.json (address + preferences) and schedule.json (last good schedule).
//! Mirrors Sources/Svitlo/ScheduleStore.swift.

use crate::schedule::{Reminder, Schedule, Settings};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default, Serialize, Deserialize)]
struct SettingsFile {
    address: Option<Settings>,
    #[serde(default)]
    notifications: bool,
    /// UI language, "uk" (default) or "en".
    #[serde(default)]
    language: String,
}

#[derive(Default)]
pub struct AppData {
    pub dir: PathBuf,
    pub settings: Option<Settings>,
    pub notifications: bool,
    pub schedule: Option<Schedule>,
    pub last_error: Option<String>,
    pub is_refreshing: bool,
    /// Hint when Windows needs the user to allow something.
    pub settings_note: Option<String>,
    /// Upcoming reminders and the ones already shown (by id), so each fires once.
    pub reminders: Vec<Reminder>,
    pub sent: HashSet<String>,
}

impl AppData {
    /// Loads settings and, when an address is set, the cached schedule (shown until a fresh one arrives).
    pub fn load(dir: &Path) -> AppData {
        let file: SettingsFile = read_json(&dir.join("settings.json")).unwrap_or_default();
        crate::schedule::set_english(file.language == "en");
        let schedule = file.address.as_ref().and_then(|_| read_json(&dir.join("schedule.json")));
        AppData { dir: dir.into(), settings: file.address, notifications: file.notifications, schedule, ..Default::default() }
    }

    pub fn save_settings(&self) -> Result<(), String> {
        let file = SettingsFile {
            address: self.settings.clone(),
            notifications: self.notifications,
            language: if crate::schedule::is_english() { "en" } else { "uk" }.into(),
        };
        write_json(&self.dir.join("settings.json"), &file)
    }

    pub fn save_schedule(&self) -> Result<(), String> {
        match &self.schedule {
            Some(s) => write_json(&self.dir.join("schedule.json"), s),
            None => Ok(()),
        }
    }

    /// Saves a new address and drops everything that belonged to the old one.
    pub fn change_address(&mut self, new: Settings) -> Result<(), String> {
        self.settings = Some(new);
        self.schedule = None;
        self.last_error = None;
        self.reminders.clear();
        let _ = fs::remove_file(self.dir.join("schedule.json"));
        self.save_settings()
    }

    /// Stores a fresh schedule; returns the days that changed versus the previous one.
    pub fn accept(&mut self, fresh: Schedule, now: DateTime<Utc>) -> Vec<DateTime<Utc>> {
        let changed = self.schedule.as_ref().map(|old| crate::schedule::changed_days(old, &fresh)).unwrap_or_default();
        self.reminders = crate::schedule::reminders(&fresh, now);
        self.schedule = Some(fresh);
        self.last_error = None;
        changed
    }

    /// Reminders whose time has come (at most 2 minutes late, e.g. not after a long sleep), marked as sent.
    pub fn due_reminders(&mut self, now: DateTime<Utc>) -> Vec<Reminder> {
        let due: Vec<Reminder> = self
            .reminders
            .iter()
            .filter(|r| r.fire <= now && now - r.fire < chrono::Duration::minutes(2) && !self.sent.contains(&r.id()))
            .cloned()
            .collect();
        self.sent.extend(due.iter().map(Reminder::id));
        due
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(value).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string()) // atomic replace, like Swift's .atomic
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../Tests/Fixtures/dtek-2026-12-03.json");

    fn parse(now: DateTime<Utc>) -> Schedule {
        crate::providers::dtek::parse(FIXTURE, "5.1", now).unwrap()
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("svitlo-test-{}-{}", std::process::id(), rand_suffix()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn rand_suffix() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    }

    fn sample() -> Settings {
        Settings {
            region: crate::schedule::DEFAULT_REGION.into(),
            city: "м. Тестове".into(),
            street: "вул. Вигадана".into(),
            house: "1А".into(),
            group: "3.2".into(),
            ids: vec![],
            district: String::new(),
        }
    }

    #[test]
    fn settings_round_trip() {
        let dir = temp_dir();
        assert!(AppData::load(&dir).settings.is_none()); // no built-in default address
        let mut data = AppData::load(&dir);
        data.settings = Some(sample());
        data.notifications = true;
        data.save_settings().unwrap();
        let again = AppData::load(&dir);
        assert_eq!(again.settings, Some(sample()));
        assert!(again.notifications);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn shows_cache_only_with_an_address() {
        let dir = temp_dir();
        let mut data = AppData::load(&dir);
        data.schedule = Some(parse(Utc::now()));
        data.save_schedule().unwrap();
        assert!(AppData::load(&dir).schedule.is_none()); // address screen first
        data.settings = Some(sample());
        data.save_settings().unwrap();
        assert_eq!(AppData::load(&dir).schedule, data.schedule);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn changing_address_drops_old_schedule() {
        let dir = temp_dir();
        let mut data = AppData::load(&dir);
        data.settings = Some(sample());
        data.save_settings().unwrap();
        let now = DateTime::from_timestamp(1796248800 + 16 * 3600, 0).unwrap();
        data.accept(parse(now), now);
        data.save_schedule().unwrap();
        assert!(!data.reminders.is_empty());

        let moved = Settings { region: "lviv".into(), city: "с. Інше".into(), street: "вул. Нова".into(), house: "7".into(), group: "1.1".into(), ids: vec!["1".into(), "2".into()], district: String::new() };
        data.change_address(moved.clone()).unwrap();
        assert!(data.schedule.is_none() && data.reminders.is_empty());
        assert!(!dir.join("schedule.json").exists());
        let again = AppData::load(&dir);
        assert_eq!(again.settings, Some(moved));
        assert!(again.schedule.is_none());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn reminders_fire_once() {
        let mut data = AppData::default();
        let now = DateTime::from_timestamp(1796248800 + 16 * 3600, 0).unwrap();
        data.accept(parse(now), now);
        let at = |h: i64, m: i64| DateTime::from_timestamp(1796248800 + h * 3600 + m * 60, 0).unwrap();
        assert!(data.due_reminders(at(17, 0)).is_empty());
        assert_eq!(data.due_reminders(at(17, 15)).len(), 1);
        assert!(data.due_reminders(at(17, 16)).is_empty()); // already sent
        assert!(data.due_reminders(at(17, 40)).is_empty()); // 5-min one is >2 min late (slept through)
    }
}
