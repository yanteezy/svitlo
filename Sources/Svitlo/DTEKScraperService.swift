import WebKit

/// Loads the DTEK shutdowns page in an off-screen WKWebView (the site sits behind Incapsula,
/// so plain URLSession gets only a JS challenge) and reads data straight from the page's
/// `DisconSchedule` object.
///
/// The JS below is mirrored in windows/src-tauri/src/scraper.rs; keep them in sync.
@MainActor
final class DTEKScraperService {
    enum ScrapeError: Error {
        case blocked // Incapsula page or `DisconSchedule` never appeared
    }

    static let pageURL = URL(string: "https://www.dtek-krem.com.ua/ua/shutdowns")!

    private let attempts = 3
    private let pollSeconds = 20

    private lazy var webView: WKWebView = {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .default() // keep Incapsula cookies between launches
        config.applicationNameForUserAgent = "Version/18.0 Safari/605.1.15"
        return WKWebView(frame: CGRect(x: 0, y: 0, width: 1280, height: 900), configuration: config)
    }()
    private var pageLoaded = false

    /// Raw schedule JSON for the parser (`Schedule.parse`).
    func fetchRaw(_ settings: Settings) async throws -> String {
        try await evaluate(Self.extractJS, arguments: [
            "group": settings.siteGroup, "city": settings.city, "street": settings.street, "house": settings.house,
        ], reload: true)
    }

    /// Every settlement DTEK knows, with its streets: `[city: [street]]`.
    func fetchStreets() async throws -> [String: [String]] {
        let json = try await evaluate(Self.streetsJS, arguments: [:], reload: false)
        return try JSONDecoder().decode([String: [String]].self, from: Data(json.utf8))
    }

    /// Houses on a street with the groups DTEK assigns them: `[house: ["GPV5.1", …]]`.
    func fetchHouses(city: String, street: String) async throws -> [String: [String]] {
        let json = try await evaluate(Self.housesJS, arguments: ["city": city, "street": street], reload: false)
        return try JSONDecoder().decode([String: [String]].self, from: Data(json.utf8))
    }

    /// Runs `js` (body of an async function that returns a string, or null while the page isn't ready),
    /// loading the page first when needed. Polls once a second, up to `attempts` page loads.
    private func evaluate(_ js: String, arguments: [String: Any], reload: Bool) async throws -> String {
        if !reload, pageLoaded, let json = try? await run(js, arguments) {
            return json
        }
        for _ in 1...attempts {
            webView.load(URLRequest(url: Self.pageURL, cachePolicy: .reloadIgnoringLocalCacheData))
            // Poll instead of waiting for didFinish: the Incapsula challenge may reload the page itself.
            for _ in 0..<pollSeconds {
                try await Task.sleep(for: .seconds(1))
                if let json = try? await run(js, arguments) {
                    pageLoaded = true
                    return json
                }
            }
            try await Task.sleep(for: .seconds(3))
        }
        pageLoaded = false
        throw ScrapeError.blocked
    }

    private func run(_ js: String, _ arguments: [String: Any]) async throws -> String? {
        try await webView.callAsyncJavaScript(Self.homeNumJS + js, arguments: arguments, contentWorld: .page) as? String
    }

    /// Shared helper: the same POST the site's own address form makes.
    private static let homeNumJS = """
    async function homeNum(city, street) {
      const csrf = document.querySelector('[name="_csrf-dtek-krem"]')?.value ?? '';
      const body = new URLSearchParams({ method: 'getHomeNum', '_csrf-dtek-krem': csrf });
      [['city', city], ['street', street], ['updateFact', DisconSchedule.fact?.update ?? '']].forEach(([n, v], i) => {
        body.append(`data[${i}][name]`, n);
        body.append(`data[${i}][value]`, v);
      });
      const r = await fetch('/ua/ajax', { method: 'POST', body, headers: { 'X-Requested-With': 'XMLHttpRequest' } });
      return (await r.json()).data ?? {};
    }

    """

    private static let extractJS = """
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

    private static let streetsJS = """
    if (typeof DisconSchedule === 'undefined' || !DisconSchedule.streets || !Object.keys(DisconSchedule.streets).length) return null;
    return JSON.stringify(DisconSchedule.streets);
    """

    private static let housesJS = """
    if (typeof DisconSchedule === 'undefined' || !DisconSchedule.fact) return null;
    const data = await homeNum(city, street);
    return JSON.stringify(Object.fromEntries(Object.entries(data).map(([h, v]) => [h, v?.sub_type_reason ?? []])));
    """
}
