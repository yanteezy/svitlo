import Foundation

/// Ternopiloblenergo: api-poweron.toe.com.ua, one address per request. Formats after
/// fastiuk/ukraine-energy-monitor (MIT).
///
/// ```
/// GET /api/a_gpv_g?after=…&before=…&time=<cityId><streetId><house>
/// X-debug-key: base64("<cityId>/<streetId>/<house>")
/// → {"hydra:member": [{"dateGraph": "2026-12-04T00:00:00Z", "dateCreate": "2026-12-03T21:49:52Z",
///                      "dataJson": {"3.2": {"times": {"00:00": "0", "19:30": "1", "20:00": "10", …}}}}]}
/// ```
/// `"0"` power, `"1"` none, `"10"` maybe none. The schedule exists only for a picked address, so the
/// lookup is required: `pw_cities?name=`, `pw_streets?city.id=&name=`, `pw-accounts/building-names`.
struct TernopilProvider: ScheduleProvider {
    static let api = "https://api-poweron.toe.com.ua/api"

    var steps: [LookupStep] {
        [LookupStep(kind: .city, minQuery: 3), LookupStep(kind: .street, minQuery: 3), LookupStep(kind: .house)]
    }

    /// The city and street ids are needed for every request.
    func accepts(_ s: Settings) -> Bool { s.ids.count >= 2 && !s.house.isEmpty }

    func options(_ net: Net, path: [Choice], query: String) async throws -> [Choice] {
        struct Named: Decodable { let id: Int; let name: String }
        switch path.count {
        case 0:
            let cities = try await net.json([Named].self, "\(Self.api)/pw_cities", query: [("pagination", "false"), ("name", query)])
            return cities.map { Choice(id: String($0.id), label: $0.name) }
        case 1:
            let streets = try await net.json([Named].self, "\(Self.api)/pw_streets",
                                              query: [("pagination", "false"), ("city.id", path[0].id), ("name", query)])
            return streets.map { Choice(id: String($0.id), label: $0.name) }
        default:
            struct Buildings: Decodable {
                struct Building: Decodable { let buildingName: String?; let chergGpv: String? }
                let buildingNames: [Building]?
            }
            let list = try await net.json(Buildings.self, "\(Self.api)/pw-accounts/building-names",
                                          query: [("cityId", path[0].id), ("streetId", path[1].id)], maxBytes: 4 << 20)
            return LvivProvider.buildings((list.buildingNames ?? []).map { ($0.buildingName ?? "", $0.chergGpv ?? "") })
        }
    }

    func fetch(_ net: Net, _ settings: Settings, now: Date) async throws -> Schedule {
        guard accepts(settings) else { throw ProviderError.format("Ternopil: address ids missing") }
        let key = "\(settings.ids[0])/\(settings.ids[1])/\(settings.house)"
        let day = Schedule.startOfDay(now)
        let ymd = DateFormatter()
        ymd.locale = Locale(identifier: "en_US_POSIX")
        ymd.timeZone = Schedule.kyiv.timeZone
        ymd.dateFormat = "yyyy-MM-dd"
        let yesterday = ymd.string(from: Schedule.kyiv.date(byAdding: .day, value: -1, to: day)!)
        let tomorrow = ymd.string(from: Schedule.kyiv.date(byAdding: .day, value: 1, to: day)!)
        // The same window the site asks for: yesterday noon to tomorrow, written as UTC.
        let data = try await net.get("\(Self.api)/a_gpv_g", query: [
            ("after", "\(yesterday)T12:00:00+00:00"), ("before", "\(tomorrow)T00:00:00+00:00"),
            ("time", key.replacingOccurrences(of: "/", with: "")),
        ], headers: ["Accept": "application/ld+json", "X-debug-key": Data(key.utf8).base64EncodedString()])
        return try Self.parse(data, group: settings.group, now: now)
    }

    static func parse(_ data: Data, group: String, now: Date) throws -> Schedule {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { throw ProviderError.format("Ternopil") }
        // `hydra:member` is null when nothing is published.
        let members = root["hydra:member"] as? [[String: Any]] ?? []
        var updated: [Date] = []
        var days: [Date: DaySchedule] = [:]
        for m in members {
            guard let graph = m["dateGraph"] as? String, let date = Schedule.kyivDate(String(graph.prefix(10)), format: "yyyy-MM-dd"),
                  let groups = m["dataJson"] as? [String: Any] else { continue }
            // Only the address's own group comes back; fall back to it if the saved label differs.
            guard let entry = (groups[group] ?? (groups.count == 1 ? groups.first?.value : nil)) as? [String: Any],
                  let times = entry["times"] as? [String: Any] else { continue }
            (m["dateCreate"] as? String).flatMap(Schedule.isoDate).map { updated.append($0) }
            let outages = times.compactMap { time, value -> Interval? in
                guard let from = minutes(time) else { return nil }
                switch "\(value)" {
                case "1": return interval(date, from, from + 30, .off)
                case "10": return interval(date, from, from + 30, .possible)
                default: return nil
                }
            }
            days[date] = .withOutages(date, outages)
        }
        guard !days.isEmpty else {
            if members.isEmpty { return Schedule(days: [DaySchedule(date: Schedule.startOfDay(now), status: .unknown)], updatedAt: nil, fetchedAt: now) }
            throw ProviderError.groupNotFound(group)
        }
        return Schedule(days: days.values.sorted { $0.date < $1.date }, updatedAt: updated.max(), fetchedAt: now)
    }
}
