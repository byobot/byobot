// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The pages that lead to a workout, and the workout.
enum Route: Hashable {
    /// One you can start.
    case start(KnownWorkout)
    /// One you just put together.
    case built(PlannedSession)
    /// A planned session, before or after its start.
    case workout(String)
}

/// Where a page can take you: on to a route, or into the workout you started, with nothing left to go back through.
struct Navigate {
    var to: (Route) -> Void = { _ in }
    var into: (String) -> Void = { _ in }
}

private struct NavigateKey: EnvironmentKey {
    static let defaultValue = Navigate()
}

extension EnvironmentValues {
    var navigate: Navigate {
        get { self[NavigateKey.self] }
        set { self[NavigateKey.self] = newValue }
    }
}

/// A tab that leads to a workout.
struct WorkoutStack<Root: View>: View {
    @Environment(AppModel.self) var model
    @State private var path: [Route] = []
    @ViewBuilder let root: Root

    var body: some View {
        NavigationStack(path: $path) {
            root.navigationDestination(for: Route.self) { route in
                switch route {
                case .start(let known): StartPage(known)
                case .built(let session): StartPage(built: session)
                case .workout(let id): WorkoutView(plannedId: id)
                }
            }
        }
        .environment(\.navigate, Navigate(to: { path.append($0) }, into: { path = [.workout($0)] }))
        .onChange(of: model.book.activeSession?.plannedSessionId) { _, id in
            if let id, path.count > 1, path.last == .workout(id) { path = [.workout(id)] }
        }
    }
}
