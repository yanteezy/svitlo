import SwiftUI

/// State of the address form: the region, what the user typed at each lookup step and the
/// source's options to suggest from.
@MainActor
@Observable
final class AddressForm {
    private(set) var region = ""
    private(set) var texts: [String] = []
    private(set) var picked: [Choice?] = []
    var group = ""
    private(set) var options: [Int: [Choice]] = [:]   // step → the source's options for the current path
    private(set) var houseGroups: [String] = []        // groups the source lists for the picked house
    private(set) var loading = false
    private(set) var lookupFailed = false

    var provider: (any ScheduleProvider)? { Regions.provider(region) }
    var steps: [LookupStep] { provider?.steps ?? [] }

    func load(_ settings: Settings) {
        setRegion(settings.region)
        for (i, step) in steps.enumerated() {
            let text = switch step.kind {
            case .district: settings.district
            case .city: settings.city
            case .street: settings.street
            case .house: settings.house
            }
            texts[i] = text
            picked[i] = settings.ids.count == steps.count ? Choice(id: settings.ids[i], label: text) : nil
        }
        group = settings.group
    }

    func setRegion(_ id: String) {
        guard id != region || texts.count != steps.count else { return }
        region = id
        texts = Array(repeating: "", count: steps.count)
        picked = Array(repeating: nil, count: steps.count)
        options = [:]
        houseGroups = []
        group = ""
        lookupFailed = false
    }

    /// The steps before `i` are all picked from the source's options.
    func pathReady(_ i: Int) -> Bool { picked.prefix(i).allSatisfy { $0 != nil } }

    func edit(_ i: Int, _ text: String) {
        texts[i] = text
        guard picked[i]?.label != text else { return }
        picked[i] = nil
        clear(after: i)
        // Typing an option in full counts as picking it.
        if let exact = options[i]?.first(where: { $0.label == text }) { pick(exact, at: i) }
    }

    func pick(_ choice: Choice, at i: Int) {
        texts[i] = choice.label
        picked[i] = choice
        clear(after: i)
    }

    private func clear(after i: Int) {
        for j in (i + 1)..<max(i + 1, steps.count) {
            texts[j] = ""
            picked[j] = nil
            options[j] = nil
        }
        houseGroups = []
    }

    /// Up to 6 options for step `i` containing what was typed, shortest first; none once one is picked.
    func suggestions(_ i: Int) -> [Choice] {
        guard picked.indices.contains(i), picked[i] == nil, let all = options[i] else { return [] }
        let q = texts[i].trimmingCharacters(in: .whitespaces).lowercased()
        guard !q.isEmpty else { return [] }
        return Array(all.filter { $0.label.lowercased().contains(q) }
            .sorted { ($0.label.count, $0.label) < ($1.label.count, $1.label) }
            .prefix(6))
    }

    static func suggestions(_ query: String, in options: some Collection<String>) -> [String] {
        let form = AddressForm()
        form.region = "test"
        form.texts = [query]
        form.picked = [nil]
        form.options = [0: options.map { Choice(id: $0, label: $0) }]
        return options.contains(query) ? [] : form.suggestions(0).map(\.label)
    }

    /// Fetches the options of step `i` once its path is picked (searchable steps: once enough is typed).
    func loadOptions(_ i: Int, net: Net) async {
        guard let provider, steps.indices.contains(i), pathReady(i), picked[i] == nil else { return }
        let step = steps[i], query = texts[i].trimmingCharacters(in: .whitespaces)
        if step.minQuery > 0 {
            guard query.count >= step.minQuery else { return }
            try? await Task.sleep(for: .milliseconds(400)) // let the user finish typing
            guard !Task.isCancelled else { return }
        } else if options[i] != nil {
            return
        }
        loading = true
        defer { loading = false }
        do {
            let found = try await provider.options(net, path: picked.prefix(i).compactMap { $0 }, query: query)
            guard !Task.isCancelled else { return }
            options[i] = found
            if let exact = found.first(where: { $0.label == texts[i] }) { pick(exact, at: i) }
        } catch {
            lookupFailed = true
        }
    }

    /// Groups of the picked house; fills the group when there is exactly one.
    func loadGroups(net: Net) async {
        guard let provider, !steps.isEmpty, pathReady(steps.count) else { return }
        do {
            houseGroups = try await provider.houseGroups(net, path: picked.compactMap { $0 })
            if houseGroups.count == 1 { group = houseGroups[0] }
        } catch {
            lookupFailed = true
        }
    }

    var settings: Settings {
        let trim = { (s: String) in s.trimmingCharacters(in: .whitespaces) }
        func text(_ kind: LookupStep.Kind) -> String {
            steps.firstIndex { $0.kind == kind }.map { trim(texts[$0]) } ?? ""
        }
        let city = text(.city).isEmpty ? Regions.region(region)?.city ?? "" : text(.city)
        let ids = pathReady(steps.count) ? picked.compactMap { $0?.id } : []
        return Settings(region: region, city: city, street: text(.street), house: text(.house), group: trim(group),
                        ids: ids, district: text(.district))
    }
}

/// First-launch and "Змінити адресу" screen: region, then the address steps of its source, then the group.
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
                Text(tr("Світло показуватиме графік відключень для цієї адреси.", "Svitlo will show the outage schedule for this address."))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            VStack(alignment: .leading, spacing: 10) {
                regionPicker
                ForEach(Array(form.steps.enumerated()), id: \.offset) { i, step in
                    field(i, step)
                }
                if form.region != "" { groupField }
            }
            .card()

            if form.loading {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(tr("Шукаю адреси в джерелі…", "Looking up addresses…"))
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            } else if form.lookupFailed {
                Text(tr("Не вдалося завантажити підказки. Введіть адресу й групу вручну.", "Couldn't load suggestions. Enter the address and group manually."))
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
        .task(id: form.region + "|" + form.texts.joined(separator: "|") + "|" + form.picked.map { $0?.id ?? "-" }.joined(separator: "|")) {
            for i in form.steps.indices { await form.loadOptions(i, net: store.lookupNet) }
            if form.houseGroups.isEmpty { await form.loadGroups(net: store.lookupNet) }
        }
    }

    private var regionPicker: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(tr("Область", "Region")).font(.caption).foregroundStyle(.secondary)
            Picker(tr("Область", "Region"), selection: Binding(get: { form.region }, set: { form.setRegion($0) })) {
                if form.region == "" { Text(tr("Виберіть…", "Choose…")).tag("") }
                ForEach(Regions.all) { Text($0.name).tag($0.id) }
            }
            .labelsHidden()
            .pickerStyle(.menu)
            if let region = Regions.region(form.region) {
                Text(tr("Джерело: ", "Source: ") + region.source).font(.caption2).foregroundStyle(.secondary)
            }
        }
    }

    private func field(_ i: Int, _ step: LookupStep) -> some View {
        let suggestions = form.suggestions(i)
        let prompt = step.minQuery > 0 ? tr("почніть вводити назву", "start typing the name") : ""
        return VStack(alignment: .leading, spacing: 4) {
            Text(step.title).font(.caption).foregroundStyle(.secondary)
            TextField(step.title, text: Binding(get: { form.texts[i] }, set: { form.edit(i, $0) }), prompt: Text(prompt))
                .textFieldStyle(.roundedBorder)
                .labelsHidden()
                .disabled(!form.pathReady(i) && !form.lookupFailed)
            if !suggestions.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(suggestions, id: \.self) { option in
                        Button {
                            form.pick(option, at: i)
                        } label: {
                            Text(option.label)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .padding(.vertical, 3)
                        .padding(.horizontal, 6)
                    }
                }
                .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 6))
                .accessibilityLabel(tr("Підказки: ", "Suggestions: ") + step.title)
            }
        }
    }

    /// Groups to offer as buttons: the house's, or the source's whole list when there is no lookup.
    private var groupChoices: [String] {
        if form.houseGroups.count > 1 { return form.houseGroups }
        if form.steps.isEmpty || form.lookupFailed { return form.provider?.groups ?? [] }
        return []
    }

    private var groupField: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(tr("Група (черга)", "Group (queue)")).font(.caption).foregroundStyle(.secondary)
            TextField(tr("Група", "Group"), text: $form.group, prompt: Text(tr("напр. 5.1", "e.g. 5.1")))
                .textFieldStyle(.roundedBorder)
                .labelsHidden()
                .frame(width: 90)
            if !groupChoices.isEmpty {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 6), spacing: 6) {
                    ForEach(groupChoices, id: \.self) { g in
                        if form.group == g {
                            Button(g) {}.buttonStyle(.borderedProminent).accessibilityAddTraits(.isSelected)
                        } else {
                            Button(g) { form.group = g }.buttonStyle(.bordered)
                        }
                    }
                }
            }
            Group {
                if form.houseGroups.count == 1 {
                    Text(tr("Визначено автоматично за даними джерела.", "Detected automatically from the source."))
                } else if form.houseGroups.count > 1 {
                    Text(tr("Джерело вказує для будинку кілька груп. Виберіть свою.", "The source lists several groups for this house. Pick yours."))
                } else if form.steps.isEmpty {
                    Text(tr("Це джерело не шукає за адресою: виберіть свою групу.", "This source has no address search: pick your group."))
                } else {
                    Text(tr("Група визначиться після вибору будинку.", "The group is filled in once you pick the house."))
                }
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}
