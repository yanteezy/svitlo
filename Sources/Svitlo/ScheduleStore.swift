import AppKit
import Observation
import ServiceManagement

/// App state: the user's address, last known schedule (cached on disk), periodic refresh from DTEK.
@MainActor
@Observable
final class ScheduleStore {
    private(set) var settings: Settings?
    private(set) var schedule: Schedule?
    private(set) var lastError: String?
    private(set) var isRefreshing = false
    /// Ticks so countdowns and the "now" highlight stay current.
    private(set) var clock = Date()
    private(set) var notificationsEnabled: Bool
    private(set) var launchAtLogin = SMAppService.mainApp.status == .enabled
    private(set) var language = Lang.current
    /// Hint when macOS needs the user to allow something in System Settings.
    private(set) var settingsNote: String?

    @ObservationIgnored private let scraper = DTEKScraperService()
    /// Separate web view for the address form, so it never races a schedule refresh.
    @ObservationIgnored private lazy var lookup = DTEKScraperService()
    @ObservationIgnored private let cacheURL: URL
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var timer: Timer?
    @ObservationIgnored private var clockTimer: Timer?
    @ObservationIgnored private var started = false

    static let refreshInterval: TimeInterval = 25 * 60

    init(cacheURL: URL = URL.applicationSupportDirectory.appending(path: "Svitlo/schedule.json"),
         defaults: UserDefaults = .standard) {
        self.cacheURL = cacheURL
        self.defaults = defaults
        settings = Settings.load(from: defaults)
        notificationsEnabled = defaults.bool(forKey: "notificationsEnabled")
        if settings != nil, let data = try? Data(contentsOf: cacheURL) {
            schedule = try? JSONDecoder().decode(Schedule.self, from: data)
        }
    }

    /// Offline store with fixed data, for `--snapshot` screenshots.
    static func preview(settings: Settings, schedule: Schedule, clock: Date) -> ScheduleStore {
        let store = ScheduleStore(cacheURL: URL(fileURLWithPath: "/dev/null"), defaults: UserDefaults(suiteName: "svitlo-preview")!)
        store.settings = settings
        store.schedule = schedule
        store.clock = clock
        store.notificationsEnabled = true
        store.launchAtLogin = true
        return store
    }

    func start() {
        started = true
        Task { await refresh() }
        timer = Timer.scheduledTimer(withTimeInterval: Self.refreshInterval, repeats: true) { [weak self] _ in
            Task { await self?.refresh() }
        }
        clockTimer = Timer.scheduledTimer(withTimeInterval: 15, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.clock = .now }
        }
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didWakeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.clock = .now
                await self?.refresh()
            }
        }
    }

    func refresh() async {
        guard let settings, !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }
        do {
            let raw = try await scraper.fetchRaw(settings)
            let fresh = try Schedule.parse(Data(raw.utf8))
            // The address may have changed while we were fetching.
            guard settings == self.settings else { return }
            let old = schedule
            schedule = fresh
            if notificationsEnabled { NotificationManager.scheduleDidUpdate(old: old, new: fresh, settings: settings) }
            lastError = nil
            try FileManager.default.createDirectory(at: cacheURL.deletingLastPathComponent(), withIntermediateDirectories: true)
            try JSONEncoder().encode(fresh).write(to: cacheURL, options: .atomic)
        } catch {
            // Keep the cached schedule; the UI shows its age.
            lastError = String(describing: error)
        }
    }

    /// Saves a new address and drops everything that belonged to the old one.
    func changeAddress(_ new: Settings) {
        new.save(to: defaults)
        settings = new
        schedule = nil
        lastError = nil
        try? FileManager.default.removeItem(at: cacheURL)
        if notificationsEnabled { NotificationManager.cancelAll() }
        if started { Task { await refresh() } }
    }

    func lookupStreets() async throws -> [String: [String]] {
        try await lookup.fetchStreets()
    }

    func lookupHouses(city: String, street: String) async throws -> [String: [String]] {
        try await lookup.fetchHouses(city: city, street: street)
    }

    func setNotifications(_ on: Bool) async {
        settingsNote = nil
        if on, !(await NotificationManager.requestPermission()) {
            settingsNote = tr("Дозвольте сповіщення для Svitlo: System Settings → Notifications", "Allow notifications for Svitlo: System Settings → Notifications")
            return
        }
        notificationsEnabled = on
        defaults.set(on, forKey: "notificationsEnabled")
        if on {
            if let schedule, let settings {
                NotificationManager.scheduleDidUpdate(old: nil, new: schedule, settings: settings)
            }
            NotificationManager.confirmEnabled() // after the reset above, or it would be removed
        } else {
            NotificationManager.cancelAll()
        }
    }

    func setLanguage(_ lang: Lang) {
        Lang.current = lang
        language = lang
        settingsNote = nil
        defaults.set(lang.rawValue, forKey: "language")
        // Pending reminders carry their text, so re-post them in the new language.
        if notificationsEnabled, let schedule, let settings {
            NotificationManager.scheduleDidUpdate(old: nil, new: schedule, settings: settings)
        }
    }

    func setLaunchAtLogin(_ on: Bool) {
        settingsNote = nil
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
        } catch {
            settingsNote = tr("Автозапуск: ", "Launch at login: ") + error.localizedDescription
        }
        let status = SMAppService.mainApp.status
        launchAtLogin = status == .enabled
        if status == .requiresApproval {
            settingsNote = tr("Дозвольте Svitlo: System Settings → General → Login Items", "Allow Svitlo: System Settings → General → Login Items")
        }
    }
}
