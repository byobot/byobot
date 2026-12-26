// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A workout you finished, as its last page showed it, with its sets to correct.
struct PastWorkoutView: View {
    @EnvironmentObject var model: AppModel
    let session: PerformedSession
    @State private var recap: Recap?
    @State private var editing = false

    var body: some View {
        Group {
            if let recap {
                RecapView(name: [day, session.name].compactMap { $0 }.joined(separator: " · "), recap: recap,
                          turn: model.book.place(of: session), seconds: session.duration ?? 0, finished: true,
                          notes: session.notes, current: false)
            } else {
                Color.clear
            }
        }
        .background(Style.background)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            SheetButton("Edit", .primaryAction, id: .progressEdit) { editing = true }
            BarItem(placement: .primaryAction) {
                if let recap {
                    ShareRecap(recap: recap, name: session.name, turn: model.book.place(of: session),
                               seconds: session.duration ?? 0) { Image(systemName: "square.and.arrow.up") }
                }
            }
        }
        .task(id: model.book.generation) { recap = await model.recap(of: session) }
        .sheet(isPresented: $editing) {
            SetsSheet(session: session).environmentObject(model).byobotStyle()
        }
    }

    private var day: String? {
        Timestamp.date(session.startedAt)?.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
    }
}

/// Each set of a workout, to correct with a tap.
private struct SetsSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let session: PerformedSession
    @State private var efforts: [PerformedEffort] = []
    @State private var logging: LogTarget?

    var body: some View {
        NavigationStack {
            List(efforts) { effort in
                Button {
                    logging = LogTarget(editing: effort)
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(model.book.name(of: effort.activityId)).font(.body.weight(.medium)).foregroundStyle(Style.text)
                        Text(Format.metrics(effort.metrics)).font(.footnote.monospacedDigit()).foregroundStyle(Style.secondary)
                        if let notes = effort.notes { Text(notes).font(.caption).foregroundStyle(Style.tertiary) }
                    }
                }
                .listRowBackground(Style.surface)
                .identifier(AccessibilityId.child(.progressEffort, effort.id))
            }
            .scrollContentBackground(.hidden)
            .background(Style.background)
            .navigationTitle(session.name ?? "Workout")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { SheetButton("Done", .confirmationAction, id: .progressEditDone) { dismiss() } }
        }
        .task(id: model.book.generation) { efforts = await model.efforts(in: session) }
        .sheet(item: $logging) { target in
            NavigationStack { LogEffortView(planned: nil, round: nil, activity: nil, editing: target.editing) }
                .environmentObject(model)
                .byobotStyle()
        }
    }
}
