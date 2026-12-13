// Your planned sessions, by day.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct PlanView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        List {
            if let active = model.book.activeSession {
                Section {
                    NavigationLink {
                        if let id = active.plannedSessionId {
                            WorkoutView(plannedId: id)
                        } else {
                            SessionView(plannedId: nil)
                        }
                    } label: {
                        Label("Continue \(active.name ?? "session")", systemImage: "play.circle.fill")
                    }
                    .identifier(.weekContinue)
                }
            }
            if model.book.plannedSessions.isEmpty {
                Text("Nothing planned this week.").foregroundStyle(.secondary).identifier(.weekEmpty)
            }
            ForEach(model.book.days, id: \.date) { day in
                Section(Format.day(day.date)) {
                    ForEach(day.sessions) { session in
                        NavigationLink {
                            WorkoutView(plannedId: session.id)
                        } label: {
                            SessionRow(session: session, done: done(session))
                        }
                        .identifier(AccessibilityId.child(.weekSession, session.name))
                    }
                }
            }
            if model.book.activeSession == nil {
                Section {
                    NavigationLink {
                        SessionView(plannedId: nil)
                    } label: {
                        Label("Something unplanned", systemImage: "plus.circle")
                    }
                    .identifier(.weekUnplanned)
                }
            }
        }
        .navigationTitle("week")
    }

    private func done(_ session: PlannedSession) -> Int {
        model.book.logged(for: session).values.reduce(0) { $0 + $1.count }
    }
}

private struct SessionRow: View {
    let session: PlannedSession
    let done: Int

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(session.name).font(.headline)
            let total = session.plannedCount
            Text(done == 0 ? "\(total) to do" : "\(min(done, total)) of \(total) done")
                .font(.subheadline)
                .foregroundStyle(.secondary)
        }
    }
}
