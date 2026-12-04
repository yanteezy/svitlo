import Foundation

/// The user's region, address and outage group. Nothing is hard-coded: the app asks on first launch.
struct Settings: Codable, Equatable {
    var region: String  // provider id, e.g. "dtek-krem" (see Regions)
    var city: String    // as the source spells it, e.g. "м. Бровари"; may be empty
    var street: String  // e.g. "вул. Київська"; may be empty when the source has no address lookup
    var house: String
    var group: String   // the source's own form: "5.1", "19.1", "60.1", "7"
    var ids: [String]   // source ids of the picked address steps, when the provider needs them to fetch
    var district = ""  // first lookup step of some sources (Mykolaiv); not shown in the address

    static let defaultsKey = "settings"
    static let defaultRegion = "dtek-krem"

    init(region: String = Settings.defaultRegion, city: String, street: String, house: String, group: String,
         ids: [String] = [], district: String = "") {
        self.region = region
        self.city = city
        self.street = street
        self.house = house
        self.group = group
        self.ids = ids
        self.district = district
    }

    /// Settings saved by 1.0 have no `region` or `ids`: they were all DTEK Kyiv Regional Grids.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        region = try c.decodeIfPresent(String.self, forKey: .region) ?? Self.defaultRegion
        city = try c.decode(String.self, forKey: .city)
        street = try c.decode(String.self, forKey: .street)
        house = try c.decode(String.self, forKey: .house)
        group = try c.decode(String.self, forKey: .group)
        ids = try c.decodeIfPresent([String].self, forKey: .ids) ?? []
        district = try c.decodeIfPresent(String.self, forKey: .district) ?? ""
    }

    /// Any non-empty short label; each source has its own scheme ("5.1", "60.1", "7").
    static func isValidGroup(_ text: String) -> Bool {
        let t = text.trimmingCharacters(in: .whitespaces)
        return !t.isEmpty && t.count <= 12
    }

    var isComplete: Bool {
        guard Self.isValidGroup(group), let provider = Regions.provider(region) else { return false }
        return provider.accepts(self)
    }

    var addressLine: String {
        let place = [street, house].filter { !$0.isEmpty }.joined(separator: ", ")
        return [city, place].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    var shortAddress: String {
        let place = [street, house].filter { !$0.isEmpty }.joined(separator: ", ")
        return place.isEmpty ? city : place
    }

    static func load(from defaults: UserDefaults = .standard) -> Settings? {
        defaults.data(forKey: defaultsKey).flatMap { try? JSONDecoder().decode(Settings.self, from: $0) }
    }

    func save(to defaults: UserDefaults = .standard) {
        defaults.set(try? JSONEncoder().encode(self), forKey: Self.defaultsKey)
    }
}
