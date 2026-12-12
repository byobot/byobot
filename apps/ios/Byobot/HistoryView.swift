// Sessions you finished, newest first, and what you did in each.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct HistoryView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        List {
            if model.book.finishedSessions.isEmpty {
                DozeNote(text: "Sessions you finish show up here.", identifier: .historyEmpty)
            }
            ForEach(model.book.finishedSessions) { session in
                NavigationLink {
                    HistoryDetail(session: session)
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(session.name ?? "Session").font(.headline)
                        Text(line(session)).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                .identifier(AccessibilityId.child(.historySession, session.name ?? "session"))
            }
        }
        .navigationTitle("history")
    }

    private func line(_ session: PerformedSession) -> String {
        var parts: [String] = []
        if let start = Timestamp.date(session.startedAt) {
            parts.append(start.formatted(.dateTime.weekday(.abbreviated).day().month(.abbreviated)))
            if let duration = session.duration {
                parts.append(Format.duration(duration))
            }
        }
        return parts.joined(separator: " · ")
    }
}

private struct HistoryDetail: View {
    @EnvironmentObject var model: AppModel
    let session: PerformedSession
    @State private var efforts: [PerformedEffort] = []

    var body: some View {
        List {
            if let notes = session.notes { Section { Text(notes).identifier(.historyNotes) } }
            Section {
                ForEach(efforts) { effort in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(model.book.name(of: effort.activityId))
                        Text(Format.metrics(effort.metrics)).font(.subheadline).foregroundStyle(.secondary)
                        if let notes = effort.notes {
                            Text(notes).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .identifier(AccessibilityId.child(.historyEffort, effort.id))
                }
            }
        }
        .navigationTitle(session.name ?? "session")
        .task(id: model.book.generation) { efforts = await model.efforts(in: session) }
    }
}
