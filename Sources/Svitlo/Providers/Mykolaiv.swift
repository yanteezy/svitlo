import Foundation

/// Mykolaivoblenergo: the off.energy.mk.ua JSON API. Formats after fastiuk/ukraine-energy-monitor (MIT).
///
/// ```
/// GET /api/outage-queue/by-type/3  → [{"id": 14, "name": "1.1"}, …]                 (ids are not contiguous)
/// GET /api/schedule/time-series    → [{"id": 1, "start": "00:00:00", "end": "00:30:00"}, …]
/// GET /api/v2/schedule/active      → [{"from": "2026-12-03T22:00:00.000000Z", "to": "…",
///                                      "series": [{"time_series_id": 13, "outage_queue_id": 16, "type": "OFF",
///                                                  "updated_at": "…"}, …]}, …]
/// ```
/// One `active` item is one day. `OFF` / `SURE_OFF` mean no power, `PROBABLY_OFF` maybe none.
/// Address lookup: `/api/addr/filii` → `/filii/{id}/ns` → `/ns/{id}/street` → `/street/{id}/dom` → `/dom/{id}/outage-queue`.
struct MykolaivProvider: ScheduleProvider {
    static let base = "https://off.energy.mk.ua/api"

    var steps: [LookupStep] {
        [LookupStep(kind: .district), LookupStep(kind: .city), LookupStep(kind: .street), LookupStep(kind: .house)]
    }
    var groups: [String] { (1...6).flatMap { q in [1, 2].map { "\(q).\($0)" } } }

    func options(_ net: Net, path: [Choice], query: String) async throws -> [Choice] {
        let levels = [("addr/filii", "idfilial", "fullname"), ("addr/filii/%@/ns", "idnaspunkt", "naznaspunkt"),
                      ("addr/ns/%@/street", "idstreet", "nazstreet"), ("addr/street/%@/dom", "iddom", "nazdom")]
        let (template, idField, nameField) = levels[path.count]
        let url = "\(Self.base)/" + (path.isEmpty ? template : String(format: template, path[path.count - 1].id))
        let data = try await net.get(url, maxBytes: 4 << 20)
        guard let rows = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] else { throw ProviderError.format("Mykolaiv addresses") }
        return rows.compactMap { row in
            let id = row[idField].map { "\($0)" }, name = (row[nameField] as? String)?.trimmingCharacters(in: .whitespaces)
            guard let id, let name, !name.isEmpty else { return nil }
            return Choice(id: id, label: name)
        }
    }

    func houseGroups(_ net: Net, path: [Choice]) async throws -> [String] {
        struct Row: Decodable {
            struct Named: Decodable { let name: String? }
            let outage: Named?
            let outageType: Named?
        }
        let rows = try await net.json([Row].self, "\(Self.base)/addr/dom/\(path.last?.id ?? "")/outage-queue")
        // Only hourly schedules (ГПВ) count; the same house may also be in emergency queues.
        return rows.filter { $0.outageType?.name == "ГПВ" }.compactMap { $0.outage?.name }
    }

    func fetch(_ net: Net, _ settings: Settings, now: Date) async throws -> Schedule {
        let queues = try await net.get("\(Self.base)/outage-queue/by-type/3")
        let series = try await net.get("\(Self.base)/schedule/time-series")
        let active = try await net.get("\(Self.base)/v2/schedule/active", maxBytes: 4 << 20)
        return try Self.parse(queues: queues, series: series, active: active, group: settings.group, now: now)
    }

    static func parse(queues: Data, series: Data, active: Data, group: String, now: Date) throws -> Schedule {
        struct Queue: Decodable { let id: Int; let name: String }
        struct TimeSlot: Decodable { let id: Int; let start: String; let end: String }
        struct Cell: Decodable { let time_series_id: Int; let outage_queue_id: Int; let type: String; let updated_at: String? }
        struct Day: Decodable { let from: String; let series: [Cell] }
        let dec = JSONDecoder()
        guard let q = try? dec.decode([Queue].self, from: queues), let t = try? dec.decode([TimeSlot].self, from: series),
              let a = try? dec.decode([Day].self, from: active) else { throw ProviderError.format("Mykolaiv") }
        guard let queueID = q.first(where: { $0.name == group })?.id else { throw ProviderError.groupNotFound(group) }
        let slots = Dictionary(t.compactMap { s -> (Int, (Int, Int))? in
            guard let from = minutes(s.start), let to = minutes(s.end) else { return nil }
            return (s.id, (from, to == 0 ? 1440 : to))
        }, uniquingKeysWith: { a, _ in a })

        var updated: [Date] = []
        let days = a.compactMap { item -> DaySchedule? in
            guard let start = Schedule.isoDate(item.from) else { return nil }
            // `from` is Kyiv midnight written in UTC.
            let date = Schedule.startOfDay(start.addingTimeInterval(3600))
            let outages = item.series.filter { $0.outage_queue_id == queueID }.compactMap { cell -> Interval? in
                cell.updated_at.flatMap(Schedule.isoDate).map { updated.append($0) }
                guard let (from, to) = slots[cell.time_series_id] else { return nil }
                switch cell.type {
                case "OFF", "SURE_OFF": return interval(date, from, to, .off)
                case "PROBABLY_OFF": return interval(date, from, to, .possible)
                default: return nil
                }
            }
            return .withOutages(date, outages)
        }
        guard !days.isEmpty else { throw ProviderError.format("Mykolaiv: no days") }
        return Schedule(days: days.sorted { $0.date < $1.date }, updatedAt: updated.max(), fetchedAt: now)
    }
}
