// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A workout of a plan, for every week: its days, its exercises to change without weights, and the body with its sets.
struct PlanWorkoutView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let place: PlanPlace
    /// Shows a copy just made in its place.
    let show: (PlanPlace) -> Void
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
            .animation(Motion.change, value: workout.rows.map(\.id))
            .undoToast()
            .keypad($typing, in: workout)
            .sheet(item: $swapping) { SwapSheet(item: $0, plannedId: place.id) }
            .sheet(item: $adding) { item in
                AddSheet(title: item.title(workout), parts: item.parts(model.book, workout)) { picked in
                    for one in picked { item.pick(one, workout, model) }
                }
            }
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
                    Text(Self.days(planned.days)).label()
                    Image(systemName: "chevron.down").font(.system(size: 9, weight: .bold))
                }
                .foregroundStyle(Style.accent)
                .frame(minHeight: 40)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint("Changes its days")
            .identifier(.planDays)
            ScreenTitle(planned.name).identifier(.planWorkoutName)
            Text(workout.size).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary)
                .padding(.top, Space.xs)
                .identifier(.workoutCounts)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// `Monday`, or `Mon, Thu`.
    private static func days(_ days: [Weekday]) -> String {
        days.count == 1 ? days[0].name : days.map { String($0.name.prefix(3)) }.joined(separator: ", ")
    }

    private func menu(_ plan: Plan, _ planned: PlanWorkout) -> some View {
        Menu {
            Button("Rename", systemImage: "pencil") { renaming = true }.identifier(.planRename)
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
