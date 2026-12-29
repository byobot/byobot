// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Adds an exercise, a warmup drill or a part of the cardio to a workout: every one there is, in groups, with a search
/// over all. One the gym you're at lacks the equipment for is gray, and asks whether the gym has it.
struct AddSheet<Top: View>: View {
    let title: String
    /// Pick any number, then add them together.
    let several: Bool
    let onPick: ([Activity]) -> Void
    /// What goes above the groups for what you search.
    let top: (String) -> Top
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    /// As they were when the sheet opened, so a row stays put when its gym gets the equipment.
    @State private var groups: [ActivityGroup]
    @State private var query = ""
    @State private var picked: [Activity] = []
    @State private var asking: Activity?
    @State private var answered: Activity?
    @ScaledMetric(relativeTo: .title3) private var mark: CGFloat = 28

    init(title: String, groups: [ActivityGroup], several: Bool = false, onPick: @escaping ([Activity]) -> Void,
         @ViewBuilder top: @escaping (String) -> Top = { _ in EmptyView() }) {
        self.title = title
        self.several = several
        self.onPick = onPick
        self.top = top
        _groups = State(initialValue: groups)
    }

    var body: some View {
        let words = query.trimmingCharacters(in: .whitespaces)
        NavigationStack {
            List {
                top(words)
                ForEach(ActivityGroup.search(groups, for: words)) { group in
                    Section {
                        ForEach(group.activities) { activity in
                            Button { tap(activity) } label: { row(activity) }
                                .accessibilityAddTraits(picked.contains(activity) ? .isSelected : [])
                                .buttonStyle(.plain)
                                .listRowBackground(Style.surface)
                                .identifier(AccessibilityId.child(.addItem, activity.id))
                        }
                    } header: {
                        Text(group.name).label().foregroundStyle(Style.tertiary)
                    }
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Style.background)
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always))
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                SheetButton("Cancel", .cancellationAction, id: .addCancel) { dismiss() }
            }
            .safeAreaInset(edge: .bottom) {
                if !picked.isEmpty {
                    BottomAction {
                        Button(picked.count == 1 ? "Add \(picked[0].name)" : "Add \(picked.count) exercises") { add(picked) }
                            .buttonStyle(.primary)
                            .identifier(.addPicked)
                    }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
        }
        .sheet(item: $asking, onDismiss: pickAnswered) { activity in
            if let gym = model.book.location(model.book.currentLocationId) {
                EquipmentSheet(needs: model.book.missing(for: activity), gym: gym) { answered = activity }.byobotStyle()
            }
        }
        .byobotStyle()
    }

    private func row(_ activity: Activity) -> some View {
        let missing = model.book.missing(for: activity)
        let isPicked = picked.contains(activity)
        return HStack(spacing: Space.l) {
            VStack(alignment: .leading, spacing: 2) {
                Text(activity.name).font(.body.weight(.semibold))
                if !missing.isEmpty {
                    Text(model.book.needs(missing)).font(.footnote)
                }
            }
            .multilineTextAlignment(.leading)
            .foregroundStyle(missing.isEmpty ? Style.text : Style.tertiary)
            .frame(maxWidth: .infinity, alignment: .leading)
            Image(systemName: isPicked ? "checkmark.circle.fill" : missing.isEmpty ? "plus" : "plus.square.dashed")
                .font(.title3.weight(.semibold))
                .foregroundStyle(isPicked || missing.isEmpty ? Style.accent : Style.tertiary)
                .frame(width: mark)
        }
        .contentShape(Rectangle())
    }

    private func tap(_ activity: Activity) {
        if picked.contains(activity) || model.book.missing(for: activity).isEmpty { pick(activity) } else { asking = activity }
    }

    private func pickAnswered() {
        guard let activity = answered else { return }
        answered = nil
        pick(activity)
    }

    private func pick(_ activity: Activity) {
        guard several else { return add([activity]) }
        withAnimation(Motion.change) {
            if let index = picked.firstIndex(of: activity) { picked.remove(at: index) } else { picked.append(activity) }
        }
    }

    private func add(_ activities: [Activity]) {
        onPick(activities)
        dismiss()
    }
}

/// Whether the gym you're at has what an exercise needs. Either answer picks the exercise.
private struct EquipmentSheet: View {
    /// As it was asked, so the question holds while the answer is saved.
    @State var needs: [String]
    let gym: Location
    let answer: () -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text(model.book.addQuestion(needs, to: gym))
                .font(.title3.bold())
                .foregroundStyle(Style.text)
                .fixedSize(horizontal: false, vertical: true)
                .identifier(.equipmentQuestion)
            ActionBar(secondary: .init(title: "Just the exercise", id: .equipmentSkip) {
                answer()
                dismiss()
            }, primary: .init(title: "Add to gym", id: .equipmentAdd) {
                model.setEquipment(Set(needs), has: true, at: gym.id)
                answer()
                dismiss()
            })
        }
        .padding(.horizontal, Space.page)
        .frame(maxWidth: .infinity, alignment: .leading)
        .fittedSheet()
        .accessibilityElement(children: .contain)
        .identifier(.equipmentSheet)
    }
}
