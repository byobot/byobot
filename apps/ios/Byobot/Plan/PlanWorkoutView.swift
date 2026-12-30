// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A workout of a plan, for every week: its days, its exercises to change without weights, and the body with its sets.
struct PlanWorkoutView: View {
    @Environment(AppModel.self) var model
    @Environment(\.dismiss) private var dismiss
    let place: PlanPlace
    /// Shows a copy just made in its place.
    let show: (PlanPlace) -> Void
    /// Goes on with the plan it's built for, once there's something in it.
    var done: (() -> Void)?
    @State private var changing: String?
    @State private var typing: TargetField?
    @State private var swapping: Swapping?
    @State private var adding: Adding?
    @State private var renaming = false
    @State private var pickingDays = false

    /// Sets in one workout.
    private static let steps = HeatSteps(from: [1, 3, 4, 6])

    var body: some View {
        if let plan = model.book.plan(place.plan), let workout = model.book.workout(at: place),
           let planned = plan.workouts.first(where: { $0.id == place.workout }) {
            let sets = workout.setsPerMuscle
            List {
                header(planned, workout)
                    .listRowInsets(EdgeInsets(top: 0, leading: Space.page, bottom: Space.l, trailing: Space.page))
                    .listRowSeparator(.hidden)
                    .listRowBackground(Color.clear)
                WorkoutSections(workout: workout, editable: true, swap: { swapping = $0 }, add: { adding = $0 },
                                changing: $changing, typing: $typing)
                if !sets.isEmpty {
                    Card {
                        VStack(spacing: Space.m) {
                            CardLabel(text: "Sets")
                            BodyMap(sets: sets, steps: Self.steps).identifier(.planBodyMap)
                        }
                    }
                    .listRowInsets(EdgeInsets(top: Space.m, leading: Space.page, bottom: Space.xl, trailing: Space.page))
                    .listRowSeparator(.hidden)
                    .listRowBackground(Color.clear)
                }
            }
            .overviewList()
            .animation(Motion.change, value: workout.rows().map(\.id))
            .undoToast()
            .keypad($typing, in: workout)
            .sheet(item: $swapping) { SwapSheet(item: $0, plannedId: place.id) }
            .sheet(item: $adding) { AddingSheet(adding: $0, workout: workout) }
            .sheet(isPresented: $pickingDays) {
                DaysSheet(name: planned.name, days: planned.days) { days in
                    model.change(plan) { $0.change(planned.id) { $0.days = days.inOrder } }
                }
            }
            .nameAlert("Rename workout", isPresented: $renaming, name: planned.name, action: "Save") { name in
                model.change(plan) { $0.change(planned.id) { $0.name = name } }
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { menu(plan, planned) }
            .safeAreaInset(edge: .bottom) {
                if let done {
                    let empty = planned.blocks.isEmpty
                    BottomAction {
                        Button("Done", action: done).buttonStyle(.primary).opacity(empty ? 0.5 : 1).disabled(empty)
                            .identifier(.makeDone)
                    }
                }
            }
        } else {
            ContentUnavailableView("Not in your plan any more", systemImage: "calendar.badge.exclamationmark")
                .background(Style.background)
                .identifier(.workoutMissing)
        }
    }

    private func header(_ planned: PlanWorkout, _ workout: Workout) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Button { pickingDays = true } label: {
                HStack(spacing: 5) {
                    Text(planned.days.short).label()
                    Image(systemName: "chevron.down").font(.system(size: 9, weight: .bold))
                }
                .foregroundStyle(Style.accent)
                .frame(minHeight: 40)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint("Changes its days")
            .identifier(.planDays)
            NamedTitle(name: planned.name, id: .planWorkoutName) { renaming = true }
            Text(workout.size).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary)
                .padding(.top, Space.xs)
                .identifier(.workoutCounts)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func menu(_ plan: Plan, _ planned: PlanWorkout) -> some View {
        Menu {
            Button("Duplicate", systemImage: "plus.square.on.square") {
                let copy = planned.copy(name: "\(planned.name) copy")
                let written = model.change(plan) { $0.workouts?.append(copy) }
                Task {
                    await written.value
                    show(PlanPlace(plan: plan.id, workout: copy.id))
                }
            }
            .identifier(.planDuplicate)
            Button("Delete workout", systemImage: "trash", role: .destructive) {
                model.change(plan, saying: "\(planned.name) deleted") { $0.workouts?.removeAll { $0.id == planned.id } }
                dismiss()
            }
            .identifier(.planDelete)
        } label: {
            Label("More", systemImage: "ellipsis")
        }
        .tint(Style.text)
        .identifier(.planMore)
    }
}
