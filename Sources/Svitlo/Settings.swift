import Foundation

/// The user's address and outage group. Nothing is hard-coded: the app asks on first launch.
struct Settings: Codable, Equatable {
    var city: String    // as DTEK spells it, e.g. "м. Бровари"
    var street: String  // e.g. "вул. Київська"
    var house: String
    var group: String   // UI form, e.g. "5.1"

    static let defaultsKey = "settings"

    /// DTEK's key for the group, e.g. "5.1" → "GPV5.1".
    var siteGroup: String { "GPV" + group }

    /// "GPV5.1" → "5.1".
    static func group(fromSite key: String) -> String {
        key.hasPrefix("GPV") ? String(key.dropFirst(3)) : key
    }

    static func isValidGroup(_ text: String) -> Bool {
        text.wholeMatch(of: /\d{1,2}\.\d{1,2}/) != nil
    }

    var isComplete: Bool {
        ![city, street, house].contains { $0.trimmingCharacters(in: .whitespaces).isEmpty } && Self.isValidGroup(group)
    }

    var addressLine: String { "\(city) · \(street), \(house)" }
    var shortAddress: String { "\(street), \(house)" }

    static func load(from defaults: UserDefaults = .standard) -> Settings? {
        defaults.data(forKey: defaultsKey).flatMap { try? JSONDecoder().decode(Settings.self, from: $0) }
    }

    func save(to defaults: UserDefaults = .standard) {
        defaults.set(try? JSONEncoder().encode(self), forKey: Self.defaultsKey)
    }
}
