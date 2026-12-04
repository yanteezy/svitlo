import SwiftUI

/// `Svitlo --snapshot <dir> [fixture.json]`: renders README screenshots offline from the test
/// fixture with a fixed "now" and a fictional address. No network, no windows.
@MainActor
enum Snapshot {
    static func run(outputDir: String, fixture: String?) -> Int32 {
        let fixtureURL = URL(fileURLWithPath: fixture ?? "Tests/Fixtures/dtek-2026-12-03.json")
        guard let data = try? Data(contentsOf: fixtureURL),
              let clock = Optional(Date(timeIntervalSince1970: 1796248800 + 15 * 3600 + 20 * 60)), // 15:20 Kyiv
              let schedule = try? DTEKProvider.parse(data, group: "5.1", fetchedAt: clock.addingTimeInterval(-120)) else {
            FileHandle.standardError.write(Data("snapshot: cannot read \(fixtureURL.path)\n".utf8))
            return 1
        }
        let settings = Settings(city: "м. Ірпінь", street: "вул. Садова", house: "1", group: "5.1")
        Lang.current = .uk // README shots are Ukrainian whatever the app is set to
        let store = ScheduleStore.preview(settings: settings, schedule: schedule, clock: clock)
        let dir = URL(fileURLWithPath: outputDir)
        NSApp.activate(ignoringOtherApps: true) // AppKit draws switches and progress in their active colours only then
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try save(framed(PopoverView(store: store), .light), dir, "popover-light.png")
            try save(framed(PopoverView(store: store), .dark), dir, "popover-dark.png")
            try save(framed(PopoverView(store: store, showTomorrow: true), .light), dir, "tomorrow.png")
            try save(menuBar(store), dir, "menubar.png")
            try save(notification(settings), dir, "notification.png")
            // Address form for a source without address search: no lookups, so still no network.
            let form = AddressForm()
            form.load(Settings(region: "ivano-frankivsk", city: "", street: "", house: "", group: "4.2"))
            try save(framed(AddressSetupView(store: store, form: form, onSave: { _ in }, onCancel: {}).padding(16).frame(width: 360), .light),
                     dir, "setup.png")
            Lang.current = .en
            let english = ScheduleStore.preview(settings: settings, schedule: schedule, clock: clock)
            try save(framed(PopoverView(store: english), .light), dir, "popover-en.png")
        } catch {
            FileHandle.standardError.write(Data("snapshot: \(error)\n".utf8))
            return 1
        }
        print("screenshots written to \(dir.path)")
        return 0
    }

    /// Draws the view in an off-screen window (ImageRenderer can't draw AppKit controls) at 2x.
    private static func save(_ view: some View, _ dir: URL, _ name: String) throws {
        let host = NSHostingView(rootView: view)
        host.frame = CGRect(origin: .zero, size: host.fittingSize)
        let window = KeyWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
        window.contentView = host
        host.layoutSubtreeIfNeeded()
        let size = host.bounds.size
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width * 2), pixelsHigh: Int(size.height * 2),
                                         bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                         colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else {
            throw CocoaError(.fileWriteUnknown)
        }
        rep.size = size
        host.cacheDisplay(in: host.bounds, to: rep)
        guard let png = rep.representation(using: .png, properties: [:]) else { throw CocoaError(.fileWriteUnknown) }
        try png.write(to: dir.appendingPathComponent(name))
    }

    private static func wallpaper(_ scheme: ColorScheme) -> LinearGradient {
        scheme == .dark
            ? LinearGradient(colors: [Color(red: 0.10, green: 0.12, blue: 0.24), Color(red: 0.20, green: 0.10, blue: 0.26)], startPoint: .topLeading, endPoint: .bottomTrailing)
            : LinearGradient(colors: [Color(red: 0.62, green: 0.78, blue: 0.98), Color(red: 0.86, green: 0.80, blue: 0.97)], startPoint: .topLeading, endPoint: .bottomTrailing)
    }

    /// The popover as it sits on screen: rounded window over a wallpaper.
    private static func framed(_ content: some View, _ scheme: ColorScheme) -> some View {
        content
            .background(RoundedRectangle(cornerRadius: 18).fill(scheme == .dark ? Color(white: 0.15) : Color(white: 0.96)))
            .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(.primary.opacity(0.08)))
            .shadow(color: .black.opacity(0.25), radius: 18, y: 8)
            .padding(32)
            .background(wallpaper(scheme))
            .environment(\.colorScheme, scheme)
            .environment(\.solidCards, true)
    }

    private static func menuBar(_ store: ScheduleStore) -> some View {
        HStack(spacing: 18) {
            Spacer()
            HStack(spacing: 4) { MenuBarLabel(store: store) }
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(.white.opacity(0.25), in: Capsule())
            Image(systemName: "wifi")
            Image(systemName: "battery.75percent")
            Text("Чт 3 груд.  15:20").monospacedDigit()
        }
        .font(.system(size: 13, weight: .medium))
        .foregroundStyle(.white)
        .padding(.horizontal, 16)
        .frame(width: 520, height: 30)
        .background(Color(red: 0.20, green: 0.32, blue: 0.55))
        .environment(\.colorScheme, .dark)
    }

    /// Mock of the macOS banner with the real reminder texts.
    private static func notification(_ settings: Settings) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Image(nsImage: NSImage(contentsOfFile: "Resources/AppIcon.icns") ?? NSImage())
                .resizable()
                .frame(width: 36, height: 36)
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text("Світло вимкнуть через 15 хв").font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Text("зараз").font(.system(size: 11)).foregroundStyle(.secondary)
                }
                Text("О 17:30 · \(settings.shortAddress) · група \(settings.group)").font(.system(size: 13))
            }
        }
        .padding(12)
        .frame(width: 360)
        .background(RoundedRectangle(cornerRadius: 16).fill(Color(white: 0.97)))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(.black.opacity(0.08)))
        .shadow(color: .black.opacity(0.2), radius: 14, y: 6)
        .padding(28)
        .background(wallpaper(.light))
        .environment(\.colorScheme, .light)
    }
}

/// Draws controls in their active (key window) look although it is never on screen.
private final class KeyWindow: NSWindow {
    override var isKeyWindow: Bool { true }
    override var canBecomeKey: Bool { true }
}
