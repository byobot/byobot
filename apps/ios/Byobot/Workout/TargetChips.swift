// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// An exercise's or a cardio part's numbers, each one to tap and type over.
struct TargetChips: View {
    let rows: [TargetRow]
    let type: (TargetField) -> Void
    /// Picks a number from a menu, as for effort.
    let set: (TargetField, Double) -> Void
    @AppStorage(EffortScale.storageKey) private var scale = EffortScale.feel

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
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 72), spacing: Space.s)], spacing: Space.s) {
                        ForEach(row.fields) { field in
                            control(field)
                                .buttonStyle(.plain)
                                .accessibilityLabel(field.label)
                                .accessibilityValue([value(field), field.unit].compactMap { $0 }.joined(separator: " "))
                                .identifier(AccessibilityId.child(.workoutPlanned, field.id))
                        }
                    }
                }
            }
        }
        .padding(.trailing, 10)
        .padding(.bottom, Space.m)
    }

    @ViewBuilder
    private func control(_ field: TargetField) -> some View {
        if field.kind == .effort {
            Menu {
                ForEach(scale.choices, id: \.title) { choice in
                    Button("\(choice.title), \(choice.detail)") { set(field, choice.rir) }
                }
            } label: {
                chip(field)
            }
        } else {
            Button { type(field) } label: { chip(field) }
        }
    }

    private func value(_ field: TargetField) -> String {
        guard field.kind == .effort else { return field.value }
        return field.measure?.startingNumber.flatMap(scale.choice(for:))?.title ?? field.value
    }

    private func chip(_ field: TargetField) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(field.label).font(.caption2.weight(.semibold)).textCase(.uppercase).tracking(0.6)
                .foregroundStyle(Style.tertiary)
            HStack(alignment: .firstTextBaseline, spacing: 3) {
                Text(value(field)).font(.callout.weight(.bold).monospacedDigit()).foregroundStyle(Style.text)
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
