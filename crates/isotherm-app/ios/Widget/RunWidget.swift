// The widget extension of Isotherm: the Live Activity of a run on the Lock
// Screen and in the Dynamic Island.

import ActivityKit
import SwiftUI
import WidgetKit

@main
struct IsothermWidgets: WidgetBundle {
    var body: some Widget {
        RunActivity()
    }
}

struct RunActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: RunAttributes.self) { context in
            LockScreen(world: context.attributes.world, state: context.state)
                .padding(16)
                .activityBackgroundTint(Color.black.opacity(0.7))
                .activitySystemActionForegroundColor(.white)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Text(yearText(context.state)).font(.headline)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Text(celsius(context.state)).font(.headline)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(alignment: .leading, spacing: 6) {
                        Sparkline(values: context.state.means)
                            .stroke(Color.teal, lineWidth: 2)
                            .frame(height: 28)
                        YearBar(state: context.state)
                        ContinueButton(state: context.state)
                    }
                }
            } compactLeading: {
                Text("Y\(context.state.year)")
            } compactTrailing: {
                Text(celsius(context.state))
            } minimal: {
                Image(systemName: "thermometer.medium")
            }
        }
    }
}

struct LockScreen: View {
    let world: String
    let state: RunAttributes.ContentState

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(world).font(.headline).lineLimit(1)
                Spacer()
                Text(yearText(state)).font(.subheadline).foregroundStyle(.secondary)
            }
            HStack(alignment: .center, spacing: 12) {
                Text(celsius(state)).font(.title2).monospacedDigit()
                Sparkline(values: state.means)
                    .stroke(Color.teal, lineWidth: 2)
                    .frame(height: 36)
            }
            YearBar(state: state)
            ContinueButton(state: state)
        }
        .foregroundStyle(.white)
    }
}

/// The button that continues a paused run in a new background task.
struct ContinueButton: View {
    let state: RunAttributes.ContentState

    var body: some View {
        if state.state == 3 {
            if #available(iOS 17.0, *) {
                Button(intent: ContinueRunIntent()) {
                    Label("Continue", systemImage: "play.fill")
                }
                .buttonStyle(.bordered)
                .tint(.teal)
            }
        }
    }
}

/// The bar of the model year, with the time left in the year and the state
/// of the run. While the run goes on, the bar and the time move by
/// themselves between two updates.
struct YearBar: View {
    let state: RunAttributes.ContentState

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if state.state == 0, let start = state.yearStart, let end = state.yearEnd, end > start {
                ProgressView(timerInterval: start...end, countsDown: false) {
                    EmptyView()
                } currentValueLabel: {
                    EmptyView()
                }
                .tint(.teal)
                HStack(spacing: 4) {
                    Text(timerInterval: Date()...end, countsDown: true)
                        .monospacedDigit()
                    Text("left in year")
                    Spacer()
                    Text(stateText(state))
                }
                .font(.caption)
            } else {
                ProgressView(value: state.yearPart).tint(.teal)
                HStack {
                    Text(stateText(state))
                    Spacer()
                }
                .font(.caption)
            }
        }
    }
}

/// A line through the yearly means, scaled to fill the frame.
struct Sparkline: Shape {
    var values: [Double]

    func path(in rect: CGRect) -> Path {
        var path = Path()
        guard values.count > 1, let lo = values.min(), let hi = values.max() else { return path }
        let span = max(hi - lo, 0.1)
        for (i, value) in values.enumerated() {
            let x = rect.minX + rect.width * CGFloat(i) / CGFloat(values.count - 1)
            let y = rect.maxY - rect.height * CGFloat((value - lo) / span)
            if i == 0 {
                path.move(to: CGPoint(x: x, y: y))
            } else {
                path.addLine(to: CGPoint(x: x, y: y))
            }
        }
        return path
    }
}

func yearText(_ state: RunAttributes.ContentState) -> String {
    "Year \(state.year)"
}

func celsius(_ state: RunAttributes.ContentState) -> String {
    if state.means.isEmpty { return "–" }
    let text = String(format: "%.1f", abs(state.meanC))
    let sign = state.meanC < 0 && text != "0.0" ? "−" : ""
    return "\(sign)\(text) °C"
}

func stateText(_ state: RunAttributes.ContentState) -> String {
    switch state.state {
    case 1: return "Stable"
    case 2: return "Failed"
    case 3: return "Paused"
    default: return state.closeness >= 0.5 ? "Nearly stable" : "Running"
    }
}
