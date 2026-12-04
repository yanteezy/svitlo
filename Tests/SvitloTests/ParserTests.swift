import Foundation
import Testing
@testable import Svitlo

// Real payload captured from dtek-krem.com.ua on 2026-12-03 (Thursday). It holds only one group's
// schedule and no address; the tests below use a fictional address.
private let fixture = try! Data(contentsOf: URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().appendingPathComponent("../Fixtures/dtek-2026-12-03.json"))
private let today = Date(timeIntervalSince1970: 1796248800)
private func at(_ h: Int, _ m: Int = 0, day: Int = 0) -> Date {
    today.addingTimeInterval(TimeInterval(day * 86400 + h * 3600 + m * 60))
}

@Test func parsesTodayFactAndTomorrowForecast() throws {
    let s = try DTEKProvider.parse(fixture, group: "5.1")
    #expect(s.days.count == 2)
    #expect(s.days[0].date == today && !s.days[0].isForecast)
    #expect(s.days[1].date == at(0, day: 1) && s.days[1].isForecast)
    #expect(s.days.allSatisfy { $0.slots.count == 48 })
    #expect(s.updatedAt == Schedule.kyivDate("03.12.2026 16:32", format: "dd.MM.yyyy HH:mm"))
    #expect(s.houseGroups == ["5.1"])
    #expect(s.days[0].status == .scheduled)

    let slots = s.days[0].slots
    #expect(slots[0].start == today && slots[0].status == .off)   // "1": no
    #expect(slots[2].start == at(1) && slots[2].status == .on)    // "2": yes
    #expect(slots[34].status == .on && slots[35].status == .off)  // "18": second
    #expect(slots[35].start == at(17, 30))
}

@Test func parsesLiveOutage() throws {
    let o = try #require(try DTEKProvider.parse(fixture, group: "5.1").outage)
    #expect(o.start == at(17, 43) && o.end == at(21, 43))
}

@Test func currentAndNextInterval() throws {
    let s = try DTEKProvider.parse(fixture, group: "5.1")
    let afternoon = try #require(s.now(at(16)))
    #expect(afternoon.current.status == .on && afternoon.current.start == at(14))
    #expect(afternoon.next?.start == at(17, 30) && afternoon.next?.status == .off)

    let evening = try #require(s.now(at(19)))
    #expect(evening.current.status == .off && evening.current.start == at(17, 30))
    #expect(s.now(at(0, day: 3)) == nil)
}

@Test func outageSplitsAnOnInterval() {
    let s = Schedule(days: [.withOutages(today, [])], updatedAt: nil,
                     fetchedAt: today, outage: Outage(start: at(10, 15), end: at(11), kind: ""))
    #expect(s.timeline == [
        Interval(start: today, end: at(10, 15), status: .on),
        Interval(start: at(10, 15), end: at(11), status: .off),
        Interval(start: at(11), end: at(24), status: .on),
    ])
}

@Test func unknownCodeIsPossible() {
    #expect(DTEKProvider.halves("???") == (.possible, .possible))
    #expect(DTEKProvider.halves("mfirst") == (.possible, .on))
    #expect(DTEKProvider.group(fromSite: "GPV5.1") == "5.1")
}

@Test func countdownFormatting() {
    #expect(countdownText(45 * 60) == "45хв")
    #expect(countdownText(2 * 3600 + 15 * 60) == "2г 15хв")
    #expect(countdownText(3 * 3600) == "3г")
    #expect(countdownText(20) == "1хв")   // rounds up, never "0хв" while time remains
    #expect(countdownText(-5) == "0хв")
    #expect(hm(at(17, 43)) == "17:43")
}

@MainActor @Test func remindersBeforeNextOutage() throws {
    let s = try DTEKProvider.parse(fixture, group: "5.1")
    let r = NotificationManager.reminders(for: s, now: at(16))
    #expect(r.map(\.fire) == [at(17, 15), at(17, 25)])
    #expect(r.allSatisfy { $0.outageStart == at(17, 30) })
    #expect(NotificationManager.reminders(for: s, now: at(17, 20)).map(\.lead) == [5])
    // Already off until midnight, tomorrow is only a forecast: nothing to remind about.
    #expect(NotificationManager.reminders(for: s, now: at(19)).isEmpty)
}

@MainActor @Test func detectsScheduleChanges() throws {
    let old = try DTEKProvider.parse(fixture, group: "5.1")
    #expect(NotificationManager.changedDays(old: old, new: old).isEmpty)

    func with(_ days: [DaySchedule]) -> Schedule {
        Schedule(days: days, updatedAt: nil, fetchedAt: .now)
    }
    let extra = old.days[0].intervals.filter { $0.status != .on } + [Interval(start: at(5), end: at(5, 30), status: .off)]
    let edited = with([.withOutages(today, extra), old.days[1]])
    #expect(NotificationManager.changedDays(old: old, new: edited) == [today])

    let published = with([old.days[0], DaySchedule(date: old.days[1].date, status: .scheduled, intervals: old.days[1].intervals)])
    #expect(NotificationManager.changedDays(old: old, new: published) == [at(0, day: 1)])
}

@Test func midnightRollover() throws {
    let s = try DTEKProvider.parse(fixture, group: "5.1")
    #expect(s.day(0, from: at(23, 59))?.date == today)
    #expect(s.day(1, from: at(23, 59))?.date == at(0, day: 1))
    // After midnight the cached forecast becomes "today", and there is no "tomorrow" until the next fetch.
    #expect(s.day(0, from: at(0, 1, day: 1))?.date == at(0, day: 1))
    #expect(s.day(1, from: at(0, 1, day: 1)) == nil)
    // Off until midnight, then tomorrow's first slot: the countdown crosses the day boundary.
    let late = try #require(s.now(at(23, 59)))
    #expect(late.current.status == .off && late.current.end == at(0, day: 1))
    #expect(try #require(s.now(at(0, 1, day: 1))).current.start == at(0, day: 1))
}

@MainActor @Test func storeShowsCacheWithoutNetwork() throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("svitlo-cache-\(UUID()).json")
    defer { try? FileManager.default.removeItem(at: url) }
    let cached = try DTEKProvider.parse(fixture, group: "5.1")
    try JSONEncoder().encode(cached).write(to: url)
    let defaults = freshDefaults()
    sample.save(to: defaults)
    // No refresh is started, so this is exactly what the app shows offline at launch.
    #expect(ScheduleStore(cacheURL: url, defaults: defaults).schedule == cached)
    #expect(ScheduleStore(cacheURL: url.appendingPathExtension("missing"), defaults: defaults).schedule == nil)
    // Without an address the cache is ignored and the address screen is shown.
    #expect(ScheduleStore(cacheURL: url, defaults: freshDefaults()).schedule == nil)
}

// MARK: - Settings (fictional address)

private let sample = Settings(city: "м. Тестове", street: "вул. Вигадана", house: "1А", group: "3.2")

private func freshDefaults() -> UserDefaults {
    let name = "svitlo-tests-\(UUID())"
    let d = UserDefaults(suiteName: name)!
    d.removePersistentDomain(forName: name)
    return d
}

@Test func settingsRoundTrip() {
    let defaults = freshDefaults()
    #expect(Settings.load(from: defaults) == nil) // no built-in default address
    sample.save(to: defaults)
    #expect(Settings.load(from: defaults) == sample)
    #expect(sample.addressLine == "м. Тестове · вул. Вигадана, 1А")
}

@Test func groupFormat() {
    // Each source has its own labels: free-form, just short and non-empty.
    #expect(Settings.isValidGroup("5.1") && Settings.isValidGroup("60.1") && Settings.isValidGroup("7"))
    #expect(!Settings.isValidGroup("") && !Settings.isValidGroup("   ") && !Settings.isValidGroup(String(repeating: "1", count: 13)))
    #expect(sample.isComplete)
    #expect(!Settings(city: "м. Тестове", street: " ", house: " ", group: "3.2").isComplete)
    #expect(!Settings(region: "nowhere", city: "", street: "", house: "1", group: "3.2").isComplete)
    // No address lookup: the group alone is enough.
    #expect(Settings(region: "ivano-frankivsk", city: "", street: "", house: "", group: "4.2").isComplete)
    // Ternopil needs the source's city and street ids.
    #expect(!Settings(region: "ternopil", city: "м. Тестове", street: "вул. Вигадана", house: "1", group: "3.2").isComplete)
}

@Test func migratesSettingsWithoutRegion() throws {
    let old = #"{"city":"м. Тестове","street":"вул. Вигадана","house":"1А","group":"3.2"}"#
    let s = try JSONDecoder().decode(Settings.self, from: Data(old.utf8))
    #expect(s.region == "dtek-krem" && s.ids.isEmpty && s.district == "")
    #expect(s == sample)
}

@Test func outagesBecomeIntervals() {
    let day = DaySchedule.withOutages(today, [
        Interval(start: at(10), end: at(12), status: .possible),
        Interval(start: at(11), end: at(11, 15), status: .off),   // overlap: the worse status wins
        Interval(start: at(23), end: at(1, day: 1), status: .off), // runs past midnight: clipped
    ])
    #expect(day.status == .scheduled)
    #expect(day.intervals == [
        Interval(start: today, end: at(10), status: .on),
        Interval(start: at(10), end: at(11), status: .possible),
        Interval(start: at(11), end: at(11, 15), status: .off),
        Interval(start: at(11, 15), end: at(12), status: .possible),
        Interval(start: at(12), end: at(23), status: .on),
        Interval(start: at(23), end: at(24), status: .off),
    ])
    // A 15-minute outage marks its whole half-hour cell; exact bounds stay in `intervals`.
    #expect(day.slots[22].status == .off && day.slots[23].status == .possible)
    #expect(DaySchedule.withOutages(today, []).status == .noOutages)
}

@MainActor @Test func changingAddressDropsOldSchedule() throws {
    let defaults = freshDefaults()
    sample.save(to: defaults)
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("svitlo-cache-\(UUID()).json")
    defer { try? FileManager.default.removeItem(at: url) }
    try JSONEncoder().encode(try DTEKProvider.parse(fixture, group: "5.1")).write(to: url)

    let store = ScheduleStore(cacheURL: url, defaults: defaults)
    #expect(store.schedule != nil && store.settings == sample)

    let moved = Settings(city: "с. Інше", street: "вул. Нова", house: "7", group: "1.1")
    store.changeAddress(moved)
    #expect(store.schedule == nil)
    #expect(!FileManager.default.fileExists(atPath: url.path))
    #expect(Settings.load(from: defaults) == moved)
    #expect(ScheduleStore(cacheURL: url, defaults: defaults).schedule == nil)
}

@MainActor @Test func addressSuggestions() {
    let cities = ["м. Тестове", "с. Тестівка", "с. Нове Тестове", "м. Інше"]
    #expect(AddressForm.suggestions("тест", in: cities) == ["м. Тестове", "с. Тестівка", "с. Нове Тестове"])
    #expect(AddressForm.suggestions("м. Тестове", in: cities).isEmpty) // exact match: nothing to suggest
    #expect(AddressForm.suggestions("  ", in: cities).isEmpty)
}
