import WebKit

/// A DTEK site whose shutdowns page holds the schedule in its `DisconSchedule` object.
struct DTEKSite: Sendable {
    let host: String

    static let krem = DTEKSite(host: "www.dtek-krem.com.ua")
    static let oem = DTEKSite(host: "www.dtek-oem.com.ua")

    var pageURL: URL { URL(string: "https://\(host)/ua/shutdowns")! }
}

/// Loads a DTEK shutdowns page in an off-screen WKWebView (the sites sit behind Incapsula,
/// so plain URLSession gets only a JS challenge) and runs scripts in it.
///
/// The JS here and in DTEKProvider is mirrored in windows/src-tauri/src/scraper.rs; keep them in sync.
@MainActor
final class DTEKScraperService {
    private let site: DTEKSite
    private let attempts = 3
    private let pollSeconds = 20

    init(site: DTEKSite) {
        self.site = site
    }

    private lazy var webView: WKWebView = {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .default() // keep Incapsula cookies between launches
        config.applicationNameForUserAgent = "Version/18.0 Safari/605.1.15"
        return WKWebView(frame: CGRect(x: 0, y: 0, width: 1280, height: 900), configuration: config)
    }()
    private var pageLoaded = false

    /// Runs `js` (body of an async function that returns a string, or null while the page isn't ready),
    /// loading the page first when needed. Polls once a second, up to `attempts` page loads.
    func evaluate(_ js: String, arguments: [String: String], reload: Bool) async throws -> String {
        if !reload, pageLoaded, let json = try? await run(js, arguments) {
            return json
        }
        for _ in 1...attempts {
            webView.load(URLRequest(url: site.pageURL, cachePolicy: .reloadIgnoringLocalCacheData))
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
        throw ProviderError.blocked
    }

    private func run(_ js: String, _ arguments: [String: String]) async throws -> String? {
        try await webView.callAsyncJavaScript(Self.homeNumJS + js, arguments: arguments, contentWorld: .page) as? String
    }

    /// Shared helper: the same POST the site's own address form makes. The CSRF field is named
    /// after the site ("_csrf-dtek-krem", "_csrf-dtek-oem"); the page announces it in a meta tag.
    static let homeNumJS = """
    async function homeNum(city, street) {
      const param = document.querySelector('meta[name="csrf-param"]')?.content || document.querySelector('input[name^="_csrf"]')?.name || '';
      const csrf = document.querySelector(`input[name="${param}"]`)?.value || document.querySelector('meta[name="csrf-token"]')?.content || '';
      const body = new URLSearchParams({ method: 'getHomeNum', [param]: csrf });
      [['city', city], ['street', street], ['updateFact', DisconSchedule.fact?.update ?? '']].forEach(([n, v], i) => {
        body.append(`data[${i}][name]`, n);
        body.append(`data[${i}][value]`, v);
      });
      const r = await fetch('/ua/ajax', { method: 'POST', body, headers: { 'X-Requested-With': 'XMLHttpRequest' } });
      return (await r.json()).data ?? {};
    }

    """
}
