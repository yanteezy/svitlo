import Foundation
import Testing
@testable import Svitlo

// Real answers of each source captured on 2026-12-04 (Friday) by Tests/Fixtures/*-2026-12-04.json.
// They are per-group schedules: no addresses or personal data.
private func fixture(_ name: String) -> Data {
    try! Data(contentsOf: URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../Fixtures/\(name)-2026-12-04.json"))
}
private let dec4 = Date(timeIntervalSince1970: 1796248800 + 86400) // 00:00 Kyiv
private let fetched = dec4.addingTimeInterval(3 * 3600)

/// Kyiv time on 4 December; 24:00 is the next midnight.
private func t(_ h: Int, _ m: Int = 0) -> Date { dec4.addingTimeInterval(TimeInterval(h * 3600 + m * 60)) }
private func on(_ a: Date, _ b: Date) -> Interval { Interval(start: a, end: b, status: .on) }
private func off(_ a: Date, _ b: Date) -> Interval { Interval(start: a, end: b, status: .off) }
private func maybe(_ a: Date, _ b: Date) -> Interval { Interval(start: a, end: b, status: .possible) }

@Test func yasnoKyiv() throws {
    let s = try YasnoProvider.parse(fixture("yasno-kem"), group: "1.1", fetchedAt: fetched)
    #expect(s.days.count == 2)
    #expect(s.days[0].date == dec4 && s.days[0].status == .scheduled)
    #expect(s.days[0].intervals == [on(t(0), t(5)), off(t(5), t(9, 30)), on(t(9, 30), t(13)), off(t(13), t(20)), on(t(20), t(24))])
    // "WaitingForSchedule": tomorrow isn't published yet.
    #expect(s.days[1].date == t(24) && s.days[1].status == .unknown && s.days[1].intervals.isEmpty)
    #expect(s.updatedAt == Schedule.isoDate("2026-12-03T21:00:01+00:00"))
    #expect(throws: ProviderError.self) { try YasnoProvider.parse(fixture("yasno-kem"), group: "99.9") }
}

@Test func yasnoDniproAndCek() throws {
    for (name, groups) in [("yasno-dnem", 18), ("yasno-cek", 12)] {
        let all = try JSONSerialization.jsonObject(with: fixture(name)) as! [String: Any]
        #expect(all.count == groups)
        for group in all.keys {
            let s = try YasnoProvider.parse(fixture(name), group: group)
            #expect(s.days[0].date == dec4 && s.days[0].status == .scheduled)
            #expect(s.days[0].intervals.first?.start == t(0) && s.days[0].intervals.last?.end == t(24))
        }
    }
}

@Test func yasnoDayStatuses() throws {
    let json = #"""
    {"7": {"today": {"slots": [], "date": "2026-12-04T00:00:00+02:00", "status": "EmergencyShutdowns"},
           "tomorrow": {"slots": [], "date": "2026-12-05T00:00:00+02:00", "status": "NoOutages"}}}
    """#
    let s = try YasnoProvider.parse(Data(json.utf8), group: "7")
    #expect(s.days.map(\.status) == [.emergency, .noOutages])
    #expect(s.updatedAt == nil)
    // Emergency day has no intervals: no countdown, no reminders.
    #expect(s.now(t(12)) == nil)
}

@Test func lviv() throws {
    func html(_ name: String) -> String {
        (try! JSONSerialization.jsonObject(with: fixture(name)) as! [String: Any])["rawHtml"] as? String ?? ""
    }
    let pages = [html("loe-today"), html("loe-tomorrow")] // tomorrow's item is still empty
    let s = try LvivProvider.parse(pages, group: "3.2", now: fetched)
    #expect(s.days.count == 1)
    #expect(s.days[0].date == dec4)
    #expect(s.days[0].intervals == [on(t(0), t(11)), off(t(11), t(14, 30)), on(t(14, 30), t(24))])
    #expect(s.updatedAt == Schedule.kyivDate("20:50 03.12.2026", format: "HH:mm dd.MM.yyyy"))
    #expect(throws: ProviderError.self) { try LvivProvider.parse(pages, group: "9.9", now: fetched) }
}

@Test func lvivBuildingGroups() {
    let rows = [("1", "3.2"), ("1", "3.2"), ("1", "4.1"), ("2А", "Не входить"), ("2А", "1.1")]
    let choices = LvivProvider.buildings(rows).sorted { $0.label < $1.label }
    #expect(choices.map(\.label) == ["1", "2А"])
    #expect(choices[0].groups == ["3.2", "4.1"]) // most accounts first
    #expect(choices[1].groups == ["1.1"])
}

@Test func mykolaiv() throws {
    let s = try MykolaivProvider.parse(queues: fixture("mk-queues"), series: fixture("mk-series"), active: fixture("mk-active"),
                                       group: "2.1", now: fetched)
    #expect(s.days.count == 1 && s.days[0].date == dec4)
    #expect(s.days[0].intervals == [
        on(t(0), t(5, 30)), maybe(t(5, 30), t(6)), off(t(6), t(8, 30)), maybe(t(8, 30), t(9)),
        on(t(9), t(16)), maybe(t(16), t(16, 30)), off(t(16, 30), t(19)), maybe(t(19), t(19, 30)),
        on(t(19, 30), t(23)), maybe(t(23), t(23, 30)), off(t(23, 30), t(24)),
    ])
    #expect(s.updatedAt == Schedule.isoDate("2026-12-03T21:44:11Z"))
    #expect(throws: ProviderError.self) {
        try MykolaivProvider.parse(queues: fixture("mk-queues"), series: fixture("mk-series"), active: fixture("mk-active"), group: "9.9", now: fetched)
    }
}

@Test func ternopil() throws {
    let s = try TernopilProvider.parse(fixture("toe"), group: "3.2", now: fetched)
    #expect(s.days.count == 1 && s.days[0].date == dec4)
    #expect(s.days[0].intervals == [on(t(0), t(17, 30)), maybe(t(17, 30), t(18)), off(t(18), t(21)), maybe(t(21), t(21, 30)), on(t(21, 30), t(24))])
    #expect(s.updatedAt == Schedule.isoDate("2026-12-03T21:49:52Z"))
    // Nothing published: an "unknown" today, not an error.
    let empty = try TernopilProvider.parse(Data(#"{"hydra:member": []}"#.utf8), group: "3.2", now: fetched)
    #expect(empty.days.map(\.status) == [.unknown])
}

@Test func ivanoFrankivsk() throws {
    let s = try IvanoFrankivskProvider.parse(fixture("if-1.1"), group: "1.1", now: fetched)
    #expect(s.days.count == 1 && s.days[0].date == dec4)
    #expect(s.days[0].intervals == [on(t(0), t(18, 30)), off(t(18, 30), t(21)), on(t(21), t(24))])
    #expect(s.updatedAt == Schedule.kyivDate("03.12.2026 21:09", format: "dd.MM.yyyy HH:mm"))
    #expect(try IvanoFrankivskProvider.parse(fixture("if-1.1"), group: "6.2", now: fetched).days.map(\.status) == [.unknown])
}

@Test func everyRegionHasAProvider() {
    #expect(Regions.all.count == 9)
    #expect(Set(Regions.all.map(\.id)).count == Regions.all.count)
    #expect(Regions.provider(Settings.defaultRegion) is DTEKProvider)
    #expect(Regions.all.allSatisfy { !$0.nameUK.isEmpty && !$0.nameEN.isEmpty && !$0.sourceUK.isEmpty })
}
