// The action "Continue" of the Live Activity of a paused run. The app and
// the widget extension both build this file. The system runs the intent in
// the process of the app.

import AppIntents
import Foundation

enum ContinueRun {
    /// Continues the run in a new background task. Only the app sets it,
    /// because only the app has the Rust library.
    static var hook: (() -> Void)?
}

@available(iOS 17.0, *)
struct ContinueRunIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Continue run"

    func perform() async throws -> some IntentResult {
        ContinueRun.hook?()
        return .result()
    }
}
