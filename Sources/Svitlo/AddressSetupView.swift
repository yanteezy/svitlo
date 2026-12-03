import SwiftUI

/// State of the address form: what the user typed plus DTEK's lists to suggest from.
@MainActor
@Observable
final class AddressForm {
    var city = ""
    var street = ""
    var house = ""
    var group = ""
    private(set) var streets: [String: [String]] = [:]  // city → streets
    private(set) var houses: [String: [String]] = [:]   // house → ["GPV5.1", …]
    private(set) var isLoading = false
    private(set) var lookupFailed = false
    @ObservationIgnored private var housesKey = ""

    func load(_ settings: Settings) {
        city = settings.city
        street = settings.street
        house = settings.house
        group = settings.group
    }

    var settings: Settings {
        let trim = { (s: String) in s.trimmingCharacters(in: .whitespaces) }
        return Settings(city: trim(city), street: trim(street), house: trim(house), group: trim(group))
    }

    var citySuggestions: [String] { Self.suggestions(city, in: streets.keys) }
    var streetSuggestions: [String] { Self.suggestions(street, in: streets[city] ?? []) }
    var houseSuggestions: [String] { Self.suggestions(house, in: houses.keys) }
    /// Groups DTEK lists for the typed house, in UI form ("5.1").
    var houseGroups: [String] { (houses[house] ?? []).map(Settings.group(fromSite:)) }

    /// Up to 6 options containing `query`, shortest first; none once the field matches an option exactly.
    static func suggestions(_ query: String, in options: some Collection<String>) -> [String] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        guard !q.isEmpty, !options.contains(query) else { return [] }
        return Array(options.filter { $0.lowercased().contains(q) }
            .sorted { ($0.count, $0) < ($1.count, $1) }
            .prefix(6))
    }

    /// Fills the group when DTEK knows exactly one for the house.
    func autoGroup() {
        if houseGroups.count == 1 { group = houseGroups[0] }
    }

    func loadStreets(_ store: ScheduleStore) async {
        guard streets.isEmpty else { return }
        isLoading = true
        defer { isLoading = false }
        do { streets = try await store.lookupStreets() } catch { lookupFailed = true }
    }

    func loadHouses(_ store: ScheduleStore) async {
        let key = city + "\n" + street
        guard key != housesKey, streets[city]?.contains(street) == true else { return }
        isLoading = true
        defer { isLoading = false }
        do {
            houses = try await store.lookupHouses(city: city, street: street)
            housesKey = key
            autoGroup()
        } catch {
            lookupFailed = true
        }
    }
}

/// First-launch and "Змінити адресу" screen.
struct AddressSetupView: View {
    let store: ScheduleStore
    @Bindable var form: AddressForm
    let onSave: (Settings) -> Void
    let onCancel: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(tr("Вкажіть адресу", "Enter your address")).font(.title2.weight(.semibold))
                    Spacer()
                    LanguageButton(store: store)
                }
                Text(tr("Світло показуватиме графік відключень ДТЕК Київських регіональних електромереж для цієї адреси.", "Svitlo will show the DTEK Kyiv Regional Grids outage schedule for this address."))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            VStack(alignment: .leading, spacing: 10) {
                field(tr("Населений пункт", "Settlement"), prompt: tr("напр. м. Бровари", "e.g. м. Бровари"), text: $form.city, suggestions: form.citySuggestions)
                field(tr("Вулиця", "Street"), prompt: tr("напр. вул. Київська", "e.g. вул. Київська"), text: $form.street, suggestions: form.streetSuggestions)
                field(tr("Будинок", "House"), prompt: tr("напр. 12", "e.g. 12"), text: $form.house, suggestions: form.houseSuggestions)
                groupField
            }
            .card()

            if form.isLoading {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(tr("Завантажую адреси з сайту ДТЕК…", "Loading addresses from DTEK…"))
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            } else if form.lookupFailed {
                Text(tr("Не вдалося завантажити підказки з сайту ДТЕК. Введіть адресу вручну.", "Couldn't load suggestions from DTEK. Enter the address manually."))
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack {
                if let onCancel {
                    Button(tr("Скасувати", "Cancel"), action: onCancel)
                }
                Spacer()
                Button(tr("Зберегти", "Save")) { onSave(form.settings) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!form.settings.isComplete)
            }
        }
        .task { await form.loadStreets(store) }
        .task(id: form.city + "\n" + form.street) { await form.loadHouses(store) }
        .onChange(of: form.house) { form.autoGroup() }
    }

    private func field(_ title: String, prompt: String, text: Binding<String>, suggestions: [String]) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.caption).foregroundStyle(.secondary)
            TextField(title, text: text, prompt: Text(prompt))
                .textFieldStyle(.roundedBorder)
                .labelsHidden()
            if !suggestions.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(suggestions, id: \.self) { option in
                        Button {
                            text.wrappedValue = option
                        } label: {
                            Text(option)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .padding(.vertical, 3)
                        .padding(.horizontal, 6)
                    }
                }
                .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 6))
                .accessibilityLabel(tr("Підказки: ", "Suggestions: ") + title)
            }
        }
    }

    private var groupField: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(tr("Група (черга)", "Group (queue)")).font(.caption).foregroundStyle(.secondary)
            HStack {
                TextField(tr("Група", "Group"), text: $form.group, prompt: Text(tr("напр. 5.1", "e.g. 5.1")))
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    .frame(width: 90)
                if form.houseGroups.count > 1 {
                    ForEach(form.houseGroups, id: \.self) { g in
                        Button(g) { form.group = g }
                    }
                }
            }
            Group {
                switch form.houseGroups.count {
                case 1: Text(tr("Визначено автоматично за даними ДТЕК.", "Detected automatically from DTEK data."))
                case 2...: Text(tr("ДТЕК вказує для будинку кілька груп. Виберіть свою.", "DTEK lists several groups for this house. Pick yours."))
                default:
                    // LocalizedStringKey so the Markdown link stays clickable.
                    Text(LocalizedStringKey(tr("Групу видно на [dtek-krem.com.ua/ua/shutdowns](https://www.dtek-krem.com.ua/ua/shutdowns) після введення адреси.", "Your group is shown on [dtek-krem.com.ua/ua/shutdowns](https://www.dtek-krem.com.ua/ua/shutdowns) after you enter the address.")))
                }
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}
