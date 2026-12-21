// One exercise of a planned session: its plan, the sets you've done, and swaps that work the same
// muscles with the equipment you have.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct ExerciseSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let planned: PlannedSession
    let effortId: String
    @State private var reason = ""
    @State private var editing: LogForm?
    @State private var alternatives: [Alternative]?

    private static let reasons = ["Equipment taken", "Doesn't feel right", "Not today"]

    var body: some View {
        let workout = model.book.workout(planned)
        let exercise = workout.exercises.first { $0.id == effortId }
        NavigationStack {
            List {
                if let exercise {
                    about(exercise, workout)
                    done(workout)
                    if model.book.activeSession?.plannedSessionId == planned.id { swaps(exercise, workout) }
                }
            }
            .navigationTitle(exercise.map { workout.name($0.activityId) } ?? "exercise")
            .task(id: "\(exercise.map(Self.original) ?? "")@\(model.book.currentLocationId ?? "")") {
                guard let exercise else { return }
                alternatives = await model.alternatives(to: Self.original(exercise))
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.identifier(.exerciseDone)
                }
            }
            .sheet(item: $editing) { form in
                NavigationStack {
                    LogEffortView(planned: form.slot.effort, round: form.slot.round,
                                  activity: model.book.activity(form.slot.activityId), editing: form.editing)
                }
                .environmentObject(model)
                .byobotStyle()
            }
        }
    }

    @ViewBuilder
    private func about(_ exercise: Exercise, _ workout: Workout) -> some View {
        Section {
            LabeledContent("Plan", value: Format.plan(exercise)).identifier(.exercisePlan)
            if let original = exercise.plannedActivityId {
                LabeledContent("In place of", value: workout.name(original))
                    .identifier(.exerciseInstead)
            }
            if let targets = workout.activity(exercise.activityId)?.targets {
                LabeledContent("Works", value: Self.describe(targets)).identifier(.exerciseWorks)
            }
            if let notes = exercise.effort.notes { Text(notes).foregroundStyle(.secondary).identifier(.exerciseNotes) }
        }
    }

    @ViewBuilder
    private func done(_ workout: Workout) -> some View {
        let slots = workout.slots.filter { $0.effort.id == effortId && $0.logged != nil }
        if !slots.isEmpty {
            Section("Done") {
                ForEach(slots) { slot in
                    if let effort = slot.logged {
                        Button {
                            editing = LogForm(slot: slot, values: effort.metrics ?? [:], editing: effort)
                        } label: {
                            VStack(alignment: .leading) {
                                Text("Set \(slot.round)").foregroundStyle(.primary)
                                Text(Format.metrics(effort.metrics)).font(.subheadline).foregroundStyle(.secondary)
                            }
                        }
                        .identifier(AccessibilityId.child(.exerciseSet, slot.id))
                        .swipeActions {
                            Button("Undo", role: .destructive) { model.undo(effort) }
                                .tint(Style.dangerFill)
                                .identifier(.exerciseUndo)
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func swaps(_ exercise: Exercise, _ workout: Workout) -> some View {
        let alternatives = self.alternatives ?? []
        Section {
            if self.alternatives == nil {
                ProgressView().frame(maxWidth: .infinity)
            } else if alternatives.isEmpty {
                Text("No swaps for this one: no other activity works the same muscles.")
                    .foregroundStyle(.secondary)
                    .identifier(.exerciseNone)
            } else {
                TextField("Why? (optional)", text: $reason).identifier(.exerciseReason)
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack {
                        ForEach(Self.reasons, id: \.self) { text in
                            Button(text) { reason = text }
                                .buttonStyle(.bordered)
                                .font(.caption)
                                .identifier(AccessibilityId.child(.exerciseReasonChip, text))
                        }
                    }
                }
                ForEach(alternatives) { alternative in
                    Button {
                        if alternative.id != exercise.activityId {
                            model.swap(effortId, to: alternative.id,
                                       reason: reason.trimmingCharacters(in: .whitespacesAndNewlines))
                        }
                        dismiss()
                    } label: {
                        AlternativeRow(alternative: alternative, current: alternative.id == exercise.activityId)
                    }
                    .identifier(AccessibilityId.child(.exerciseAlternative, alternative.id))
                }
            }
        } header: {
            Text("Swap for")
        } footer: {
            if !alternatives.isEmpty {
                Text("Ranked by the muscles they share with \(workout.name(Self.original(exercise))), ones you have the equipment for first. Your coach sees the swap and why.")
            }
        }
        if let original = exercise.plannedActivityId {
            Section {
                Button("Back to \(workout.name(original))") {
                    model.swap(effortId, to: original)
                    dismiss()
                }
                .identifier(.exerciseBack)
            }
        }
    }

    /// The activity the workout started with, which swaps are ranked against.
    private static func original(_ exercise: Exercise) -> String {
        exercise.plannedActivityId ?? exercise.activityId
    }

    static func describe(_ targets: Targets) -> String {
        let main = (targets.main ?? []).joined(separator: ", ")
        let synergists = (targets.synergists ?? []).joined(separator: ", ")
        return synergists.isEmpty ? main : "\(main); also \(synergists)"
    }
}

private struct AlternativeRow: View {
    let alternative: Alternative
    let current: Bool

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(alternative.name).foregroundStyle(.primary)
                if let targets = alternative.targets {
                    Text(ExerciseSheet.describe(targets)).font(.caption).foregroundStyle(.secondary)
                }
                if !alternative.missingEquipment.isEmpty {
                    Text("Needs " + alternative.missingEquipment.joined(separator: ", "))
                        .font(.caption)
                        .foregroundStyle(Style.warning)
                }
            }
            Spacer()
            if current { Image(systemName: "checkmark").foregroundStyle(.tint) }
        }
    }
}
