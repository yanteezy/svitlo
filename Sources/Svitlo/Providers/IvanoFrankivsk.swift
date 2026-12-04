import Foundation

/// Prykarpattiaoblenergo (Ivano-Frankivsk): `GET be-svitlo.oe.if.ua/schedule-by-queue?queue=1.1`.
/// Formats after fastiuk/ukraine-energy-monitor (MIT).
///
/// ```
/// [{"eventDate": "04.12.2026",
///   "queues": {"1.1": [{"shutdownHours": "18:30-21:00", "from": "18:30", "to": "21:00", "status": 1}]},
///   "createdAt": "03.12.2026 21:09", "scheduleApprovedSince": "03.12.2026 21:09"}]
/// ```
/// Like on the site: intervals are outages, an empty list on a listed day means power all day,
/// a missing queue means no data. There is no address lookup: the group is picked from the list.
struct IvanoFrankivskProvider: ScheduleProvider {
    static let url = "https://be-svitlo.oe.if.ua/schedule-by-queue"

    var steps: [LookupStep] { [] }
    var groups: [String] { (1...6).flatMap { q in [1, 2].map { "\(q).\($0)" } } }

    func options(_ net: Net, path: [Choice], query: String) async throws -> [Choice] { [] }

    func fetch(_ net: Net, _ settings: Settings, now: Date) async throws -> Schedule {
        let data = try await net.get(Self.url, query: [("queue", settings.group)])
        return try Self.parse(data, group: settings.group, now: now)
    }

    static func parse(_ data: Data, group: String, now: Date) throws -> Schedule {
        struct Span: Decodable { let from: String; let to: String }
        struct Day: Decodable { let eventDate: String; let queues: [String: [Span]]?; let createdAt: String?; let scheduleApprovedSince: String? }
        guard let items = try? JSONDecoder().decode([Day].self, from: data) else { throw ProviderError.format("Prykarpattia") }
        var updated: [Date] = []
        let days = items.compactMap { item -> DaySchedule? in
            guard let date = Schedule.kyivDate(item.eventDate, format: "dd.MM.yyyy") else { return nil }
            (item.scheduleApprovedSince ?? item.createdAt).flatMap { Schedule.kyivDate($0, format: "dd.MM.yyyy HH:mm") }.map { updated.append($0) }
            guard let spans = item.queues?[group] else { return DaySchedule(date: date, status: .unknown) }
            return .withOutages(date, spans.compactMap { s in
                guard let from = minutes(s.from), let to = minutes(s.to) else { return nil }
                return interval(date, from, to, .off)
            })
        }
        // Nothing published yet is not an error: show "no schedule yet" for today.
        if days.isEmpty { return Schedule(days: [DaySchedule(date: Schedule.startOfDay(now), status: .unknown)], updatedAt: nil, fetchedAt: now) }
        return Schedule(days: days.sorted { $0.date < $1.date }, updatedAt: updated.max(), fetchedAt: now)
    }
}
