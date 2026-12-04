import Foundation

/// A region and the source of its schedule. Every provider returns the same `Schedule` model.
protocol ScheduleProvider: Sendable {
    /// Address lookup steps; empty when the source has none (the group is then picked from `groups`).
    var steps: [LookupStep] { get }
    /// Groups to pick by hand, when known in advance (no lookup, or the lookup failed).
    var groups: [String] { get }
    /// Options for the next step after `path` (the steps picked so far). Steps with `minQuery` > 0 are
    /// searched on the server by `query`; the others return the whole list and the form filters it.
    @MainActor func options(_ net: Net, path: [Choice], query: String) async throws -> [Choice]
    /// Groups of the picked house.
    @MainActor func houseGroups(_ net: Net, path: [Choice]) async throws -> [String]
    @MainActor func fetch(_ net: Net, _ settings: Settings, now: Date) async throws -> Schedule
    /// Whether `settings` hold everything `fetch` needs.
    func accepts(_ settings: Settings) -> Bool
}

extension ScheduleProvider {
    var groups: [String] { [] }
    @MainActor func houseGroups(_ net: Net, path: [Choice]) async throws -> [String] { path.last?.groups ?? [] }
    func accepts(_ settings: Settings) -> Bool { steps.isEmpty || !settings.house.trimmingCharacters(in: .whitespaces).isEmpty }
}

struct LookupStep: Equatable, Sendable {
    enum Kind: Sendable { case district, city, street, house }
    let kind: Kind
    var minQuery = 0

    var title: String {
        switch kind {
        case .district: tr("Район (філія)", "District")
        case .city: tr("Населений пункт", "Settlement")
        case .street: tr("Вулиця", "Street")
        case .house: tr("Будинок", "House")
        }
    }
}

/// One option of a lookup step. `groups` is filled when the source lists the house's groups right away.
struct Choice: Hashable, Sendable {
    let id: String
    let label: String
    var groups: [String] = []
}

enum ProviderError: Error, CustomStringConvertible {
    case blocked            // the page never produced its data (bot protection or no network)
    case hostNotAllowed(String)
    case http(Int)
    case tooLarge
    case format(String)     // the answer is not what the parser expects
    case groupNotFound(String)

    var description: String {
        switch self {
        case .blocked: tr("сторінка джерела не відкрилась", "the source page did not open")
        case .hostNotAllowed(let h): "host not allowed: \(h)"
        case .http(let code): "HTTP \(code)"
        case .tooLarge: tr("завелика відповідь", "response too large")
        case .format(let what): tr("незрозуміла відповідь: ", "unexpected answer: ") + what
        case .groupNotFound(let g): tr("групи \(g) немає в графіку джерела", "group \(g) is not in the source's schedule")
        }
    }
}

// MARK: - Regions

struct Region: Identifiable, Sendable {
    let id: String
    let nameUK, nameEN: String
    let sourceUK, sourceEN: String
    let provider: any ScheduleProvider
    /// City for sources without a city step (YASNO Kyiv).
    var city = ""

    var name: String { tr(nameUK, nameEN) }
    var source: String { tr(sourceUK, sourceEN) }
}

enum Regions {
    static let all: [Region] = [
        Region(id: "dtek-krem", nameUK: "Київська область", nameEN: "Kyiv oblast",
               sourceUK: "ДТЕК Київські регіональні електромережі", sourceEN: "DTEK Kyiv Regional Grids",
               provider: DTEKProvider(site: .krem)),
        Region(id: "dtek-kem", nameUK: "м. Київ", nameEN: "Kyiv city", sourceUK: "YASNO", sourceEN: "YASNO",
               provider: YasnoProvider(region: 25, dso: 902, hasCities: false), city: "м. Київ"),
        Region(id: "dtek-dnem", nameUK: "Дніпропетровська (ДТЕК)", nameEN: "Dnipropetrovsk (DTEK)",
               sourceUK: "YASNO", sourceEN: "YASNO", provider: YasnoProvider(region: 3, dso: 301, hasCities: true)),
        Region(id: "cek", nameUK: "Дніпропетровська (ЦЕК)", nameEN: "Dnipropetrovsk (CEK)",
               sourceUK: "YASNO", sourceEN: "YASNO", provider: YasnoProvider(region: 3, dso: 303, hasCities: true)),
        Region(id: "dtek-oem", nameUK: "Одеська", nameEN: "Odesa",
               sourceUK: "ДТЕК Одеські електромережі", sourceEN: "DTEK Odesa Grids", provider: DTEKProvider(site: .oem)),
        Region(id: "lviv", nameUK: "Львівська", nameEN: "Lviv",
               sourceUK: "Львівобленерго", sourceEN: "Lvivoblenergo", provider: LvivProvider()),
        Region(id: "mykolaiv", nameUK: "Миколаївська", nameEN: "Mykolaiv",
               sourceUK: "Миколаївобленерго", sourceEN: "Mykolaivoblenergo", provider: MykolaivProvider()),
        Region(id: "ternopil", nameUK: "Тернопільська", nameEN: "Ternopil",
               sourceUK: "Тернопільобленерго", sourceEN: "Ternopiloblenergo", provider: TernopilProvider()),
        Region(id: "ivano-frankivsk", nameUK: "Івано-Франківська", nameEN: "Ivano-Frankivsk",
               sourceUK: "Прикарпаттяобленерго", sourceEN: "Prykarpattiaoblenergo", provider: IvanoFrankivskProvider()),
    ]

    static func region(_ id: String) -> Region? { all.first { $0.id == id } }
    static func provider(_ id: String) -> (any ScheduleProvider)? { region(id)?.provider }

    /// The only hosts the app sends HTTP requests to (pages load in the web view: see DTEKSite).
    static let httpHosts: Set<String> = [
        "app.yasno.ua", "api.loe.lviv.ua", "power-api.loe.lviv.ua", "off.energy.mk.ua",
        "api-poweron.toe.com.ua", "be-svitlo.oe.if.ua",
    ]
}

// MARK: - Network

/// What providers may do on the network. `LiveNet` in the app; tests replay saved answers.
@MainActor
protocol Net: AnyObject {
    func get(_ url: String, query: [(String, String)], headers: [String: String], maxBytes: Int) async throws -> Data
    /// Runs `js` in the source's page (see DTEKScraperService) and returns the string it produces.
    func page(_ site: DTEKSite, js: String, arguments: [String: String], reload: Bool) async throws -> String
}

extension Net {
    func get(_ url: String, query: [(String, String)] = [], headers: [String: String] = [:], maxBytes: Int = 1 << 20) async throws -> Data {
        try await get(url, query: query, headers: headers, maxBytes: maxBytes)
    }

    func json<T: Decodable>(_ type: T.Type, _ url: String, query: [(String, String)] = [],
                            headers: [String: String] = [:], maxBytes: Int = 1 << 20) async throws -> T {
        let data = try await get(url, query: query, headers: headers, maxBytes: maxBytes)
        do { return try JSONDecoder().decode(T.self, from: data) } catch { throw ProviderError.format(String(describing: T.self)) }
    }
}

@MainActor
final class LiveNet: Net {
    private var scrapers: [String: DTEKScraperService] = [:]
    private let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpShouldSetCookies = false
        config.timeoutIntervalForRequest = 20
        config.timeoutIntervalForResource = 40
        return URLSession(configuration: config)
    }()

    func get(_ url: String, query: [(String, String)], headers: [String: String], maxBytes: Int) async throws -> Data {
        guard var comps = URLComponents(string: url), comps.scheme == "https", let host = comps.host,
              Regions.httpHosts.contains(host) else { throw ProviderError.hostNotAllowed(url) }
        if !query.isEmpty {
            comps.queryItems = query.map { URLQueryItem(name: $0.0, value: $0.1) }
            // URLComponents leaves "+" as is, and servers read it as a space ("…T12:00:00+00:00").
            comps.percentEncodedQuery = comps.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        }
        var request = URLRequest(url: comps.url!)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        headers.forEach { request.setValue($1, forHTTPHeaderField: $0) }
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse else { throw ProviderError.http(0) }
        // A redirect must not take us off the list either.
        guard let final = http.url?.host, Regions.httpHosts.contains(final) else { throw ProviderError.hostNotAllowed(http.url?.absoluteString ?? "") }
        guard http.statusCode == 200 else { throw ProviderError.http(http.statusCode) }
        // shortcut: the size is checked after download (URLSession has no streaming cap); fine at these sizes.
        guard data.count <= maxBytes else { throw ProviderError.tooLarge }
        return data
    }

    func page(_ site: DTEKSite, js: String, arguments: [String: String], reload: Bool) async throws -> String {
        let scraper = scrapers[site.host] ?? DTEKScraperService(site: site)
        scrapers[site.host] = scraper
        return try await scraper.evaluate(js, arguments: arguments, reload: reload)
    }
}

// MARK: - Helpers for parsers

/// Minutes from midnight in "07:45" or "7:45:00"; "24:00" is 1440.
func minutes(_ text: String) -> Int? {
    let parts = text.trimmingCharacters(in: .whitespaces).split(separator: ":")
    guard parts.count >= 2, let h = Int(parts[0]), let m = Int(parts[1]), (0...24).contains(h), (0..<60).contains(m) else { return nil }
    let total = h * 60 + m
    return total <= 1440 ? total : nil
}

/// Kyiv-time interval of `day` between two minute marks; an end before the start runs past midnight.
func interval(_ day: Date, _ from: Int, _ to: Int, _ status: SlotStatus) -> Interval {
    let end = to > from ? to : to + 1440
    let start = Schedule.at(day, minutes: from)
    let finish = end > 1440 ? Schedule.at(Schedule.kyiv.date(byAdding: .day, value: 1, to: day)!, minutes: end - 1440)
                            : Schedule.at(day, minutes: end)
    return Interval(start: start, end: finish, status: status)
}
