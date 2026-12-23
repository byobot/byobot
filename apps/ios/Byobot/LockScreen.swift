// Copyright The byobot Authors. Licensed under Apache-2.0.

import ActivityKit
import ByobotGlance
import Foundation

/// Keeps the workout on the Lock Screen and in the Dynamic Island in step with the app.
@MainActor
final class LockScreen {
    private var activity: Activity<WorkoutActivity>?
    private var shown: Glance?
    private var beatAt = Date.distantPast
    private var sending: Task<Void, Never>?

    /// Show `glance` of the workout `name`, or take it down with nil. A new heart rate alone goes out every five seconds.
    func show(_ glance: Glance?, name: String = "", startedAt: Date = Date()) {
        guard let glance else { return end() }
        if var before = shown {
            before.heartRate = glance.heartRate
            if before == glance, shown == glance || Date().timeIntervalSince(beatAt) < 5 { return }
        }
        shown = glance
        beatAt = Date()
        let content = ActivityContent(state: glance, staleDate: glance.now.endsAt)
        if activity == nil {
            activity = Activity<WorkoutActivity>.activities.first { $0.attributes.startedAt == startedAt }
        }
        if let activity {
            send { await activity.update(content) }
        } else if ActivityAuthorizationInfo().areActivitiesEnabled {
            activity = try? Activity.request(attributes: WorkoutActivity(name: name, startedAt: startedAt), content: content)
        }
    }

    /// Wait until everything shown so far has reached the system.
    func settle() async {
        await sending?.value
    }

    private func end() {
        shown = nil
        activity = nil
        for old in Activity<WorkoutActivity>.activities {
            send { await old.end(nil, dismissalPolicy: .immediate) }
        }
    }

    /// One after another, so an older state never lands last.
    private func send(_ work: @escaping @Sendable () async -> Void) {
        let before = sending
        sending = Task {
            await before?.value
            await work()
        }
    }
}
