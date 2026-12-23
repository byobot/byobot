// What a session came to: the cardio's times, each exercise's plan against what you did, and anything extra.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct SummaryView: View {
    @Environment(\.dismiss) private var dismiss
    let summary: SessionSummary
    let names: (String) -> String

    var body: some View {
        List {
            Section {
                VStack(spacing: 16) {
                    Turtle(face: .happy, cell: 3)
                    HStack {
                        if summary.total > 0 {
                            Stat(value: "\(summary.done)/\(summary.total)", label: "sets", identifier: .summarySets)
                        }
                        if let duration = summary.duration {
                            Stat(value: CardioFormat.duration(duration), label: "time", identifier: .summaryTime)
                        }
                    }
                }
                .frame(maxWidth: .infinity)
            }
            ForEach(summary.cardio) { cardio in
                Section(cardio.name) {
                    if cardio.rows.isEmpty {
                        Text("Skipped").foregroundStyle(.secondary).identifier(.summarySkipped)
                    }
                    ForEach(cardio.rows) { CardioSummaryRow(row: $0) }
                    if let bpm = cardio.heartRate { LabeledContent("Average heart rate", value: "\(bpm) bpm") }
                }
            }
            ForEach(summary.rows) { row in
                Section {
                    LabeledContent("Plan", value: Format.plan(row.exercise))
                        .identifier(AccessibilityId.child(.summaryExercise, row.exercise.activityId))
                    if row.sets.isEmpty {
                        Text("Skipped").foregroundStyle(.secondary).identifier(.summarySkipped)
                    }
                    ForEach(row.sets) { set in
                        Text(Format.metrics(set.metrics)).font(.subheadline)
                    }
                } header: {
                    Text(names(row.exercise.activityId)
                         + (row.exercise.plannedActivityId.map { " (in place of \(names($0)))" } ?? ""))
                }
            }
            if !summary.extras.isEmpty {
                Section("Also done") {
                    ForEach(summary.extras) { effort in
                        LabeledContent(names(effort.activityId), value: Format.metrics(effort.metrics))
                    }
                }
            }
        }
        .navigationTitle("done")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Close") { dismiss() }.identifier(.summaryClose)
            }
        }
    }
}

private struct Stat: View {
    let value: String
    let label: String
    var identifier: AccessibilityId

    var body: some View {
        VStack {
            Text(value).font(.title.bold()).monospacedDigit().identifier(identifier)
            Text(label).font(.caption).foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity)
    }
}
