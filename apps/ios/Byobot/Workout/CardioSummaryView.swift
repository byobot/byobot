// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The page after a cardio session: how long it took, the intervals done, and each step's time.
struct CardioSummaryView: View {
    let name: String
    let duration: TimeInterval?
    let summary: CardioSummary
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                Text(heading).label().foregroundStyle(Style.success).identifier(.cardioSummaryHeading)
                Text(name).font(.screenTitle).foregroundStyle(Style.text)
                HStack(spacing: Space.s) {
                    if let duration { stat("Time", CardioFormat.clock(duration)) }
                    if summary.intervals > 0 { stat("Intervals", "\(summary.intervalsDone)/\(summary.intervals)") }
                    if let bpm = summary.heartRate { stat("Avg heart rate", "\(bpm)").identifier(.cardioSummaryHeartRate) }
                }
                VStack(spacing: 0) {
                    ForEach(summary.rows) { CardioSummaryRow(row: $0).frame(height: 40) }
                }
                .padding(.horizontal, Space.l)
                .padding(.vertical, Space.s)
                .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
            }
            .padding(.horizontal, Space.page)
            .padding(.top, Space.xl)
        }
        .background(Style.background)
        .safeAreaInset(edge: .bottom) {
            ActionBar(primary: .init(title: "Done", id: .cardioSummaryDone) { dismiss() })
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.s)
        }
    }

    private var heading: String {
        let target = summary.onTarget
        return target.of > 0 ? "\(target.hit) of \(target.of) intervals on target" : "Saved"
    }

    private func stat(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).label().foregroundStyle(Style.secondary)
            Text(value).font(.stat).foregroundStyle(Style.text)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(value)
    }
}

/// A step you did: its time, and how a distance step's time compares with its target.
struct CardioSummaryRow: View {
    let row: CardioSummary.Row

    var body: some View {
        HStack {
            Text(row.title).foregroundStyle(Style.secondary)
            Spacer()
            Text(CardioFormat.clock(row.seconds)).font(.body.weight(.semibold).monospacedDigit())
                .foregroundStyle(Style.text)
            if let result = row.result {
                Text(result.word).font(.subheadline.weight(.semibold))
                    .foregroundStyle(result == .onTarget ? Style.success : Style.accent)
                    .frame(width: 80, alignment: .trailing)
            }
        }
        .identifier(AccessibilityId.child(.cardioSummaryRow, row.id))
    }
}
