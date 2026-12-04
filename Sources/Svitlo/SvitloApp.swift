import SwiftUI
import UserNotifications

@main
struct SvitloApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    var body: some Scene {
        MenuBarExtra {
            PopoverView(store: appDelegate.store)
        } label: {
            MenuBarLabel(store: appDelegate.store)
        }
        .menuBarExtraStyle(.window)
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    let store = ScheduleStore()

    func applicationDidFinishLaunching(_ notification: Notification) {
        let args = CommandLine.arguments
        if let i = args.firstIndex(of: "--snapshot"), args.indices.contains(i + 1) {
            exit(Snapshot.run(outputDir: args[i + 1], fixture: args.indices.contains(i + 2) ? args[i + 2] : nil))
        }
        guard args.contains("--scrape") else {
            UNUserNotificationCenter.current().delegate = self
            store.start()
            return
        }
        // Debug mode: `Svitlo --scrape` fetches the saved address's schedule once, prints it and exits.
        guard let settings = Settings.load(), let provider = Regions.provider(settings.region) else {
            FileHandle.standardError.write(Data("scrape: no address saved yet, open the app first\n".utf8))
            exit(2)
        }
        Task {
            do {
                let schedule = try await provider.fetch(LiveNet(), settings, now: .now)
                let enc = JSONEncoder()
                enc.outputFormatting = [.prettyPrinted, .sortedKeys]
                enc.dateEncodingStrategy = .iso8601
                print(String(decoding: try enc.encode(schedule), as: UTF8.self))
                exit(0)
            } catch {
                FileHandle.standardError.write(Data("scrape failed: \(error)\n".utf8))
                exit(1)
            }
        }
    }

    // Show banners even while the popover makes the app active.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .sound]
    }
}
