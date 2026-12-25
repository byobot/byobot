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
                HStack {
                    if summary.total > 0 {
                        Stat(value: "\(summary.done)/\(summary.total)", label: "sets", identifier: .summarySets)
                    }
                    if let duration = summary.duration {
                        Stat(value: CardioFormat.duration(duration), label: "time", identifier: .summaryTime)
                    }
                }
                .frame(maxWidth: .infinity)
            } header: {
                HStack(alignment: .lastTextBaseline, spacing: Space.m) {
                    Text("Done!").font(.screenTitle).foregroundStyle(Style.text).accessibilityAddTraits(.isHeader)
                    Turtle(face: .happy, cell: 2)
                }
                .textCase(nil)
                .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: Space.m, trailing: 0))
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
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            SheetButton("Close", .confirmationAction, id: .summaryClose) { dismiss() }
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
