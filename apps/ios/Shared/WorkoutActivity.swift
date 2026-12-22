// Copyright The byobot Authors. Licensed under Apache-2.0.

import ActivityKit
import AppIntents
import ByobotGlance

/// The workout under way, on the Lock Screen and in the Dynamic Island.
struct WorkoutActivity: ActivityAttributes {
    typealias ContentState = Glance

    var name: String
    var startedAt: Date
}

/// A Lock Screen button. It runs in the app, which keeps the workout.
struct WorkoutControl: LiveActivityIntent {
    static let title: LocalizedStringResource = "Workout control"
    static let isDiscoverable = false
    @MainActor static var run: (@MainActor (Glance.Action) async -> Void)?

    @Parameter(title: "Action") var action: String

    init() {}

    init(_ action: Glance.Action) { self.action = action.rawValue }

    @MainActor
    func perform() async throws -> some IntentResult {
        if let action = Glance.Action(rawValue: action) { await Self.run?(action) }
        return .result()
    }
}
