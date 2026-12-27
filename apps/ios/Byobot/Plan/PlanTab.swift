// The Plan tab: the plan you follow, each day of its week and the sets it comes to.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The pages the Plan tab opens.
enum PlanPage: Hashable {
    case plans
    case plan(String)
    case workout(PlanPlace)
}

struct PlanTab: View {
    @EnvironmentObject var model: AppModel
    @State private var path: [PlanPage] = []

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if let following = model.book.following(on: LocalDate.today()) {
                    Screen {
                        header(following)
                    } content: {
                        PlanWeek(plan: following.plan) { path.append(.workout($0)) }
                    }
                } else if model.book.plans.isEmpty {
                    NoPlan()
                } else {
                    Screen {
                        ScreenHeader(eyebrow: "Not following a plan", title: "Plan")
                    } content: {
                        PlansList { path.append(.plan($0)) }
                    }
                }
            }
            .undoToast()
            .navigationDestination(for: PlanPage.self) { page in
                switch page {
                case .plans: PlansView { path.append(.plan($0)) }
                case .plan(let id): PlanView(id: id) { path.append(.workout($0)) }
                case .workout(let place): PlanWorkoutView(place: place) { path[path.count - 1] = .workout($0) }
                }
            }
        }
    }

    private func header(_ following: Following) -> some View {
        HeaderRows {
            Text(following.period()).label().foregroundStyle(Style.accent)
            Spacer(minLength: Space.s)
        } title: {
            Button { path.append(.plans) } label: {
                HStack(alignment: .center, spacing: Space.m) {
                    ScreenTitle(following.plan.payload.name).lineLimit(2).minimumScaleFactor(0.7)
                        .multilineTextAlignment(.leading)
                    Image(systemName: "chevron.down")
                        .font(.system(size: 12, weight: .bold))
                        .foregroundStyle(Style.secondary)
                        .frame(width: 32, height: 32)
                        .background(Style.surface, in: Circle())
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint("Opens your plans")
            .identifier(.planPlans)
            PlanSize(plan: following.plan)
        }
    }
}

/// `5 days · 51 sets · 2 cardio days` under a plan's name.
struct PlanSize: View {
    @EnvironmentObject var model: AppModel
    let plan: Plan

    var body: some View {
        let size = model.book.week(of: plan).size
        if !size.isEmpty {
            Text(size).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary).identifier(.planSize)
        }
    }
}

/// A plan's week: each day with its workout, one to add, and the body with the sets a week.
struct PlanWeek: View {
    @EnvironmentObject var model: AppModel
    let plan: Plan
    let open: (PlanPlace) -> Void
    @State private var adding = false

    var body: some View {
        let week = model.book.week(of: plan)
        let sets = week.setsPerMuscle
        Card(padding: 0) {
            ForEach(week) { day in
                Button {
                    if let place = day.workout.place { open(place) }
                } label: {
                    PlanDayRow(day: day)
                }
                .buttonStyle(.plain)
                .identifier(AccessibilityId.child(.planWorkout, "\(day.workout.session.name)_\(day.day.rawValue)"))
                RowDivider().padding(.horizontal, 18)
            }
            Button { adding = true } label: {
                HStack(spacing: Space.m) {
                    Image(systemName: "plus").font(.system(size: 15, weight: .bold)).frame(width: PlanDayRow.dayWidth)
                    Text("Workout").font(.body.weight(.medium))
                    Spacer(minLength: 0)
                }
                .foregroundStyle(Style.accent)
                .padding(.horizontal, 18)
                .frame(minHeight: 56)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Add workout")
            .identifier(.planAddWorkout)
        }
        .sheet(isPresented: $adding) {
            NewWorkoutSheet(taken: Set(plan.workouts.flatMap(\.days))) { workout in
                let written = model.change(plan) { $0.workouts = ($0.workouts ?? []) + [workout] }
                Task {
                    await written.value
                    open(PlanPlace(plan: plan.id, workout: workout.id))
                }
            }
        }
        if !sets.isEmpty {
            Card {
                VStack(spacing: Space.m) {
                    CardLabel(text: "Sets per week")
                    BodyMap(sets: sets, steps: .week).identifier(.planBodyMap)
                }
            }
        }
    }
}

/// One day of a plan: the weekday, its workout and how much it is, and what's in it.
private struct PlanDayRow: View {
    static let dayWidth: CGFloat = 40
    let day: PlanWeekday

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.m) {
            Text(day.day.name.prefix(3)).label().foregroundStyle(Style.accent)
                .frame(width: Self.dayWidth, alignment: .leading)
                .accessibilityLabel(day.day.name)
            VStack(alignment: .leading, spacing: Space.xs) {
                HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                    Text(day.workout.session.name).font(.body.weight(.semibold)).foregroundStyle(Style.text)
                    Spacer(minLength: 0)
                    Text(day.workout.amount).font(.footnote.monospacedDigit()).foregroundStyle(Style.tertiary)
                }
                if !day.workout.contents.isEmpty {
                    Text(day.workout.contents).font(.subheadline).foregroundStyle(Style.secondary)
                        .multilineTextAlignment(.leading)
                }
            }
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 14)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// The tab before a first plan.
private struct NoPlan: View {
    @EnvironmentObject var model: AppModel
    @State private var naming = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HeaderRows {
                Spacer(minLength: 0)
            } title: {
                ScreenTitle("Plan")
            }
            VStack(spacing: Space.s) {
                Loop(frames: Mascot.doze, cell: 6)
                Text("No plan yet").font(.title3.bold()).foregroundStyle(Style.text).padding(.top, Space.l)
                    .identifier(.planEmpty)
                Text("Make one here or ask your AI for one.").foregroundStyle(Style.secondary)
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .padding(.horizontal, Space.page)
        .background(Style.background)
        .toolbar(.hidden, for: .navigationBar)
        .safeAreaInset(edge: .bottom) {
            BottomAction(aboveTabBar: true) {
                Button("New plan") { naming = true }.buttonStyle(.primary).identifier(.planNew)
            }
        }
        .nameAlert("New plan", isPresented: $naming, action: "Create") { name in
            Task { await model.addPlan(name) }
        }
    }
}
