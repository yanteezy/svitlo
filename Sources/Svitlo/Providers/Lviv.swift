import Foundation

/// Lvivoblenergo: the text schedule in `rawHtml` of the "Today" / "Tomorrow" menu items on api.loe.lviv.ua.
/// Formats after fastiuk/ukraine-energy-monitor (MIT).
///
/// ```
/// Графік погодинних відключень на 04.12.2026
/// Інформація станом на 20:50 03.12.2026
/// Група 1.1. Електроенергії немає з 11:00 до 14:30.
/// Група 4.2. Електроенергії немає з 10:00 до 12:00, з 21:00 до 22:30.
/// Група 1.2. Електроенергія є.
/// ```
/// Address lookup on power-api.loe.lviv.ua: `pw_cities?name=`, `pw_streets?city.id=&name=` (substring),
/// `pw_accounts?city.id=&street.id=` lists the street's consumers with `buildingName` and `chergGpv`.
struct LvivProvider: ScheduleProvider {
    static let api = "https://api.loe.lviv.ua/api"
    static let directory = "https://power-api.loe.lviv.ua/api"
    /// The two fixed menu items; the whole menu (with a multi-megabyte archive) is read only if they move.
    static let itemIDs = ["Today": 238, "Tomorrow": 256]

    var steps: [LookupStep] {
        [LookupStep(kind: .city, minQuery: 3), LookupStep(kind: .street, minQuery: 3), LookupStep(kind: .house)]
    }
    var groups: [String] { (1...6).flatMap { q in [1, 2].map { "\(q).\($0)" } } }

    struct Item: Decodable {
        let id: Int?
        let name: String?
        let rawHtml: String?
        let children: [Item]?
    }

    func options(_ net: Net, path: [Choice], query: String) async throws -> [Choice] {
        struct Named: Decodable {
            struct Otg: Decodable { let name: String? }
            let id: Int
            let name: String
            let otg: Otg?
        }
        switch path.count {
        case 0:
            let cities = try await net.json([Named].self, "\(Self.directory)/pw_cities", query: [("pagination", "false"), ("name", query)])
            return cities.map { c in
                let namesakes = cities.filter { $0.name == c.name }.count > 1
                return Choice(id: String(c.id), label: namesakes ? "\(c.name) (\(c.otg?.name ?? ""))" : c.name)
            }
        case 1:
            let streets = try await net.json([Named].self, "\(Self.directory)/pw_streets",
                                              query: [("pagination", "false"), ("city.id", path[0].id), ("name", query)])
            return streets.map { Choice(id: String($0.id), label: $0.name) }
        default:
            struct Account: Decodable { let buildingName: String?; let chergGpv: String? }
            // One row per consumer: ~2 MB for a long street.
            let rows = try await net.json([Account].self, "\(Self.directory)/pw_accounts",
                                          query: [("pagination", "false"), ("city.id", path[0].id), ("street.id", path[1].id)],
                                          maxBytes: 8 << 20)
            return Self.buildings(rows.map { ($0.buildingName ?? "", $0.chergGpv ?? "") })
        }
    }

    /// Buildings with their groups, the most common first ("Не входить" and other non-groups dropped).
    static func buildings(_ rows: [(building: String, group: String)]) -> [Choice] {
        var counts: [String: [String: Int]] = [:]
        for row in rows where !row.building.isEmpty {
            let group = row.group.trimmingCharacters(in: .whitespaces)
            counts[row.building, default: [:]][group, default: 0] += group.wholeMatch(of: /\d{1,2}\.\d{1,2}/) == nil ? 0 : 1
        }
        return counts.map { building, groups in
            Choice(id: building, label: building,
                   groups: groups.filter { $0.value > 0 }.sorted { ($1.value, $0.key) < ($0.value, $1.key) }.map(\.key))
        }
    }

    func fetch(_ net: Net, _ settings: Settings, now: Date) async throws -> Schedule {
        // Cloudflare caches these answers for up to 2 h; a unique query fetches a fresh copy.
        let fresh = [("_", String(Int(now.timeIntervalSince1970)))]
        var items: [Item] = []
        for (name, id) in Self.itemIDs.sorted(by: { $0.value < $1.value }) {
            let item = try? await net.json(Item.self, "\(Self.api)/menu_items/\(id)", query: fresh)
            guard let item, item.name == name else { items = []; break }
            items.append(item)
        }
        if items.isEmpty {
            struct Menu: Decodable { let type: String?; let menuItems: [Item]? }
            let menus = try await net.json([Menu].self, "\(Self.api)/menus", query: [("page", "1"), ("type", "photo-grafic")] + fresh,
                                           maxBytes: 8 << 20)
            items = (menus.first { $0.type == "photo-grafic" }?.menuItems ?? []).filter { $0.name == "Today" || $0.name == "Tomorrow" }
        }
        return try Self.parse(items.map { $0.rawHtml ?? "" }, group: settings.group, now: now)
    }

    /// Parses the `rawHtml` of each item (today, tomorrow); an empty one means not published yet.
    static func parse(_ htmls: [String], group: String, now: Date) throws -> Schedule {
        var days: [DaySchedule] = []
        var updated: [Date] = []
        var sawGroup = false
        for html in htmls where html.count <= 100_000 {
            let text = html.replacing(/<br\s*\/?>|<\/p>|<\/div>/, with: "\n").replacing(/<[^>]+>/, with: "")
                .replacingOccurrences(of: "&nbsp;", with: " ")
            guard let d = text.firstMatch(of: /на\s+(\d{1,2})\.(\d{1,2})\.(\d{4})/),
                  let date = Schedule.kyivDate("\(d.1).\(d.2).\(d.3)", format: "d.M.yyyy") else { continue }
            if let u = text.firstMatch(of: /станом\s+на\s+(\d{1,2}:\d{2})\s+(\d{1,2}\.\d{1,2}\.\d{4})/),
               let at = Schedule.kyivDate("\(u.1) \(u.2)", format: "H:mm d.M.yyyy") {
                updated.append(at)
            }
            let line = text.split(separator: "\n").first { line in
                line.firstMatch(of: /Груп[аи]\s+(\d{1,2})\s*\.\s*(\d{1,2})/).map { "\($0.1).\($0.2)" == group } ?? false
            }
            guard let line else { days.append(DaySchedule(date: date, status: .unknown)); continue }
            sawGroup = true
            let spans = line.matches(of: /з\s+(\d{1,2}:\d{2})\s+до\s+(\d{1,2}:\d{2})/).compactMap { m -> Interval? in
                guard let from = minutes(String(m.1)), let to = minutes(String(m.2)) else { return nil }
                return interval(date, from, to, .off)
            }
            if !spans.isEmpty {
                days.append(.withOutages(date, spans))
            } else if line.contains(/(?i)електроенергія\s+є|відключень\s+не/) {
                days.append(.withOutages(date, []))
            } else {
                days.append(DaySchedule(date: date, status: .unknown))
            }
        }
        guard !days.isEmpty else { throw ProviderError.format("LOE") }
        guard sawGroup else { throw ProviderError.groupNotFound(group) }
        return Schedule(days: days.sorted { $0.date < $1.date }, updatedAt: updated.max(), fetchedAt: now)
    }
}
