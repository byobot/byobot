// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Start something else than what the page offers.
struct StartElse: View {
    let id: AccessibilityId
    @State private var choosing = false

    init(_ id: AccessibilityId) { self.id = id }

    var body: some View {
        Button { choosing = true } label: { Label("Start something else", systemImage: "plus") }
            .buttonStyle(.secondary)
            .identifier(id)
            .sheet(isPresented: $choosing) { ChooseSheet() }
    }
}

/// Your plan's coming workouts, the ones you've done, and every exercise to build your own from.
private struct ChooseSheet: View {
    @Environment(AppModel.self) var model
    @Environment(\.navigate) private var navigate
    @Environment(\.dismiss) private var dismiss
    @State private var known: Workouts?

    var body: some View {
        AddSheet(title: "Start something else",
                 groups: model.book.exercises(cardioFirst: true),
                 several: true) { picked in
            Task {
                if let session = await model.workout(of: picked.map(\.id)) { navigate.to(.built(session)) }
            }
        } top: { search in
            if let found = known?.find(search, in: model.book) {
                section("Your plan", found.coming, search)
                section("Your workouts", found.done, search)
            }
        }
        .task { known = await model.workouts() }
    }

    @ViewBuilder
    private func section(_ title: String, _ workouts: [KnownWorkout], _ search: String) -> some View {
        if !workouts.isEmpty {
            Section {
                ForEach(workouts) { workout in
                    Button {
                        navigate.to(.start(workout))
                        dismiss()
                    } label: {
                        KnownWorkoutRow(workout: workout, search: search)
                    }
                    .buttonStyle(.plain)
                    .listRowBackground(Style.surface)
                    .identifier(AccessibilityId.child(.startWorkout, workout.name))
                }
            } header: {
                Text(title).label().foregroundStyle(Style.tertiary)
            }
        }
    }
}

/// A workout in the list: its name over what's in it, and the day, with what you searched for in pink.
private struct KnownWorkoutRow: View {
    let workout: KnownWorkout
    let search: String

    var body: some View {
        HStack(spacing: Space.m) {
            VStack(alignment: .leading, spacing: 2) {
                Text(marked(workout.name)).font(.body.weight(.semibold)).foregroundStyle(Style.text)
                Text(marked(workout.detail)).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary).lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let day = workout.when() {
                Text(day).font(.subheadline).foregroundStyle(workout.isPlanned ? Style.accent : Style.tertiary)
            }
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private func marked(_ text: String) -> AttributedString {
        var out = AttributedString(text)
        for word in search.split(whereSeparator: \.isWhitespace) {
            if let range = out.range(of: word, options: [.caseInsensitive, .diacriticInsensitive]) {
                out[range].foregroundColor = Style.accent
            }
        }
        return out
    }
}
