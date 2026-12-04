import Foundation

/// YASNO public API: Kyiv (DTEK KEM) and Dnipropetrovsk oblast (DTEK DnEM, CEK).
/// Formats after fastiuk/ukraine-energy-monitor (MIT).
///
/// ```
/// GET …/regions/{region}/dsos/{dso}/planned-outages
/// {"1.1": {"today": {"slots": [{"start": 0, "end": 300, "type": "NotPlanned"},
///                              {"start": 300, "end": 570, "type": "Definite"}],
///                    "date": "2026-12-04T00:00:00+02:00", "status": "ScheduleApplies"},
///          "tomorrow": {"slots": [], "date": "…", "status": "WaitingForSchedule"},
///          "updatedOn": "2026-12-03T21:00:01+00:00"}, …}
/// ```
/// Slot bounds are minutes from Kyiv midnight. Address lookup: `addresses/v2/{cities,streets,houses}`
/// search by `query` (cities and streets need 3+ letters), `addresses/v2/group` answers
/// `{"group": 13, "subgroup": 1}`. Dnipropetrovsk oblast has a city step; Kyiv does not.
struct YasnoProvider: ScheduleProvider {
    let region: Int
    let dso: Int
    let hasCities: Bool

    static let base = "https://app.yasno.ua/api/blackout-service/public/shutdowns"

    var steps: [LookupStep] {
        (hasCities ? [LookupStep(kind: .city, minQuery: 3)] : [])
            + [LookupStep(kind: .street, minQuery: 3), LookupStep(kind: .house, minQuery: 1)]
    }

    private func params(_ path: [Choice]) -> [(String, String)] {
        let names = (hasCities ? ["cityId"] : []) + ["streetId", "houseId"]
        return [("regionId", String(region)), ("dsoId", String(dso))] + zip(names, path.map(\.id)).map { ($0, $1) }
    }

    func options(_ net: Net, path: [Choice], query: String) async throws -> [Choice] {
        let step = steps[path.count]
        let endpoint = switch step.kind { case .city: "cities"; case .street: "streets"; default: "houses" }
        // The directory writes "8А" where people type "8-а": search houses by the number.
        let term = step.kind == .house ? (query.firstMatch(of: /\d+/).map { String($0.output) } ?? query) : query
        struct Item: Decodable { let id: Int; let value: String }
        let items = try await net.json([Item].self, "\(Self.base)/addresses/v2/\(endpoint)", query: params(path) + [("query", term)])
        return items.map { Choice(id: String($0.id), label: $0.value.trimmingCharacters(in: .whitespaces)) }
    }

    func houseGroups(_ net: Net, path: [Choice]) async throws -> [String] {
        struct Group: Decodable { let group: Int; let subgroup: Int }
        let g = try await net.json(Group.self, "\(Self.base)/addresses/v2/group", query: params(path))
        return ["\(g.group).\(g.subgroup)"]
    }

    func fetch(_ net: Net, _ settings: Settings, now: Date) async throws -> Schedule {
        let data = try await net.get("\(Self.base)/regions/\(region)/dsos/\(dso)/planned-outages")
        return try Self.parse(data, group: settings.group, fetchedAt: now)
    }

    static func parse(_ data: Data, group: String, fetchedAt: Date = .now) throws -> Schedule {
        struct Slot: Decodable { let start: Int; let end: Int; let type: String }
        struct Day: Decodable { let slots: [Slot]?; let date: String?; let status: String? }
        struct Entry: Decodable { let today: Day?; let tomorrow: Day?; let updatedOn: String? }
        guard let payload = try? JSONDecoder().decode([String: Entry].self, from: data) else { throw ProviderError.format("YASNO") }
        guard let entry = payload[group] else { throw ProviderError.groupNotFound(group) }

        let days = [entry.today, entry.tomorrow].compactMap { raw -> DaySchedule? in
            guard let raw, let date = raw.date.flatMap(Schedule.isoDate).map(Schedule.startOfDay) else { return nil }
            switch raw.status {
            case "ScheduleApplies":
                var outages: [Interval] = []
                for slot in raw.slots ?? [] {
                    guard 0 <= slot.start, slot.start < slot.end, slot.end <= 1440 else { return DaySchedule(date: date, status: .unknown) }
                    switch slot.type {
                    case "NotPlanned": continue
                    case "Definite": outages.append(interval(date, slot.start, slot.end, .off))
                    case let t where t.hasPrefix("Possib") || t.hasPrefix("Probab"):
                        outages.append(interval(date, slot.start, slot.end, .possible))
                    default: return DaySchedule(date: date, status: .unknown)
                    }
                }
                return .withOutages(date, outages)
            case "NoOutages": return .withOutages(date, [])
            case "EmergencyShutdowns": return DaySchedule(date: date, status: .emergency)
            default: return DaySchedule(date: date, status: .unknown) // WaitingForSchedule and anything new
            }
        }
        guard !days.isEmpty else { throw ProviderError.format("YASNO: no days") }
        return Schedule(days: days, updatedAt: entry.updatedOn.flatMap(Schedule.isoDate), fetchedAt: fetchedAt)
    }
}
