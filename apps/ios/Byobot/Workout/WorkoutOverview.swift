// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Everything in a workout on one screen: the clock once it's started, the warm-up's drills, then each exercise and
/// superset to open, reorder, swap or take out, and the one big button that starts or takes you back.
struct WorkoutOverview: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let running: Bool
    let now: Date
    let warmUpSkipped: Bool
    let open: (String?) -> Void
    let swap: (Swapping) -> Void
    let add: (Adding) -> Void
    let primary: () -> Void

    var body: some View {
        let stations = workout.stations
        let warmUp = stations.first { $0.kind == .warmUp }
        let exercises = stations.filter { $0.kind != .warmUp }
        List {
            WorkoutClock(workout: workout, running: running, now: now)
                .listRowInsets(EdgeInsets(top: Space.s, leading: Space.page, bottom: 0, trailing: Space.page))
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
            if let warmUp {
                warmUpCard(warmUp)
            }
            OverviewHeader(title: "Exercises", trailing: setCount(exercises))
            ForEach(Array(exercises.enumerated()), id: \.element.id) { index, station in
                StationRow(workout: workout, station: station, swap: swap)
                    .contentShape(Rectangle())
                    .onTapGesture { open(station.id) }
                    .cardRow(top: index == 0, bottom: false, divider: true)
                    .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                        if running && !station.started {
                            Button("Delete", role: .destructive) { remove(station) }
                                .tint(Style.dangerFill)
                        }
                    }
            }
            .onMove { from, to in
                guard running, let first = from.first else { return }
                let target = to > first ? to - 1 : to
                guard exercises.indices.contains(target) else { return }
                let index = stations.firstIndex { $0.id == exercises[target].id } ?? target
                model.move(workout.moves(exercises[first], to: index))
            }
            .moveDisabled(!running)
            if running {
                AddRow(title: "Add exercise") { add(.exercise) }
                    .cardRow(top: exercises.isEmpty, bottom: true)
                    .identifier(.workoutAddExercise)
            } else {
                Color.clear.frame(height: 8).cardRow(top: exercises.isEmpty, bottom: true)
            }
            Color.clear.frame(height: 96).listRowBackground(Color.clear).listRowSeparator(.hidden)
        }
        .overviewList()
        .animation(Motion.change, value: stations.map(\.id))
        .safeAreaInset(edge: .bottom) {
            BottomAction {
                Button(action: primary) {
                    Text(primaryLabel(stations)).lineLimit(1)
                }
                .buttonStyle(.primary)
                .disabled(!running && model.book.activeSession != nil)
                .identifier(running ? AccessibilityId.workoutContinue : .workoutStart)
            }
        }
        .overlay(alignment: .bottom) { UndoToast().padding(.bottom, 92) }
    }

    @ViewBuilder
    private func warmUpCard(_ station: Station) -> some View {
        OverviewHeader(title: "Warm-up")
        let done = station.slots.filter { $0.logged != nil }.count
        let meta = station.done ? "\(Format.drills(station.slots.count)) · done"
            : (running && done > 0 ? "\(done)/\(station.slots.count) drills"
               : (warmUpSkipped ? "Skipped" : Format.drills(station.slots.count)))
        OverviewRow(number: 0, name: "Warm-up", meta: meta, done: station.done)
            .contentShape(Rectangle())
            .onTapGesture { open(station.id) }
            .cardRow(top: true, bottom: false, divider: true)
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                if running && !station.started {
                    Button("Delete", role: .destructive) {
                        model.remove(station.id, saying: "Warm-up removed")
                    }
                    .tint(Style.dangerFill)
                }
            }
            .identifier(.workoutWarmUp)
        ForEach(station.slots) { slot in
            DrillRow(workout: workout, slot: slot, swap: swap)
                .cardRow(top: false, bottom: false, divider: true)
                .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                    if running && slot.logged == nil {
                        Button("Delete", role: .destructive) {
                            model.remove(slot.effort.id, saying: "\(workout.name(slot.activityId)) removed")
                        }
                        .tint(Style.dangerFill)
                    }
                }
        }
        .onMove { from, to in
            guard running, let first = from.first else { return }
            let target = to > first ? to : to + 1
            model.move([(station.slots[first].effort.id, min(target, station.slots.count))])
        }
        .moveDisabled(!running)
        if running {
            AddRow(title: "Add drill") { add(.drill) }
                .cardRow(top: false, bottom: true)
                .identifier(.workoutAddDrill)
        } else {
            Color.clear.frame(height: 8).cardRow(top: false, bottom: true)
        }
    }

    private func setCount(_ stations: [Station]) -> String {
        let sets = stations.flatMap(\.working)
        let done = sets.filter { $0.logged != nil }.count
        return running ? "\(done)/\(sets.count) sets" : "\(sets.count) sets"
    }

    private func primaryLabel(_ stations: [Station]) -> String {
        guard running else { return model.book.activeSession == nil ? "Start" : "Finish your other workout first" }
        if let warmUp = stations.first(where: { $0.kind == .warmUp }), !warmUp.done, !warmUpSkipped {
            return warmUp.started ? "Back to warm-up" : "Start warm-up"
        }
        guard let next = stations.first(where: { $0.kind != .warmUp && !$0.done }) else { return "Finish workout" }
        let name = WorkoutNames.title(next, in: workout)
        return next.started ? "Back to \(name)" : "Start \(name)"
    }

    /// Take out an exercise you haven't started: each of its blocks.
    private func remove(_ station: Station) {
        let name = WorkoutNames.title(station, in: workout)
        for block in station.blocks.reversed() {
            model.remove(block.id, saying: "\(name) removed")
        }
    }
}

/// The big clock over the overview: warm-up time until the first working set, then the workout's.
private struct WorkoutClock: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let running: Bool
    let now: Date

    var body: some View {
        if running, let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) {
            let first = workout.slots.filter { !$0.isWarmUp }.compactMap { $0.logged?.performedAt }
                .compactMap(Timestamp.date).min()
            VStack(alignment: .leading, spacing: Space.xs) {
                Text(first == nil ? "Warm-up" : "Workout").label().foregroundStyle(Style.tertiary)
                Text(Format.clock(now.timeIntervalSince(first ?? start)))
                    .font(.system(size: 64, weight: .bold).monospacedDigit())
                    .foregroundStyle(Style.text)
                    .identifier(.workoutClockTotal)
                if let first {
                    Text("Warm-up \(Format.clock(first.timeIntervalSince(start)))")
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(Style.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .transition(.opacity.combined(with: .move(edge: .top)))
        } else {
            let sets = workout.stations.filter { $0.kind != .warmUp }.flatMap(\.working).count
            Text("\(workout.stations.filter { $0.kind != .warmUp }.count) exercises · \(sets) sets")
                .font(.subheadline)
                .foregroundStyle(Style.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .identifier(.workoutCounts)
        }
    }
}

/// An exercise, or each exercise of a superset on its pink wash, as the overview lists it.
private struct StationRow: View {
    let workout: Workout
    let station: Station
    let swap: (Swapping) -> Void

    var body: some View {
        if station.kind == .superset {
            SupersetGroup {
                ForEach(station.activities, id: \.id) { item in
                    let slots = station.slots.filter { $0.activityId == item.id }
                    let first = slots.first
                    OverviewRow(number: item.number, name: workout.name(item.id),
                                meta: WorkoutNames.meta(slots, swapped: first?.plannedActivityId != nil),
                                done: !slots.isEmpty && slots.allSatisfy { $0.logged != nil }, grouped: true,
                                nameId: AccessibilityId.child(.workoutExercise, station.id),
                                swapId: AccessibilityId.child(.workoutSwap, item.id),
                                onSwap: {
                                    guard let slot = first else { return }
                                    swap(Swapping(targets: [slot.effort.id], activityId: slot.activityId,
                                                  plannedActivityId: slot.plannedActivityId))
                                })
                }
            }
        } else if let item = station.activities.first {
            let swapped = station.slots.first?.plannedActivityId
            OverviewRow(number: item.number, name: workout.name(item.id),
                        meta: WorkoutNames.meta(station.working, swapped: swapped != nil), done: station.done,
                        nameId: AccessibilityId.child(.workoutExercise, station.id),
                        swapId: AccessibilityId.child(.workoutSwap, item.id),
                        onSwap: { swap(.exercise(station)) })
        }
    }
}

/// A warm-up drill under the warm-up's row, in from the number column.
private struct DrillRow: View {
    let workout: Workout
    let slot: Slot
    let swap: (Swapping) -> Void

    var body: some View {
        HStack(spacing: Space.m) {
            Group {
                if slot.logged != nil { RowCheck() } else { Color.clear }
            }
            .frame(width: 30, height: 20)
            VStack(alignment: .leading, spacing: 2) {
                Text(workout.name(slot.activityId))
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(slot.logged == nil ? Style.text : Style.tertiary)
                    .lineLimit(2)
                Text(WorkoutNames.target(slot.effort.metrics)).font(.footnote).foregroundStyle(Style.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            .identifier(AccessibilityId.child(.workoutDrill, slot.effort.id))
            Button {
                swap(Swapping(targets: [slot.effort.id], activityId: slot.activityId,
                              plannedActivityId: slot.plannedActivityId))
            } label: {
                Image(systemName: "arrow.left.arrow.right")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(Style.secondary)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Swap \(workout.name(slot.activityId))")
            .identifier(AccessibilityId.child(.workoutSwap, slot.effort.id))
        }
        .padding(.vertical, 7)
        .frame(minHeight: 48)
    }
}

/// How the workout names and sums up its pages.
enum WorkoutNames {
    static func title(_ station: Station, in workout: Workout) -> String {
        switch station.kind {
        case .warmUp: "Warm-up"
        case .exercise, .superset: station.activities.map { workout.name($0.id) }.joined(separator: " + ")
        }
    }

    /// `4 sets · 5–8 reps`, or `swapped` beside it.
    static func meta(_ slots: [Slot], swapped: Bool) -> String {
        let reps = slots.compactMap { $0.effort.metrics?["reps"]?.startingNumber }
        var parts = [slots.count == 1 ? "1 set" : "\(slots.count) sets"]
        if let low = reps.min(), let high = reps.max() {
            parts.append(low == high ? "\(Int(low)) reps" : "\(Int(low))–\(Int(high)) reps")
        }
        if swapped { parts.append("swapped") }
        return parts.joined(separator: " · ")
    }

    /// A drill's target: `30 s`, `10 reps` or `8 each side`.
    static func target(_ metrics: Metrics?) -> String {
        if let duration = metrics?["duration"]?.startingNumber {
            return duration >= 60 && duration.truncatingRemainder(dividingBy: 60) == 0
                ? "\(Int(duration / 60)) min" : "\(Int(duration)) s"
        }
        if let reps = metrics?["reps"]?.startingNumber { return "\(Int(reps)) reps" }
        return ""
    }
}
