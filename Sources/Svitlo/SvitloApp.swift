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
        // Debug mode: `Svitlo --scrape` prints the raw DTEK JSON for the saved address once and exits.
        guard let settings = Settings.load() else {
            FileHandle.standardError.write(Data("scrape: no address saved yet, open the app first\n".utf8))
            exit(2)
        }
        let scraper = DTEKScraperService()
        Task {
            do {
                print(try await scraper.fetchRaw(settings))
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
