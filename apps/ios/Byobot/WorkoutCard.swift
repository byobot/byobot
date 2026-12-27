// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A workout before you start it: when and what it's called unless the page says so above it, how big it is, a way to
/// change it, and each exercise with supersets grouped, or part of the cardio.
struct WorkoutCard: View {
    let workout: Workout
    var title: (when: String, name: String)?
    let change: () -> Void

    var body: some View {
        Card {
            if let title {
                HStack {
                    Text(title.when).label().foregroundStyle(Style.tertiary)
                    Spacer()
                    changeButton
                }
                Text(title.name).font(.cardTitle).foregroundStyle(Style.text)
                    .padding(.top, 6)
                    .identifier(.todaySessionName)
                size.padding(.top, 2)
            } else {
                HStack {
                    size
                    Spacer()
                    changeButton
                }
            }
            RowDivider().padding(.top, Space.m)
            ForEach(Array(numbered(workout.groups, workout.cardio.flatMap(\.parts)).enumerated()), id: \.offset) { _, run in
                if let only = run.first, let part = only.part {
                    PlanRow(number: only.number, name: part.title, sets: part.amount,
                            load: part.steps[0].targets.first?.value ?? "", grouped: false)
                        .identifier(AccessibilityId.child(.todayPlanLine, part.id))
                } else if run.count > 1 {
                    SupersetGroup {
                        ForEach(run) { row($0, grouped: true) }
                    }
                } else if let only = run.first {
                    row(only, grouped: false)
                }
            }
        }
    }

    private var size: some View {
        Text(workout.size).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary)
    }

    private var changeButton: some View {
        Button("Change", action: change)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Style.accent)
            .identifier(.workoutChange)
    }

    private func row(_ line: Numbered, grouped: Bool) -> some View {
        PlanRow(number: line.number, name: workout.name(line.slots[0].activityId), sets: line.slots.amount,
                load: line.slots.load ?? "", raised: line.slots.raised(workout.weights), grouped: grouped)
            .identifier(AccessibilityId.child(.todayPlanLine, line.slots[0].activityId))
    }

    /// The groups with each exercise, and each of the cardio's `parts`, numbered from 1 in order.
    private func numbered(_ groups: [[[Slot]]], _ parts: [CardioPart]) -> [[Numbered]] {
        var next = 0
        return groups.map { group in
            group.map { slots in
                next += 1
                return Numbered(slots: slots, number: next, part: parts.first { $0.id == slots[0].block.id })
            }
        }
    }
}

private struct Numbered: Identifiable {
    let slots: [Slot]
    let number: Int
    let part: CardioPart?
    var id: Int { number }
}
