// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A workout to look at, change or start.
struct StartPage: View {
    @Environment(AppModel.self) var model
    @Environment(\.navigate) private var navigate
    private let known: KnownWorkout?
    /// The workout, once it's read, and saved if you changed it.
    @State private var session: PlannedSession?

    init(_ known: KnownWorkout) {
        self.known = known
        _session = State(initialValue: nil)
    }

    init(built session: PlannedSession) {
        known = nil
        _session = State(initialValue: session)
    }

    var body: some View {
        let session = session.map(model.book.current)
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                VStack(alignment: .leading, spacing: Space.xs) {
                    Text(known?.label() ?? "New").label().foregroundStyle(known?.isPlanned == true ? Style.accent : Style.tertiary)
                    EdgeText(session?.name ?? known?.name ?? "", .style(.largeTitle))
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                        .identifier(.startName)
                }
                if let session {
                    WorkoutCard(workout: model.book.workout(session)) { change(session) }
                }
            }
            .padding(.horizontal, Space.page)
            .padding(.vertical, Space.s)
        }
        .background(Style.background)
        .safeAreaInset(edge: .bottom) {
            BottomAction { StartButton(session: session, name: known?.name).identifier(.startStart) }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .task {
            if self.session == nil, let known { self.session = await model.session(for: known) }
        }
    }

    private func change(_ session: PlannedSession) {
        Task {
            guard let saved = await model.saveDraft(session) else { return }
            self.session = saved
            navigate.to(.workout(saved.id))
        }
    }
}

/// Starts a workout and opens it.
struct StartButton: View {
    @Environment(AppModel.self) var model
    @Environment(\.navigate) private var navigate
    let session: PlannedSession?
    /// What to call it until it's read.
    var name: String?

    var body: some View {
        let busy = model.book.activeSession != nil
        let session = session.map(model.book.current)
        Button {
            guard let session else { return }
            let started = model.start(session)
            Task {
                await started.value
                if let id = model.book.activeSession?.plannedSessionId { navigate.into(id) }
            }
        } label: {
            if busy {
                Text("Finish your other workout first")
            } else {
                Label("Start \(session?.name ?? name ?? "")", systemImage: "play.fill")
            }
        }
        .buttonStyle(.primary)
        .disabled(busy || session == nil)
    }
}
