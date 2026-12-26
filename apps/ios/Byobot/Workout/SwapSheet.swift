// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// What a swap sheet swaps: an exercise's blocks whole, one exercise of a superset, a warmup drill, or the cardio.
struct Swapping: Identifiable {
    /// The blocks or planned efforts `workout swap` names.
    var targets: [String]
    var activityId: String
    /// The activity it was planned with, when it was swapped since.
    var plannedActivityId: String?
    var id: String { targets.joined(separator: ",") }

    /// The sets still to do of an exercise, of one in a superset, or of a drill; nil once they're all done.
    static func left(_ slots: [Slot], in station: Station) -> Swapping? {
        let left = slots.filter { $0.logged == nil }
        guard let first = left.first else { return nil }
        let ids = left.map { station.kind == .exercise ? $0.block.id : $0.effort.id }
        return Swapping(targets: ids.reduce(into: []) { if !$0.contains($1) { $0.append($1) } },
                        activityId: first.activityId, plannedActivityId: first.plannedActivityId)
    }

    /// Every part of the cardio still to come, so a treadmill run becomes a row whole, except the one with the step
    /// `timing` on the clock.
    static func cardio(_ plan: CardioPlan, timing: String?) -> Swapping {
        let left = plan.parts.filter { part in !part.started && !part.steps.contains { $0.id == timing } }
        let steps = left.flatMap(\.steps)
        return Swapping(targets: Set(steps.map(\.slot.effort.id)).sorted(), activityId: steps.first?.slot.activityId ?? "",
                        plannedActivityId: steps.first?.slot.plannedActivityId)
    }
}

/// What to do instead: exercises that work the same muscles, ones you have the equipment for first, or other cardio, and
/// the way back to the plan.
struct SwapSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let item: Swapping
    let plannedId: String
    @State private var alternatives: [Alternative]?

    /// The activity it was planned with, which swaps are ranked against.
    private var original: String { item.plannedActivityId ?? item.activityId }

    var body: some View {
        NavigationStack {
            List {
                if let planned = item.plannedActivityId {
                    Button {
                        pick(planned)
                    } label: {
                        Label("Back to \(model.book.name(of: planned))", systemImage: "arrow.uturn.backward")
                            .foregroundStyle(Style.accent)
                    }
                    .identifier(.swapBack)
                }
                if let alternatives {
                    if alternatives.isEmpty {
                        Text("None work the same muscles").foregroundStyle(Style.secondary).identifier(.swapNone)
                    }
                    ForEach(alternatives) { alternative in
                        Button {
                            pick(alternative.id)
                        } label: {
                            row(alternative)
                        }
                        .identifier(AccessibilityId.child(.swapAlternative, alternative.id))
                    }
                } else {
                    ProgressView().frame(maxWidth: .infinity)
                }
            }
            .navigationTitle(model.book.name(of: item.activityId))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                SheetButton("Cancel", .cancellationAction, id: .swapCancel) { dismiss() }
            }
            .task(id: "\(original)@\(model.book.currentLocationId ?? "")") {
                let ranked = await model.alternatives(to: original)
                let cardio = model.book.activity(original)?.isCardio == true
                if let planned = model.book.plannedSession(plannedId) {
                    alternatives = model.book.workout(planned).replacements(
                        ranked, swapping: item.activityId, plannedActivityId: item.plannedActivityId,
                        limit: cardio ? nil : 8)
                } else {
                    alternatives = ranked.filter { $0.id != item.activityId && $0.id != item.plannedActivityId }
                }
            }
        }
        .byobotStyle()
        .presentationDetents([.medium, .large])
    }

    private func row(_ alternative: Alternative) -> some View {
        let last = model.book.lastTime(alternative.id)
        let detail = alternative.missingEquipment.isEmpty
            ? last.sets.first.map { Self.text($0) } ?? ""
            : "Needs " + alternative.missingEquipment.map(model.book.equipmentName).joined(separator: ", ")
        return VStack(alignment: .leading, spacing: 3) {
            Text(alternative.name).foregroundStyle(Style.text)
            if !detail.isEmpty {
                Text(detail)
                    .font(.footnote)
                    .foregroundStyle(alternative.missingEquipment.isEmpty ? Style.secondary : Style.warning)
            }
        }
        .padding(.vertical, 4)
    }

    private static func text(_ metrics: Metrics) -> String {
        let reps = SetCard.number(metrics["reps"], "reps")
        guard let load = metrics["load"] else { return "\(reps) reps" }
        return "\(load.display) × \(reps)"
    }

    private func pick(_ activityId: String) {
        model.swap(item.targets, to: activityId, in: plannedId)
        dismiss()
    }
}
