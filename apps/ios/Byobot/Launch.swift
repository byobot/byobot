// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// Arguments a debug build accepts, so a UI test or an agent can open on a known screen. A release build ignores them.
enum Launch: String {
    /// Signed out, with nothing logged on this phone.
    case fresh = "-byobot-fresh"
    /// The sample plan and history, in a store of their own.
    case sample = "-byobot-sample"
    /// The sample history with no plan.
    case unplanned = "-byobot-sample-unplanned"
    /// The sample in a workout an agent started with no plan.
    case started = "-byobot-sample-started"
    /// One record two writers changed, so Settings can settle it.
    case conflict = "-byobot-sample-conflict"

    /// A heart rate strap on, which the simulator has no Bluetooth for.
    case strap = "-byobot-sample-strap"

    static func requested() -> Set<Launch> {
        Set(ProcessInfo.processInfo.arguments.compactMap(Launch.init(rawValue:)))
    }
}
