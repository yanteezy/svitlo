import Foundation

/// DTEK sites with the `DisconSchedule` page (Kyiv Regional Grids, Odesa Grids), read in a hidden web view.
///
/// ```
/// DisconSchedule.fact = {"data": {"<Kyiv midnight, unix>": {"GPV5.1": {"1": "yes", …, "24": "no"}}},
///                        "update": "03.12.2026 16:32", "today": 1796248800}
/// DisconSchedule.preset = {"data": {"GPV5.1": {"1": {…hours…}, …, "7": {…}}}}   // weekly plan, 1 = Monday
/// ```
/// Hour keys 1–24 each cover one hour; `first` / `second` mean no power in that half of it.
struct DTEKProvider: ScheduleProvider {
    let site: DTEKSite

    var steps: [LookupStep] { [LookupStep(kind: .city), LookupStep(kind: .street), LookupStep(kind: .house)] }

    func options(_ net: Net, path: [Choice], query: String) async throws -> [Choice] {
        switch path.count {
        case 0, 1:
            let json = try await net.page(site, js: Self.streetsJS, arguments: [:], reload: false)
            guard let streets = try? JSONDecoder().decode([String: [String]].self, from: Data(json.utf8)) else {
                throw ProviderError.format("DisconSchedule.streets")
            }
            let names = path.isEmpty ? Array(streets.keys) : streets[path[0].id] ?? []
            return names.map { Choice(id: $0, label: $0) }
        default:
            let json = try await net.page(site, js: Self.housesJS, arguments: ["city": path[0].id, "street": path[1].id], reload: false)
            guard let houses = try? JSONDecoder().decode([String: [String]].self, from: Data(json.utf8)) else {
                throw ProviderError.format("getHomeNum")
            }
            return houses.map { Choice(id: $0.key, label: $0.key, groups: $0.value.map(Self.group(fromSite:))) }
        }
    }

    func fetch(_ net: Net, _ settings: Settings, now: Date) async throws -> Schedule {
        let raw = try await net.page(site, js: Self.extractJS, arguments: [
            "group": "GPV" + settings.group, "city": settings.city, "street": settings.street, "house": settings.house,
        ], reload: true)
        return try Self.parse(Data(raw.utf8), group: settings.group, fetchedAt: now)
    }

    /// "GPV5.1" → "5.1".
    static func group(fromSite key: String) -> String {
        key.hasPrefix("GPV") ? String(key.dropFirst(3)) : key
    }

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

    /// Parses the JSON produced by `extractJS`.
    static func parse(_ data: Data, group: String, fetchedAt: Date = .now) throws -> Schedule {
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
        guard let raw = try? JSONDecoder().decode(Raw.self, from: data) else { throw ProviderError.format("DisconSchedule") }
        let cal = Schedule.kyiv
        let today = Date(timeIntervalSince1970: TimeInterval(raw.today))
        let tomorrow = cal.date(byAdding: .day, value: 1, to: today)!

        func day(_ date: Date, hours: [String: String], forecast: Bool) -> DaySchedule {
            let outages = (0..<24).flatMap { h -> [Interval] in
                let (first, second) = halves(hours[String(h + 1)] ?? "")
                return [interval(date, h * 60, h * 60 + 30, first), interval(date, h * 60 + 30, h * 60 + 60, second)]
            }.filter { $0.status != .on }
            return .withOutages(date, outages, isForecast: forecast)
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
        guard !days.isEmpty else { throw ProviderError.groupNotFound(group) }

        var outage: Outage?
        if let h = raw.house, let s = h.start_date.flatMap({ Schedule.kyivDate($0, format: "HH:mm dd.MM.yyyy") }),
           let e = h.end_date.flatMap({ Schedule.kyivDate($0, format: "HH:mm dd.MM.yyyy") }), s < e {
            outage = Outage(start: s, end: e, kind: h.sub_type ?? "")
        }
        return Schedule(days: days, updatedAt: Schedule.kyivDate(raw.update, format: "dd.MM.yyyy HH:mm"), fetchedAt: fetchedAt,
                        outage: outage, houseGroups: raw.house?.sub_type_reason?.map(group(fromSite:)))
    }

    // The scripts below are mirrored in windows/src-tauri/src/providers/dtek.rs.

    static let extractJS = """
    if (typeof DisconSchedule === 'undefined' || !DisconSchedule.fact || !DisconSchedule.fact.data) return null;
    const f = DisconSchedule.fact, p = DisconSchedule.preset;
    let houseInfo = null;
    try { houseInfo = (await homeNum(city, street))[house] ?? null; } catch (e) {}
    return JSON.stringify({
      today: f.today,
      update: f.update,
      fact: Object.fromEntries(Object.entries(f.data).map(([day, groups]) => [day, groups[group] ?? null])),
      preset: p?.data?.[group] ?? null,
      house: houseInfo
    });
    """

    static let streetsJS = """
    if (typeof DisconSchedule === 'undefined' || !DisconSchedule.streets || !Object.keys(DisconSchedule.streets).length) return null;
    return JSON.stringify(DisconSchedule.streets);
    """

    static let housesJS = """
    if (typeof DisconSchedule === 'undefined' || !DisconSchedule.fact) return null;
    const data = await homeNum(city, street);
    return JSON.stringify(Object.fromEntries(Object.entries(data).map(([h, v]) => [h, v?.sub_type_reason ?? []])));
    """
}
