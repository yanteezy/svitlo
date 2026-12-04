import Foundation

enum SlotStatus: String, Codable {
    case on, off, possible

    /// Which status wins where two overlap: no power beats maybe, maybe beats power.
    var severity: Int {
        switch self {
        case .on: 0
        case .possible: 1
        case .off: 2
        }
    }
}

/// What the source says about a whole day.
enum DayStatus: String, Codable {
    case scheduled  // hourly schedule applies (intervals below)
    case noOutages  // power all day
    case emergency  // emergency shutdowns: schedules do not apply
    case unknown    // nothing published, or not recognised
}

/// A stretch of one status with exact bounds (sources may say 07:45–11:15).
struct Interval: Codable, Equatable {
    let start: Date
    let end: Date
    let status: SlotStatus
}

/// One 30-minute cell of the day grid. Drawing only: countdowns and reminders use `Interval`s.
struct PowerSlot: Equatable {
    let start: Date
    let end: Date
    let status: SlotStatus
}

struct DaySchedule: Codable, Equatable {
    let date: Date              // 00:00 in Kyiv
    let status: DayStatus
    let intervals: [Interval]   // cover the whole day for .scheduled / .noOutages, empty otherwise
    let isForecast: Bool        // a weekly plan, not the published schedule yet

    init(date: Date, status: DayStatus, intervals: [Interval] = [], isForecast: Bool = false) {
        self.date = date
        self.status = status
        self.intervals = intervals
        self.isForecast = isForecast
    }

    /// A day from the stretches without power (`.off` / `.possible`); the rest of the day has power.
    /// Overlaps keep the more severe status.
    static func withOutages(_ date: Date, _ outages: [Interval], isForecast: Bool = false) -> DaySchedule {
        let end = Schedule.kyiv.date(byAdding: .day, value: 1, to: date)!
        let clipped = outages.compactMap { o -> Interval? in
            let s = max(o.start, date), e = min(o.end, end)
            return s < e ? Interval(start: s, end: e, status: o.status) : nil
        }
        let cuts = Set([date, end] + clipped.flatMap { [$0.start, $0.end] }).sorted()
        let pieces = zip(cuts, cuts.dropFirst()).map { a, b in
            let status = clipped.filter { $0.start <= a && b <= $0.end }.map(\.status).max { $0.severity < $1.severity }
            return Interval(start: a, end: b, status: status ?? .on)
        }
        return DaySchedule(date: date, status: clipped.isEmpty ? .noOutages : .scheduled,
                           intervals: Schedule.merge(pieces), isForecast: isForecast)
    }

    /// 48 half-hour cells, each with the most severe status that touches it.
    var slots: [PowerSlot] {
        (0..<48).map { i in
            // bySettingHour keeps wall-clock hours right on DST-switch days.
            let start = Schedule.kyiv.date(bySettingHour: i / 2, minute: i % 2 * 30, second: 0, of: date)!
            let end = start.addingTimeInterval(30 * 60)
            let status = intervals.filter { $0.start < end && $0.end > start }.map(\.status).max { $0.severity < $1.severity }
            return PowerSlot(start: start, end: end, status: status ?? .on)
        }
    }
}

/// Live outage for the house from the source's address lookup (often an emergency one).
struct Outage: Codable, Equatable {
    let start: Date
    let end: Date
    let kind: String
}

struct Schedule: Codable, Equatable {
    let days: [DaySchedule]
    let updatedAt: Date?        // when the source last changed the schedule
    let fetchedAt: Date
    var outage: Outage? = nil
    var houseGroups: [String]? = nil // groups the source lists for the address; should contain Settings.group

    static let kyiv: Calendar = {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(identifier: "Europe/Kyiv")!
        cal.locale = Locale(identifier: "uk_UA")
        return cal
    }()

    /// Kyiv midnight of the day containing `date`.
    static func startOfDay(_ date: Date) -> Date { kyiv.startOfDay(for: date) }

    /// Kyiv wall-clock `minutes` after the start of `day` (1440 is the next midnight).
    static func at(_ day: Date, minutes: Int) -> Date {
        let base = kyiv.date(bySettingHour: min(minutes, 1439) / 60, minute: min(minutes, 1439) % 60, second: 0, of: day)!
        return minutes >= 1440 ? kyiv.date(byAdding: .day, value: 1, to: day)! : base
    }

    /// Parses a Kyiv-time date such as "17:43 03.12.2026" with the given format.
    static func kyivDate(_ text: String, format: String) -> Date? {
        let f = DateFormatter()
        f.calendar = kyiv
        f.timeZone = kyiv.timeZone
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = format
        return f.date(from: text.trimmingCharacters(in: .whitespaces))
    }

    /// ISO 8601 with or without fractional seconds ("2026-12-03T21:00:01+00:00", "…00.000000Z").
    static func isoDate(_ text: String) -> Date? {
        let f = ISO8601DateFormatter()
        if let d = f.date(from: text) { return d }
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let d = f.date(from: text) { return d }
        // Microseconds ("…00.000000Z") are more digits than the formatter takes.
        let trimmed = text.replacing(/\.\d+/, with: "")
        f.formatOptions = [.withInternetDateTime]
        return f.date(from: trimmed)
    }

    /// Intervals of all days merged, with the live outage laid over them. Days without a schedule leave gaps.
    var timeline: [Interval] {
        var base = Self.merge(days.flatMap(\.intervals))
        if let o = outage {
            base = base.flatMap { i -> [Interval] in
                if i.end <= o.start || i.start >= o.end { return [i] }
                var parts: [Interval] = []
                if i.start < o.start { parts.append(Interval(start: i.start, end: o.start, status: i.status)) }
                if i.end > o.end { parts.append(Interval(start: o.end, end: i.end, status: i.status)) }
                return parts
            }
            base.append(Interval(start: o.start, end: o.end, status: .off))
            base = Self.merge(base.sorted { $0.start < $1.start })
        }
        return base
    }

    static func merge(_ intervals: [Interval]) -> [Interval] {
        intervals.reduce(into: []) { acc, i in
            if let last = acc.last, last.status == i.status, last.end == i.start {
                acc[acc.count - 1] = Interval(start: last.start, end: i.end, status: i.status)
            } else {
                acc.append(i)
            }
        }
    }

    /// The day `offset` days after the one containing `date` (0 = today, 1 = tomorrow), if fetched.
    /// Picked by date, so after midnight a cached "tomorrow" becomes "today".
    func day(_ offset: Int, from date: Date) -> DaySchedule? {
        let target = Self.kyiv.date(byAdding: .day, value: offset, to: date)!
        return days.first { Self.kyiv.isDate($0.date, inSameDayAs: target) }
    }

    /// Current interval and the one after it (nil when the schedule does not cover `date`).
    func now(_ date: Date = .now) -> (current: Interval, next: Interval?)? {
        let t = timeline
        guard let idx = t.firstIndex(where: { $0.start <= date && date < $0.end }) else { return nil }
        let next = t.indices.contains(idx + 1) && t[idx + 1].start == t[idx].end ? t[idx + 1] : nil
        return (t[idx], next)
    }
}
