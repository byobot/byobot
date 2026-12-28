// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// What a swap sheet swaps: an exercise's blocks whole, one exercise of a superset, a warmup drill, or cardio.
struct Swapping: Identifiable {
    /// How much of the cardio to swap.
    enum Reach: Hashable { case part, left }

    /// The blocks or planned efforts `workout swap` names.
    var targets: [String]
    var activityId: String
    /// The activity it was planned with, when it was swapped since.
    var plannedActivityId: String?
    /// One part of the cardio, with the rest of it that's still to do.
    var part: (kind: CardioPart.Kind, left: [String])?
    var id: String { targets.joined(separator: ",") }

    /// The sets still to do of an exercise, of one in a superset, or of a drill; nil once they're all done.
    static func left(_ slots: [Slot], in station: Station) -> Swapping? {
        let left = slots.filter { $0.logged == nil }
        guard let first = left.first else { return nil }
        let ids = left.map { station.kind == .exercise ? $0.block.id : $0.effort.id }
        return Swapping(targets: ids.reduce(into: []) { if !$0.contains($1) { $0.append($1) } },
                        activityId: first.activityId, plannedActivityId: first.plannedActivityId)
    }

    /// What's left of `part`, or of the whole cardio; nil once it's done.
    static func cardio(_ part: CardioPart, in plan: CardioPlan) -> Swapping? {
        let left = { (steps: [CardioStep]) in Set(steps.filter { $0.slot.logged == nil }.map(\.slot.effort.id)).sorted() }
        let its = left(part.steps), all = left(plan.steps)
        guard let next = part.steps.first(where: { $0.slot.logged == nil }) else { return nil }
        return Swapping(targets: its, activityId: next.slot.activityId, plannedActivityId: next.slot.plannedActivityId,
                        part: its.count < all.count ? (part.kind, all) : nil)
    }

    func targets(_ reach: Reach) -> [String] { reach == .left ? part?.left ?? targets : targets }
}

/// What to do instead: exercises that work the same muscles, ones you have the equipment for first, or other cardio, and
/// the way back to the plan.
struct SwapSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let item: Swapping
    let plannedId: String
    @State private var alternatives: [Alternative]?
    @State private var reach = Swapping.Reach.part

    /// The activity it was planned with, which swaps are ranked against.
    private var original: String { item.plannedActivityId ?? item.activityId }
    private var isCardio: Bool { model.book.activity(original)?.isCardio == true }

    var body: some View {
        NavigationStack {
            List {
                if let part = item.part {
                    SegmentRow(options: [(.part, part.kind == .steady ? "Just this part" : "Just the \(part.kind.rawValue)"),
                                         (.left, "All cardio left")], selection: reach) { reach = $0 }
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(Color.clear)
                        .identifier(.swapReach)
                }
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
                if let workout = model.book.workout(plannedId) {
                    alternatives = workout.replacements(
                        ranked, swapping: item.activityId, plannedActivityId: item.plannedActivityId,
                        limit: isCardio ? nil : 8)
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
            ? isCardio ? "" : last.sets.first.map { Self.text($0) } ?? ""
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
        let reps = SetCard.number(metrics["reps"])
        guard let load = metrics["load"] else { return "\(reps) reps" }
        return "\(load.display) × \(reps)"
    }

    private func pick(_ activityId: String) {
        model.swap(item.targets(reach), to: activityId, in: plannedId)
        dismiss()
    }
}
