// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Everything in a workout on one screen: the clock once it's started, the warm-up's drills, then each exercise,
/// superset and part of the cardio to change, reorder, swap or take out, and the one big button that starts or takes you
/// back.
struct WorkoutOverview: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let editable: Bool
    let now: Date
    let warmUpSkipped: Bool
    let open: (String?) -> Void
    let swap: (Swapping) -> Void
    let add: (Adding) -> Void
    let primary: () -> Void
    /// The exercise or part whose numbers show under it.
    @State private var changing: String?
    @State private var typing: TargetField?

    private var running: Bool { workout.running }
    private var plannedId: String { workout.session.id }
    private var timing: String? { model.cardioClock?.slotId }

    var body: some View {
        let stations = workout.stations
        let warmUp = stations.first { $0.kind == .warmUp }
        let rows = workout.rows
        List {
            WorkoutClock(workout: workout, now: now)
                .listRowInsets(EdgeInsets(top: Space.s, leading: Space.page, bottom: 0, trailing: Space.page))
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
            if let warmUp {
                warmUpCard(warmUp)
            }
            OverviewHeader(title: rows.contains { $0.part != nil } ? "Workout" : "Exercises", trailing: setCount(rows))
            ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                card(row, at: index, of: rows.count)
            }
            .onMove { from, to in
                guard let first = from.first else { return }
                model.move(workout.moves(row: first, to: to, timing: timing), in: plannedId)
            }
            if editable {
                AddRow(title: Adding.exercise.title(workout)) { add(.exercise) }
                    .cardRow(top: rows.isEmpty, bottom: true)
                    .identifier(.workoutAddExercise)
            }
            Color.clear.frame(height: 96).listRowBackground(Color.clear).listRowSeparator(.hidden)
        }
        .overviewList()
        .animation(Motion.change, value: rows.map(\.id))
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
        .onChange(of: running) { changing = nil }
        .onChange(of: timing) { changing = nil }
        .sheet(item: $typing) { field in
            NumberPad(field) { model.retarget(workout.changes(field, to: $0), in: plannedId) }
        }
    }

    private func card(_ row: WorkoutRow, at index: Int, of count: Int) -> some View {
        let last = index == count - 1
        return RowView(workout: workout, row: row, changing: changing, swappable: editable, timing: timing, swap: swap,
                       tap: { tap(row, $0) }, type: { typing = $0 })
            .cardRow(top: index == 0, bottom: !editable && last, divider: editable || !last)
            .moveDisabled(!editable || (row.part != nil && begun(row)))
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                if editable && !begun(row) && count > 1 {
                    Button("Delete", role: .destructive) { remove(row) }
                        .tint(Style.dangerFill)
                        .identifier(.workoutDelete)
                }
            }
    }

    /// A tap shows an exercise's numbers before the workout and opens its page during it. A part of the cardio still to
    /// come shows its numbers either way.
    private func tap(_ row: WorkoutRow, _ key: String) {
        if running && (row.part == nil || begun(row)) { return open(row.station.id) }
        guard editable else { return }
        withAnimation(Motion.change) { changing = changing == key ? nil : key }
    }

    private func begun(_ row: WorkoutRow) -> Bool {
        row.started || row.isTimed(timing)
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
                if editable && !station.started && !workout.rows.isEmpty {
                    Button("Delete", role: .destructive) {
                        model.remove([station.id], in: plannedId, saying: "Warm-up removed")
                    }
                    .tint(Style.dangerFill)
                }
            }
            .identifier(.workoutWarmUp)
        ForEach(Array(station.slots.enumerated()), id: \.element.id) { index, slot in
            DrillRow(workout: workout, slot: slot, swap: editable ? swap : nil) {
                if editable && slot.logged == nil { typing = workout.targets(of: slot.effort).first }
            }
            .cardRow(top: false, bottom: !editable && index == station.slots.count - 1,
                     divider: editable || index < station.slots.count - 1)
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                if editable && slot.logged == nil {
                    Button("Delete", role: .destructive) {
                        model.remove([slot.effort.id], in: plannedId,
                                     saying: "\(workout.name(slot.activityId)) removed")
                    }
                    .tint(Style.dangerFill)
                }
            }
        }
        .onMove { from, to in
            guard let first = from.first else { return }
            let target = to > first ? to : to + 1
            model.move([(station.slots[first].effort.id, min(target, station.slots.count))], in: plannedId)
        }
        .moveDisabled(!editable)
        if editable {
            AddRow(title: "Add drill") { add(.drill) }
                .cardRow(top: false, bottom: true)
                .identifier(.workoutAddDrill)
        }
    }

    private func setCount(_ rows: [WorkoutRow]) -> String {
        let slots = rows.filter { $0.part == nil }.flatMap(\.station.working)
        guard !slots.isEmpty else { return "" }
        return running ? "\(slots.setsDone)/\(slots.sets.count) sets" : "\(slots.sets.count) sets"
    }

    private func primaryLabel(_ stations: [Station]) -> String {
        guard running else { return model.book.activeSession == nil ? "Start" : "Finish your other workout first" }
        guard let next = stations.first(where: { !$0.done && !($0.kind == .warmUp && warmUpSkipped) }) else {
            return "Finish workout"
        }
        let title = WorkoutNames.title(next, in: workout)
        let name = next.kind == .warmUp ? title.lowercased() : title
        return next.started || next.slots.contains { $0.id == timing } ? "Back to \(name)" : "Start \(name)"
    }

    /// Take out an exercise or a part you haven't started: each of its blocks.
    private func remove(_ row: WorkoutRow) {
        let name = row.part?.name ?? WorkoutNames.title(row.station, in: workout)
        model.remove(row.part.map { [$0.id] } ?? row.station.blocks.map(\.id), in: plannedId, saying: "\(name) removed")
    }
}

/// What the workout holds before the start; then the big clock: warm-up time until the first working set, then the
/// workout's. A workout that starts with cardio has no warm-up of its own to time.
private struct WorkoutClock: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let now: Date

    var body: some View {
        if workout.running, let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) {
            let onClock = workout.stations.first?.kind == .cardio
            let first = onClock ? start : workout.slots.filter { !$0.isWarmUp }.compactMap { $0.logged?.performedAt }
                .compactMap(Timestamp.date).min()
            VStack(alignment: .leading, spacing: Space.xs) {
                Text(first == nil ? "Warm-up" : "Workout").label().foregroundStyle(Style.tertiary)
                Text(Format.clock(now.timeIntervalSince(first ?? start)))
                    .font(.system(size: 64, weight: .bold).monospacedDigit())
                    .foregroundStyle(Style.text)
                    .identifier(.workoutClockTotal)
                if let first, !onClock {
                    Text("Warm-up \(Format.clock(first.timeIntervalSince(start)))")
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(Style.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .transition(.opacity.combined(with: .move(edge: .top)))
        } else {
            Text(workout.size)
                .font(.subheadline)
                .foregroundStyle(Style.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .identifier(.workoutCounts)
        }
    }
}

/// A part of the cardio, an exercise, or each exercise of a superset on its pink wash, with its numbers under it when
/// it's open to change.
private struct RowView: View {
    let workout: Workout
    let row: WorkoutRow
    let changing: String?
    let swappable: Bool
    /// The cardio step on the clock.
    let timing: String?
    let swap: (Swapping) -> Void
    /// Tapped, with the key that opens its numbers.
    let tap: (String) -> Void
    let type: (TargetField) -> Void

    var body: some View {
        if let part = row.part {
            let canSwap = swappable && !part.started && !part.steps.contains { $0.id == timing } && !part.steps[0].slot.isWarmUp
            VStack(spacing: 0) {
                OverviewRow(number: row.number, name: part.name, meta: part.meta,
                            noted: part.steps.map(\.slot).noted?.notes != nil, done: part.done,
                            nameId: AccessibilityId.child(.cardioPart, part.id),
                            swapId: AccessibilityId.child(.cardioSwap, part.id),
                            onSwap: canSwap ? {
                                guard let plan = CardioPlan(row.station, in: workout) else { return }
                                swap(.cardio(plan, timing: timing))
                            } : nil)
                    .contentShape(Rectangle())
                    .onTapGesture { tap(row.id) }
                numbers(row.id, note: part.steps.map(\.slot).noted)
            }
        } else if row.station.kind == .superset {
            VStack(spacing: 0) {
                SupersetGroup {
                    ForEach(row.station.activities, id: \.id) { item in
                        let slots = row.station.slots.filter { $0.activityId == item.id }
                        let first = slots.first
                        OverviewRow(number: item.number, name: workout.name(item.id),
                                    meta: WorkoutNames.meta(slots, swapped: first?.plannedActivityId != nil),
                                    noted: slots.noted?.notes != nil,
                                    done: !slots.isEmpty && slots.allSatisfy { $0.logged != nil }, grouped: true,
                                    nameId: AccessibilityId.child(.workoutExercise, row.id + "_" + item.id),
                                    swapId: AccessibilityId.child(.workoutSwap, item.id),
                                    onSwap: swappable ? {
                                        guard let slot = first else { return }
                                        swap(Swapping(targets: [slot.effort.id], activityId: slot.activityId,
                                                      plannedActivityId: slot.plannedActivityId))
                                    } : nil)
                            .contentShape(Rectangle())
                            .onTapGesture { tap(key(item.id)) }
                    }
                }
                ForEach(row.station.activities, id: \.id) { item in
                    numbers(key(item.id), of: item.id, note: row.station.slots.filter { $0.activityId == item.id }.noted)
                }
            }
        } else if let item = row.station.activities.first {
            VStack(spacing: 0) {
                OverviewRow(number: item.number, name: workout.name(item.id),
                            meta: WorkoutNames.meta(row.station.working,
                                                    swapped: row.station.slots.first?.plannedActivityId != nil),
                            noted: row.station.slots.noted?.notes != nil, done: row.station.done,
                            nameId: AccessibilityId.child(.workoutExercise, row.id),
                            swapId: AccessibilityId.child(.workoutSwap, item.id),
                            onSwap: swappable ? { swap(.exercise(row.station)) } : nil)
                    .contentShape(Rectangle())
                    .onTapGesture { tap(row.id) }
                numbers(row.id, note: row.station.slots.noted)
            }
        }
    }

    private func key(_ activityId: String) -> String { "\(row.id)/\(activityId)" }

    @ViewBuilder
    private func numbers(_ key: String, of activityId: String? = nil, note: PlannedEffort?) -> some View {
        if changing == key {
            VStack(spacing: 0) {
                TargetChips(rows: workout.targets(of: row, activityId: activityId), type: type)
                if let note {
                    NoteLine(effort: note, name: workout.name(note.activityId), plannedId: workout.session.id)
                }
            }
            .transition(.opacity)
        }
    }
}

/// A warm-up drill under the warm-up's row, in from the number column.
private struct DrillRow: View {
    let workout: Workout
    let slot: Slot
    let swap: ((Swapping) -> Void)?
    /// Tapped to type its time or reps.
    let type: () -> Void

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
            .contentShape(Rectangle())
            .onTapGesture(perform: type)
            .accessibilityElement(children: .combine)
            .identifier(AccessibilityId.child(.workoutDrill, slot.effort.id))
            if let swap {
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
        case .cardio: CardioPlan(station, in: workout)?.name ?? ""
        }
    }

    /// `4 sets · 5–8 reps` or `2 sets · 30 s each side`, with `swapped` beside it once it was.
    static func meta(_ slots: [Slot], swapped: Bool) -> String {
        let reps = slots.compactMap { $0.effort.metrics?["reps"]?.startingNumber }
        let sided = slots.contains { $0.side != nil || $0.perSide }
        let sets = slots.sets.count
        var parts = [sets == 1 ? "1 set" : "\(sets) sets"]
        if let low = reps.min(), let high = reps.max() {
            let each = low == high ? "\(Int(capped: low)) reps" : "\(Int(capped: low))–\(Int(capped: high)) reps"
            parts.append(each + (sided ? " each side" : ""))
        } else if sided, let first = slots.first {
            parts.append(target(first.effort.metrics) + " each side")
        }
        if swapped { parts.append("swapped") }
        return parts.joined(separator: " · ")
    }

    /// A drill's target: `30 s`, `10 reps` or `8 each side`.
    static func target(_ metrics: Metrics?) -> String {
        if let duration = metrics?["duration"]?.startingNumber {
            return duration >= 60 && duration.truncatingRemainder(dividingBy: 60) == 0
                ? "\(Int(capped: duration / 60)) min" : "\(Int(capped: duration)) s"
        }
        if let reps = metrics?["reps"]?.startingNumber { return "\(Int(capped: reps)) reps" }
        return ""
    }
}
