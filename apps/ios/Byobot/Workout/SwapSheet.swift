// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Exercises that work the same muscles, ones you have the equipment for first, and the way back to the plan.
struct SwapSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let item: Swapping
    @State private var alternatives: [Alternative]?

    /// The activity the workout started with, which swaps are ranked against.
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
                    let others = alternatives.filter { $0.id != item.activityId && $0.id != item.plannedActivityId }
                    if others.isEmpty {
                        Text("None work the same muscles").foregroundStyle(Style.secondary).identifier(.swapNone)
                    }
                    ForEach(others) { alternative in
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
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.identifier(.swapCancel)
                }
            }
            .task(id: "\(original)@\(model.book.currentLocationId ?? "")") {
                alternatives = await model.alternatives(to: original)
            }
        }
        .byobotStyle()
        .presentationDetents([.medium, .large])
    }

    private func row(_ alternative: Alternative) -> some View {
        let last = model.book.lastTime(alternative.id)
        let detail = alternative.missingEquipment.isEmpty
            ? last.sets.first.map { Self.text($0) } ?? ""
            : "Needs " + alternative.missingEquipment.map(Format.words).joined(separator: ", ")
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
        for target in item.targets { model.swap(target, to: activityId) }
        dismiss()
    }
}
