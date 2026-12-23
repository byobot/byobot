// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// An exercise's or a cardio part's numbers, each one to tap and type over.
struct TargetChips: View {
    let rows: [TargetRow]
    let type: (TargetField) -> Void

    var body: some View {
        VStack(spacing: Space.s) {
            ForEach(rows) { row in
                HStack(spacing: Space.s) {
                    if let label = row.label {
                        Text(label)
                            .font(.footnote.weight(.semibold).monospacedDigit())
                            .foregroundStyle(Style.tertiary)
                            .frame(width: 30)
                    }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 84), spacing: Space.s)], spacing: Space.s) {
                        ForEach(row.fields) { field in
                            Button { type(field) } label: { chip(field) }
                                .buttonStyle(.plain)
                                .accessibilityLabel(field.label)
                                .accessibilityValue([field.value, field.unit].compactMap { $0 }.joined(separator: " "))
                                .identifier(AccessibilityId.child(.workoutPlanned, field.id))
                        }
                    }
                }
            }
        }
        .padding(.trailing, 10)
        .padding(.bottom, Space.m)
    }

    private func chip(_ field: TargetField) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(field.label).font(.caption2.weight(.semibold)).textCase(.uppercase).tracking(0.6)
                .foregroundStyle(Style.tertiary)
            HStack(alignment: .firstTextBaseline, spacing: 3) {
                Text(field.value).font(.callout.weight(.bold).monospacedDigit()).foregroundStyle(Style.text)
                if let unit = field.unit { Text(unit).font(.caption2).foregroundStyle(Style.secondary) }
            }
        }
        .lineLimit(1)
        .minimumScaleFactor(0.7)
        .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
        .padding(.horizontal, 10)
        .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
    }
}
