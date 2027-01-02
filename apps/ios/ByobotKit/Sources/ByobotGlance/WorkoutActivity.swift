// Copyright The byobot Authors. Licensed under Apache-2.0.

#if os(iOS)
import ActivityKit
import AppIntents

/// The workout under way, on the Lock Screen and in the Dynamic Island.
public struct WorkoutActivity: ActivityAttributes {
    public typealias ContentState = Glance

    public var name: String
    public var startedAt: Date

    public init(name: String, startedAt: Date) {
        self.name = name
        self.startedAt = startedAt
    }
}

/// A Lock Screen button. It runs in the app, which keeps the workout. The app and its widgets share this one type, since
/// iOS looks up the widget's button by the type's full name.
public struct WorkoutControl: LiveActivityIntent {
    public static let title: LocalizedStringResource = "Workout control"
    public static let isDiscoverable = false
    @MainActor public static var run: (@MainActor (Glance.Control) async -> Void)?

    @Parameter(title: "Action") public var action: String
    @Parameter(title: "Title") public var label: String

    public init() {}

    public init(_ control: Glance.Control) {
        action = control.action.rawValue
        label = control.title
    }

    @MainActor
    public func perform() async throws -> some IntentResult {
        if let action = Glance.Action(rawValue: action) { await Self.run?(.init(action, label)) }
        return .result()
    }
}

/// Lists this package's intents for the app to include. Xcode adds them to the widgets by itself.
public struct GlanceIntents: AppIntentsPackage {}
#endif
