// Starts, updates, and ends the Live Activity of a run. The Rust library
// calls these functions.

import ActivityKit
import Foundation

private var current: Activity<RunAttributes>?

@_cdecl("isotherm_live_start")
public func liveStart(_ world: UnsafePointer<CChar>) -> Bool {
    guard ActivityAuthorizationInfo().areActivitiesEnabled else { return false }
    let attributes = RunAttributes(world: String(cString: world))
    let state = RunAttributes.ContentState(year: 0, meanC: 0, closeness: 0, means: [], state: 0)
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
    let next = RunAttributes.ContentState(
        year: max(Int(year), last.year),
        meanC: mean,
        closeness: state == 3 ? last.closeness : closeness,
        means: values,
        state: Int(state)
    )
    let content = ActivityContent(state: next, staleDate: nil)
    if state == 0 {
        Task { await activity.update(content) }
    } else {
        current = nil
        Task { await activity.end(content, dismissalPolicy: .default) }
    }
}
