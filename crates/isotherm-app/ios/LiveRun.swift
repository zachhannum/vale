// Starts, updates, and ends the Live Activity of a run. The Rust library
// calls these functions.

import ActivityKit
import Foundation

private var current: Activity<RunAttributes>?

@_silgen_name("isotherm_continue_from_activity")
private func continueFromActivity()

/// Connects the action "Continue" of the Live Activity to the run.
@_cdecl("isotherm_live_setup")
public func liveSetup() {
    ContinueRun.hook = { continueFromActivity() }
}

@_cdecl("isotherm_live_start")
public func liveStart(_ world: UnsafePointer<CChar>) -> Bool {
    let world = String(cString: world)
    // The activity of a paused run stays, and the next task takes it.
    if current == nil {
        current = Activity<RunAttributes>.activities.first {
            $0.activityState == .active || $0.activityState == .stale
        }
    }
    if let activity = current {
        if activity.attributes.world == world,
           activity.activityState == .active || activity.activityState == .stale {
            var state = activity.content.state
            state.state = 0
            (state.yearEnd, state.yearStart) = (nil, nil)
            Task { await activity.update(ActivityContent(state: state, staleDate: nil)) }
            return true
        }
        current = nil
        Task { await activity.end(nil, dismissalPolicy: .immediate) }
    }
    guard ActivityAuthorizationInfo().areActivitiesEnabled else { return false }
    let attributes = RunAttributes(world: world)
    let state = RunAttributes.ContentState(
        year: 0, meanC: 0, closeness: 0, yearPart: 0, yearEnd: nil, yearStart: nil,
        means: [], state: 0
    )
    do {
        current = try Activity.request(
            attributes: attributes,
            content: ActivityContent(state: state, staleDate: nil)
        )
        return true
    } catch {
        return false
    }
}

@_cdecl("isotherm_live_update")
public func liveUpdate(
    _ year: Int32,
    _ meanC: Double,
    _ closeness: Double,
    _ yearPart: Double,
    _ yearLeft: Double,
    _ means: UnsafePointer<Double>?,
    _ count: Int,
    _ state: Int32
) {
    guard let activity = current else { return }
    let last = activity.content.state
    var values = last.means
    var mean = last.meanC
    if let means, count > 0 {
        values = Array(UnsafeBufferPointer(start: means, count: count))
        mean = meanC
    }
    // The bar of the year fills by itself between two updates.
    var yearEnd: Date?
    var yearStart: Date?
    if yearLeft >= 0, yearPart < 1 {
        let now = Date()
        let total = yearLeft / max(1 - yearPart, 0.01)
        yearEnd = now.addingTimeInterval(yearLeft)
        yearStart = now.addingTimeInterval(-yearPart * total)
    }
    let next = RunAttributes.ContentState(
        year: max(Int(year), last.year),
        meanC: mean,
        closeness: state == 3 ? last.closeness : closeness,
        yearPart: state == 3 ? last.yearPart : yearPart,
        yearEnd: state == 0 ? yearEnd : nil,
        yearStart: state == 0 ? yearStart : nil,
        means: values,
        state: Int(state)
    )
    let content = ActivityContent(state: next, staleDate: nil)
    // A paused run keeps its activity, with the button "Continue".
    if state == 0 || state == 3 {
        Task { await activity.update(content) }
    } else {
        current = nil
        Task { await activity.end(content, dismissalPolicy: .default) }
    }
}
