import UserNotifications

/// Local notifications: reminders before planned outages and "DTEK changed the schedule".
@MainActor
enum NotificationManager {
    static let leadMinutes = [15, 5]
    private static var center: UNUserNotificationCenter { .current() }

    static func requestPermission() async -> Bool {
        (try? await center.requestAuthorization(options: [.alert, .sound])) ?? false
    }

    static func confirmEnabled() {
        post(id: "enabled", title: tr("Сповіщення увімкнено", "Notifications on"),
             body: tr("Нагадаю за 15 і 5 хв до відключення і повідомлю, якщо графік зміниться.",
                      "I'll remind you 15 and 5 min before an outage and tell you when the schedule changes."), after: nil)
    }

    static func cancelAll() {
        center.removeAllPendingNotificationRequests()
    }

    /// Called after every successful refresh while notifications are on.
    static func scheduleDidUpdate(old: Schedule?, new: Schedule, settings: Settings, now: Date = .now) {
        // Our reminders are the only pending requests, so a full reset is safe.
        center.removeAllPendingNotificationRequests()
        for r in reminders(for: new, now: now) {
            post(id: "off-\(Int(r.outageStart.timeIntervalSince1970))-\(r.lead)",
                 title: tr("Світло вимкнуть через \(r.lead) хв", "Power goes off in \(r.lead) min"),
                 body: tr("О \(hm(r.outageStart)) · \(settings.shortAddress) · група \(settings.group)",
                          "At \(hm(r.outageStart)) · \(settings.shortAddress) · group \(settings.group)"),
                 after: r.fire.timeIntervalSince(now))
        }
        if let old {
            let changed = changedDays(old: old, new: new)
            if !changed.isEmpty {
                let names = changed.map { Schedule.kyiv.isDate($0, inSameDayAs: now) ? tr("сьогодні", "today") : tr("завтра", "tomorrow") }
                post(id: "changed-\(Int(now.timeIntervalSince1970))",
                     title: tr("Графік для групи \(settings.group) змінено", "Schedule for group \(settings.group) changed"),
                     body: tr("Оновлено графік на \(names.joined(separator: " і ")). Відкрийте ⚡, щоб переглянути.",
                              "Updated schedule for \(names.joined(separator: " and ")). Open ⚡ to see it."),
                     after: nil)
            }
        }
    }

    /// Reminder times before each upcoming switch to `.off` in the next 24 h.
    /// Forecast days are skipped: they are DTEK's weekly guess, not a plan.
    static func reminders(for schedule: Schedule, now: Date) -> [(fire: Date, outageStart: Date, lead: Int)] {
        let horizon = now.addingTimeInterval(24 * 3600)
        let forecastDays = schedule.days.filter(\.isForecast).map(\.date)
        let timeline = schedule.timeline
        return timeline.indices.flatMap { i -> [(fire: Date, outageStart: Date, lead: Int)] in
            let interval = timeline[i]
            guard interval.status == .off, interval.start > now, interval.start <= horizon,
                  !forecastDays.contains(where: { Schedule.kyiv.isDate($0, inSameDayAs: interval.start) })
            else { return [] }
            return leadMinutes.compactMap { lead in
                let fire = interval.start.addingTimeInterval(TimeInterval(-lead * 60))
                return fire > now ? (fire, interval.start, lead) : nil
            }
        }
    }

    /// Days whose actual (non-forecast) slots differ from the previous fetch,
    /// including a day that turned from forecast into DTEK's published schedule.
    static func changedDays(old: Schedule, new: Schedule) -> [Date] {
        new.days.filter { day in
            guard !day.isForecast, let before = old.days.first(where: { $0.date == day.date }) else { return false }
            return before.isForecast || before.status != day.status || before.intervals != day.intervals
        }.map(\.date)
    }

    private static func post(id: String, title: String, body: String, after seconds: TimeInterval?) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        let trigger = seconds.map { UNTimeIntervalNotificationTrigger(timeInterval: max(1, $0), repeats: false) }
        center.add(UNNotificationRequest(identifier: id, content: content, trigger: trigger))
    }
}
