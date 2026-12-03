// The Live Activity of a run of the climate model. The app and the widget
// extension both build this file.

import ActivityKit
import Foundation

struct RunAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        var year: Int
        /// The global mean temperature of the last model year, in °C.
        var meanC: Double
        /// How close the run is to stable, from 0 to 1.
        var closeness: Double
        /// The global mean temperature of each of the last model years.
        var means: [Double]
        /// 0 while the run goes on, 1 when it is stable, 2 when it failed,
        /// and 3 when it paused.
        var state: Int
    }

    var world: String
}
