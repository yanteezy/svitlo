import SwiftUI

// MARK: - Shared formatting and tokens

/// "2г 15хв", "45хв", "3г". Rounds up so the label never shows "0хв" while time remains.
func countdownText(_ seconds: TimeInterval) -> String {
    let minutes = max(0, Int((seconds / 60).rounded(.up)))
    let h = minutes / 60, m = minutes % 60
    if h == 0 { return tr("\(m)хв", "\(m)m") }
    return m == 0 ? tr("\(h)г", "\(h)h") : tr("\(h)г \(m)хв", "\(h)h \(m)m")
}

func hm(_ date: Date) -> String {
    date.formatted(Date.VerbatimFormatStyle(
        format: "\(hour: .twoDigits(clock: .twentyFourHour, hourCycle: .zeroBased)):\(minute: .twoDigits)",
        timeZone: Schedule.kyiv.timeZone, calendar: Schedule.kyiv))
}

extension SlotStatus {
    var color: Color {
        switch self {
        case .on: .green
        case .off: .red
        case .possible: .yellow
        }
    }

    var symbol: String {
        switch self {
        case .on: "bolt.fill"
        case .off: "bolt.slash.fill"
        case .possible: "bolt.badge.clock"
        }
    }

    var title: String {
        switch self {
        case .on: tr("Зараз зі світлом", "Power is on")
        case .off: tr("Зараз без світла", "Power is off")
        case .possible: tr("Можливе відключення", "Possible outage")
        }
    }

    var legend: String {
        switch self {
        case .on: tr("Є світло", "On")
        case .off: tr("Немає", "Off")
        case .possible: tr("Можливо", "Possible")
        }
    }

    var spoken: String {
        switch self {
        case .on: tr("світло є", "power on")
        case .off: tr("світла немає", "power off")
        case .possible: tr("можливе відключення", "possible outage")
        }
    }
}

private struct SolidCardsKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// Off-screen rendering (`--snapshot`) can't draw glass or materials; use a plain fill there.
    var solidCards: Bool {
        get { self[SolidCardsKey.self] }
        set { self[SolidCardsKey.self] = newValue }
    }
}

private struct Card: ViewModifier {
    @Environment(\.solidCards) private var solid
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: 14)
        if solid {
            content.padding(12)
                .background(shape.fill(scheme == .dark ? Color.white.opacity(0.07) : Color.white.opacity(0.8)))
                .overlay(shape.strokeBorder(.primary.opacity(0.06)))
        } else if #available(macOS 26, *) {
            content.padding(12).glassEffect(.regular, in: shape)
        } else {
            content.padding(12).background(.ultraThinMaterial, in: shape)
        }
    }
}

extension View {
    /// Liquid Glass on macOS 26+, translucent material before that.
    func card() -> some View { modifier(Card()) }
}

// MARK: - Menu bar label

struct MenuBarLabel: View {
    let store: ScheduleStore

    var body: some View {
        let _ = store.language // countdown units follow the language
        if let now = store.schedule?.now(store.clock) {
            Image(systemName: now.current.status.symbol)
            Text(countdownText(now.current.end.timeIntervalSince(store.clock)))
                .monospacedDigit()
        } else {
            Image(systemName: "bolt.trianglebadge.exclamationmark")
        }
    }
}

/// Switches the UI between Ukrainian and English; shows the language it switches to.
struct LanguageButton: View {
    let store: ScheduleStore

    var body: some View {
        let other: Lang = store.language == .en ? .uk : .en
        Button(other == .en ? "EN" : "UA") { store.setLanguage(other) }
            .help(other == .en ? "Switch to English" : "Українською")
            .accessibilityLabel(other == .en ? "Switch to English" : "Перемкнути на українську")
    }
}

/// MenuBarExtra's window grows with its content but never shrinks back, so when a line goes away
/// (an outage ends, "Tomorrow" → "Today") an empty frame is left below. Fit the window to the content,
/// keeping its top edge under the menu bar.
private struct WindowFitter: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView { FitterView() }
    func updateNSView(_ view: NSView, context: Context) {}

    final class FitterView: NSView {
        override func setFrameSize(_ size: NSSize) {
            super.setFrameSize(size)
            fit()
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            fit()
        }

        private func fit() {
            DispatchQueue.main.async { [weak self] in
                guard let self, let window = self.window, self.bounds.height > 0 else { return }
                var frame = window.frame
                let extra = window.contentRect(forFrameRect: frame).height - self.bounds.height
                guard abs(extra) > 0.5 else { return }
                frame.size.height -= extra
                frame.origin.y += extra
                window.setFrame(frame, display: true)
            }
        }
    }
}

// MARK: - Popover

struct PopoverView: View {
    let store: ScheduleStore
    // shortcut: plain State value instead of @State, whose macro plugin ships only with Xcode, not Command Line Tools.
    private let tomorrow: State<Bool>
    private var showTomorrow: Bool { tomorrow.wrappedValue }
    private let editing = State(initialValue: false)
    private let form = State(initialValue: AddressForm())
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(store: ScheduleStore, showTomorrow: Bool = false) {
        self.store = store
        tomorrow = State(initialValue: showTomorrow)
    }

    var body: some View {
        Group {
            if let settings = store.settings, !editing.wrappedValue {
                schedulePane(settings)
            } else {
                AddressSetupView(
                    store: store,
                    form: form.wrappedValue,
                    onSave: { new in
                        store.changeAddress(new)
                        editing.wrappedValue = false
                    },
                    onCancel: store.settings == nil ? nil : { editing.wrappedValue = false }
                )
            }
        }
        .id(store.language) // re-render every tr() string after a language switch
        .padding(16)
        .frame(width: 360)
        .background(WindowFitter())
    }

    private func schedulePane(_ settings: Settings) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline) {
                Text("\(settings.addressLine) · \(tr("Група", "Group")) \(settings.group)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer()
                Button(tr("Змінити адресу", "Change address")) {
                    form.wrappedValue.load(settings)
                    editing.wrappedValue = true
                }
                .buttonStyle(.link)
                .font(.caption)
                LanguageButton(store: store)
                    .buttonStyle(.link)
                    .font(.caption)
            }
            if let warning = groupWarning(settings) {
                Label(warning, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.orange)
            }
            statusCard
            dayPicker
            toggles
            footer
        }
        .animation(reduceMotion ? nil : .smooth, value: store.schedule?.now(store.clock)?.current)
        .animation(reduceMotion ? nil : .smooth, value: showTomorrow)
    }

    private func groupWarning(_ settings: Settings) -> String? {
        guard let groups = store.schedule?.houseGroups, !groups.isEmpty,
              !groups.contains(settings.group) else { return nil }
        return tr("Джерело вказує для будинку іншу групу: ", "The source lists another group for this house: ") + groups.joined(separator: ", ")
    }

    // MARK: Status card

    @ViewBuilder private var statusCard: some View {
        if let schedule = store.schedule, let now = schedule.now(store.clock) {
            let current = now.current
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 12) {
                    Image(systemName: current.status.symbol)
                        .font(.system(size: 30, weight: .semibold))
                        .foregroundStyle(current.status.color)
                        .frame(width: 40)
                        .contentTransition(.symbolEffect(.replace))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(current.status.title).font(.title2.weight(.semibold))
                        Text(nextText(now.next, end: current.end))
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                ProgressView(
                    value: store.clock.timeIntervalSince(current.start),
                    total: current.end.timeIntervalSince(current.start)
                )
                .tint(current.status.color)
                .accessibilityLabel(tr("Минуло поточного проміжку", "Elapsed in current period"))
                HStack {
                    Text(hm(current.start))
                    Spacer()
                    Text(hm(current.end))
                }
                .font(.caption2)
                .foregroundStyle(.secondary)
                .monospacedDigit()
                if let outage = schedule.outage, outage.start <= store.clock, store.clock < outage.end {
                    Text(outage.kind)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        } else {
            VStack(alignment: .leading, spacing: 4) {
                Label(tr("Немає даних на зараз", "No data for now"), systemImage: "bolt.trianglebadge.exclamationmark")
                    .font(.headline)
                Text(emptyText)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        }
    }

    private var emptyText: String {
        if store.isRefreshing { return tr("Завантажую графік…", "Loading the schedule…") }
        guard let schedule = store.schedule else { return tr("Натисніть ↻, щоб завантажити графік.", "Press ↻ to load the schedule.") }
        return Self.dayMessage(schedule.day(0, from: store.clock)?.status)
    }

    /// What to say instead of the grid for a day without an hourly schedule.
    static func dayMessage(_ status: DayStatus?) -> String {
        switch status {
        case .emergency: tr("Екстрені відключення: графіки не діють.", "Emergency shutdowns: schedules do not apply.")
        case .noOutages: tr("Відключень не заплановано.", "No outages planned.")
        default: tr("Джерело ще не опублікувало графік на цей день.", "The source hasn't published a schedule for this day yet.")
        }
    }

    private func nextText(_ next: Interval?, end: Date) -> String {
        let left = countdownText(end.timeIntervalSince(store.clock))
        switch next?.status {
        case .off: return tr("Вимкнуть о \(hm(end)) · через \(left)", "Off at \(hm(end)) · in \(left)")
        case .on: return tr("Увімкнуть о \(hm(end)) · через \(left)", "On at \(hm(end)) · in \(left)")
        case .possible: return tr("Можливе відключення з \(hm(end)) · через \(left)", "Possible outage from \(hm(end)) · in \(left)")
        case nil: return tr("Даних після \(hm(end)) ще немає", "No data after \(hm(end)) yet")
        }
    }

    // MARK: Day timeline

    private var dayPicker: some View {
        VStack(alignment: .leading, spacing: 10) {
            Picker(tr("День", "Day"), selection: tomorrow.projectedValue) {
                Text(tr("Сьогодні", "Today")).tag(false)
                Text(tr("Завтра", "Tomorrow")).tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            if let day = store.schedule?.day(showTomorrow ? 1 : 0, from: store.clock), day.status == .scheduled || day.status == .noOutages {
                if day.isForecast {
                    Label(tr("Прогноз за тижневим графіком: точний ще не опубліковано", "Forecast from the weekly plan: the exact schedule isn't published yet"), systemImage: "info.circle")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                DayGrid(day: day, outage: store.schedule?.outage, now: store.clock)
                legend
            } else {
                Text(Self.dayMessage(store.schedule?.day(showTomorrow ? 1 : 0, from: store.clock)?.status))
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity, minHeight: 120)
            }
        }
        .card()
    }

    private var legend: some View {
        HStack(spacing: 14) {
            ForEach([SlotStatus.on, .off, .possible], id: \.self) { status in
                HStack(spacing: 5) {
                    SlotCell(status: status, isNow: false).frame(width: 12, height: 12)
                    Text(status.legend)
                }
            }
        }
        .font(.caption2)
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .combine)
    }

    // MARK: Toggles

    private var toggles: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Toggle(tr("Сповіщення", "Notifications"), isOn: Binding(
                    get: { store.notificationsEnabled },
                    set: { on in Task { await store.setNotifications(on) } }
                ))
                .help(tr("За 15 і 5 хв до відключення та коли змінюється графік", "15 and 5 min before an outage and when the schedule changes"))
                Spacer()
                Toggle(tr("Автозапуск", "Launch at login"), isOn: Binding(
                    get: { store.launchAtLogin },
                    set: { store.setLaunchAtLogin($0) }
                ))
                .help(tr("Запускати «Світло» при вході в систему", "Start Svitlo when you log in"))
            }
            .toggleStyle(.switch)
            .controlSize(.small)
            if let note = store.settingsNote {
                Text(note)
                    .font(.caption2)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 4)
    }

    // MARK: Footer

    private var footer: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                if let s = store.schedule {
                    sourceLine(s)
                    Text(tr("Перевірено ", "Checked ") + checkedText(s.fetchedAt))
                        .foregroundStyle(isStale(s) ? .orange : .secondary)
                }
                if let error = store.lastError {
                    Text(tr("Не вдалося оновити", "Update failed"))
                        .foregroundStyle(.orange)
                        .help(error)
                }
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
            Spacer()
            Button {
                Task { await store.refresh() }
            } label: {
                if store.isRefreshing {
                    ProgressView().controlSize(.small)
                } else {
                    Image(systemName: "arrow.clockwise")
                }
            }
            .disabled(store.isRefreshing)
            .keyboardShortcut("r")
            .help(tr("Оновити графік", "Refresh schedule"))
            .accessibilityLabel(tr("Оновити графік", "Refresh schedule"))
            Button(tr("Вийти", "Quit")) { NSApp.terminate(nil) }
                .keyboardShortcut("q")
        }
        .padding(.horizontal, 4)
    }

    /// Relative to the app's clock (not the wall clock), so it ticks with the countdown.
    private func checkedText(_ date: Date) -> String {
        let f = RelativeDateTimeFormatter()
        f.locale = Lang.current.locale
        f.dateTimeStyle = .named
        return f.localizedString(for: date, relativeTo: max(store.clock, date))
    }

    /// "YASNO", then "Оновлено 03.12.2026, 16:32", orange when the source hasn't changed it for over 72 h.
    @ViewBuilder private func sourceLine(_ s: Schedule) -> some View {
        let source = store.settings.flatMap { Regions.region($0.region)?.source } ?? ""
        Text(source)
        if let updated = s.updatedAt {
            let old = store.clock.timeIntervalSince(updated) > 72 * 3600
            Text(tr("Оновлено ", "Updated ") + updated.formatted(Date.FormatStyle(date: .numeric, time: .shortened, locale: Lang.current.locale, timeZone: Schedule.kyiv.timeZone))
                 + (old ? tr(" · можливо застарілий", " · may be outdated") : ""))
                .foregroundStyle(old ? .orange : .secondary)
        }
    }

    private func isStale(_ s: Schedule) -> Bool {
        store.clock.timeIntervalSince(s.fetchedAt) > 3 * 3600
    }
}

// MARK: - Grid

/// 4 rows × 6 hours, each hour split into two 30-minute cells.
struct DayGrid: View {
    let day: DaySchedule
    let outage: Outage?
    let now: Date

    var body: some View {
        Grid(horizontalSpacing: 6, verticalSpacing: 8) {
            ForEach(0..<4, id: \.self) { row in
                GridRow {
                    ForEach(0..<6, id: \.self) { col in
                        hour(row * 6 + col)
                    }
                }
            }
        }
    }

    private func hour(_ h: Int) -> some View {
        VStack(spacing: 3) {
            HStack(spacing: 2) {
                ForEach(0..<2, id: \.self) { half in
                    let slot = day.slots[h * 2 + half]
                    let status = effectiveStatus(slot)
                    SlotCell(status: status, isNow: slot.start <= now && now < slot.end)
                        .frame(height: 18)
                        .accessibilityLabel("\(hm(slot.start))–\(hm(slot.end)), \(status.spoken)")
                }
            }
            Text(String(format: "%02d", h))
                .font(.caption2)
                .foregroundStyle(.secondary)
                .monospacedDigit()
                .accessibilityHidden(true)
        }
    }

    /// The live outage wins over the planned status for any slot it touches.
    private func effectiveStatus(_ slot: PowerSlot) -> SlotStatus {
        if let o = outage, o.start < slot.end, o.end > slot.start { return .off }
        return slot.status
    }
}

struct SlotCell: View {
    let status: SlotStatus
    let isNow: Bool

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 3)
        shape
            .fill(status.color.opacity(status == .on ? 0.45 : 0.9))
            // Dashed edge marks "possible" without relying on colour alone.
            .overlay(status == .possible ? shape.strokeBorder(.primary.opacity(0.5), style: StrokeStyle(lineWidth: 1, dash: [2, 2])) : nil)
            .overlay(isNow ? shape.strokeBorder(.primary, lineWidth: 1.5) : nil)
    }
}
