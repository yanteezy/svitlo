import Foundation

enum SlotStatus: String, Codable {
    case on, off, possible
}

/// One 30-minute slot of the schedule.
struct PowerSlot: Codable, Equatable {
    let start: Date
    let status: SlotStatus
    var end: Date { start.addingTimeInterval(30 * 60) }
}

struct DaySchedule: Codable, Equatable {
    let date: Date          // 00:00 in Kyiv
    let slots: [PowerSlot]  // 48 slots
    let isForecast: Bool    // weekly preset, DTEK has not published the actual schedule yet
}

/// Live outage for the house from the site's address lookup (often an emergency one).
struct Outage: Codable, Equatable {
    let start: Date
    let end: Date
    let kind: String
}

/// A continuous stretch of one status, used for "now" and countdowns.
struct Interval: Equatable {
    let start: Date
    let end: Date
    let status: SlotStatus
}

struct Schedule: Codable, Equatable {
    let days: [DaySchedule]
    let siteUpdate: String   // DTEK's own "updated at", e.g. "03.12.2026 16:32"
    let fetchedAt: Date
    let outage: Outage?
    let houseGroups: [String]? // groups the site reports for the house; should contain Settings.siteGroup

    static let kyiv: Calendar = {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(identifier: "Europe/Kyiv")!
        cal.locale = Locale(identifier: "uk_UA")
        return cal
    }()

    enum ParseError: Error { case noDays }

    /// Statuses for the two halves of an hour, per DTEK's `preset.time_type` codes.
    static func halves(_ code: String) -> (SlotStatus, SlotStatus) {
        switch code {
        case "yes": (.on, .on)
        case "no": (.off, .off)
        case "maybe": (.possible, .possible)
        case "first": (.off, .on)
        case "second": (.on, .off)
        case "mfirst": (.possible, .on)
        case "msecond": (.on, .possible)
        default: (.possible, .possible) // unknown code: warn rather than claim there is power
        }
    }

    /// Parses the JSON produced by `DTEKScraperService.extractJS`.
    static func parse(_ data: Data, fetchedAt: Date = .now) throws -> Schedule {
        struct Raw: Decodable {
            struct House: Decodable {
                let start_date: String?
                let end_date: String?
                let sub_type: String?
                let sub_type_reason: [String]?
            }
            let today: Int
            let update: String
            let fact: [String: [String: String]?]
            let preset: [String: [String: String]]?
            let house: House?
        }
        let raw = try JSONDecoder().decode(Raw.self, from: data)
        let cal = kyiv
        let today = Date(timeIntervalSince1970: TimeInterval(raw.today))
        let tomorrow = cal.date(byAdding: .day, value: 1, to: today)!

        func day(_ date: Date, hours: [String: String], forecast: Bool) -> DaySchedule {
            let slots = (0..<24).flatMap { h -> [PowerSlot] in
                let (first, second) = halves(hours[String(h + 1)] ?? "")
                // bySettingHour keeps wall-clock hours right on DST-switch days.
                let start = cal.date(bySettingHour: h, minute: 0, second: 0, of: date)!
                let half = cal.date(bySettingHour: h, minute: 30, second: 0, of: date)!
                return [PowerSlot(start: start, status: first), PowerSlot(start: half, status: second)]
            }
            return DaySchedule(date: date, slots: slots, isForecast: forecast)
        }

        func dayFromFactOrPreset(_ date: Date) -> DaySchedule? {
            let key = String(Int(date.timeIntervalSince1970))
            if let hours = raw.fact[key] ?? nil { return day(date, hours: hours, forecast: false) }
            // Preset keys: 1 = Monday … 7 = Sunday; Calendar weekday: 1 = Sunday.
            let weekday = (cal.component(.weekday, from: date) + 5) % 7 + 1
            guard let hours = raw.preset?[String(weekday)] else { return nil }
            return day(date, hours: hours, forecast: true)
        }

        let days = [today, tomorrow].compactMap(dayFromFactOrPreset)
        guard !days.isEmpty else { throw ParseError.noDays }

        var outage: Outage?
        if let h = raw.house, let s = h.start_date.flatMap(parseSiteDate), let e = h.end_date.flatMap(parseSiteDate), s < e {
            outage = Outage(start: s, end: e, kind: h.sub_type ?? "")
        }
        return Schedule(days: days, siteUpdate: raw.update, fetchedAt: fetchedAt,
                        outage: outage, houseGroups: raw.house?.sub_type_reason)
    }

    /// "17:43 03.12.2026" in Kyiv time.
    static func parseSiteDate(_ text: String) -> Date? {
        let f = DateFormatter()
        f.calendar = kyiv
        f.timeZone = kyiv.timeZone
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "HH:mm dd.MM.yyyy"
        return f.date(from: text)
    }

    /// Slots merged into continuous intervals, with the live outage laid over them.
    var timeline: [Interval] {
        var base = Self.merge(days.flatMap(\.slots).map { Interval(start: $0.start, end: $0.end, status: $0.status) })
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

    private static func merge(_ intervals: [Interval]) -> [Interval] {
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
        return (t[idx], t.indices.contains(idx + 1) ? t[idx + 1] : nil)
    }
}
