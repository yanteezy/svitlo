import Foundation

/// UI language, switchable at runtime from the popover. Stored in UserDefaults "language".
enum Lang: String {
    case uk, en

    // shortcut: plain global read by tr() from views and notification code; written only on the main thread.
    nonisolated(unsafe) static var current = Lang(rawValue: UserDefaults.standard.string(forKey: "language") ?? "") ?? .uk

    var locale: Locale { Locale(identifier: self == .en ? "en_US" : "uk_UA") }
}

/// The string for the current UI language.
func tr(_ uk: String, _ en: String) -> String { Lang.current == .en ? en : uk }
