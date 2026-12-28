// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Everything in a workout on one screen: the clock once it's started, the warmup's drills, then each exercise,
/// superset and cardio to change, reorder, swap or take out, and the one big button that starts or takes you
/// back.
struct WorkoutOverview: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let editable: Bool
    let warmupSkipped: Bool
    let open: (String?) -> Void
    let swap: (Swapping) -> Void
    let add: (Adding) -> Void
    let primary: () -> Void
    @State private var changing: String?
    @State private var typing: TargetField?

    private var running: Bool { workout.running }
    private var timing: String? { model.cardioClock?.slotId }

    var body: some View {
        List {
            WorkoutClock(workout: workout)
                .listRowInsets(EdgeInsets(top: Space.s, leading: Space.page, bottom: 0, trailing: Space.page))
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
            WorkoutSections(workout: workout, editable: editable, warmupSkipped: warmupSkipped, open: open, swap: swap,
                            add: add, changing: $changing, typing: $typing)
            Color.clear.frame(height: 96).listRowBackground(Color.clear).listRowSeparator(.hidden)
        }
        .overviewList()
        .animation(Motion.change, value: workout.rows(timing: timing).map(\.id))
        .safeAreaInset(edge: .bottom) {
            BottomAction {
                Button(action: primary) {
                    Text(primaryLabel(workout.stations))
                }
                .buttonStyle(.primary)
                .disabled(!running && model.book.activeSession != nil)
                .identifier(running ? AccessibilityId.workoutContinue : .workoutStart)
            }
        }
        .overlay(alignment: .bottom) { UndoToast().padding(.bottom, 92) }
        .onChange(of: running) { changing = nil }
        .onChange(of: timing) { changing = nil }
        .keypad($typing, in: workout)
    }

    private func primaryLabel(_ stations: [Station]) -> String {
        guard running else { return model.book.activeSession == nil ? "Start" : "Finish your other workout first" }
        guard let next = stations.first(where: { !$0.done && !($0.kind == .warmup && warmupSkipped) }) else {
            return "Finish workout"
        }
        return WorkoutNames.button(next, in: workout, timing: timing)
    }
}

extension View {
    /// The keypad for a number of `workout` tapped to type over.
    func keypad(_ field: Binding<TargetField?>, in workout: Workout) -> some View {
        modifier(Keypad(field: field, workout: workout))
    }
}

private struct Keypad: ViewModifier {
    @EnvironmentObject var model: AppModel
    @Binding var field: TargetField?
    let workout: Workout

    func body(content: Content) -> some View {
        content.sheet(item: $field) { field in
            NumberPad(field) { model.retarget(workout.changes(field, to: $0, in: $1), in: workout.session.id) }
        }
    }
}

/// A workout's warmup drills, then each exercise, superset and cardio with its parts under it, as rows of a List to
/// change, reorder, swap or take out, for one day or in its plan.
struct WorkoutSections: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let editable: Bool
    var warmupSkipped = false
    var open: (String?) -> Void = { _ in }
    let swap: (Swapping) -> Void
    let add: (Adding) -> Void
    /// The exercise or part whose numbers show under it.
    @Binding var changing: String?
    @Binding var typing: TargetField?
    /// How long each part was as what it was before, by the part and its kind, for as long as its numbers show.
    @State private var shapes: [String: CardioShape] = [:]

    private var running: Bool { workout.running }
    private var plannedId: String { workout.session.id }
    private var timing: String? { running ? model.cardioClock?.slotId : nil }

    var body: some View {
        let warmup = workout.stations.first { $0.kind == .warmup }
        let rows = workout.rows(timing: timing).filter { editable || $0.role != .addPart }
        if let warmup {
            warmupCard(warmup)
        }
        if workout.place == nil || warmup != nil {
            OverviewHeader(title: "Exercises", trailing: setCount(rows))
        }
        ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
            card(row, at: index, in: rows)
        }
        .onMove { from, to in
            guard let first = from.first else { return }
            model.move(workout.moves(row: first, to: to, timing: timing), in: plannedId)
        }
        if editable {
            AddRow(title: "Exercise") { add(.exercise) }
                .accessibilityLabel("Add exercise")
                .cardRow(top: rows.isEmpty, bottom: true)
                .identifier(.workoutAddExercise)
                .onChange(of: workout.cardio.flatMap(\.parts).map(\.id)) { before, after in
                    let new = after.filter { !before.contains($0) }
                    if new.count == 1 { withAnimation(Motion.change) { changing = new[0] } }
                }
                .onChange(of: changing) { shapes = [:] }
        }
    }

    private func card(_ row: WorkoutRow, at index: Int, in rows: [WorkoutRow]) -> some View {
        let last = index == rows.count - 1
        let ends = row.role == .addPart || row.isPart && !last && !rows[index + 1].isPart && rows[index + 1].role != .addPart
        return RowView(workout: workout, row: row, first: index == 0 || !rows[index - 1].isPart,
                       last: last || !rows[index + 1].isPart, changing: changing, swappable: editable,
                       timing: timing, swap: swap, add: add, tap: { tap(row, $0) },
                       type: { typing = $0 }, turn: turn)
            .cardRow(top: index == 0, bottom: !editable && last, divider: row.role != .title && (editable || !last), wide: ends)
            .moveDisabled(!editable || row.role == .addPart || (row.plan != nil && row.begun(timing)))
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                if editable && canRemove(row, from: rows) {
                    Button("Delete", role: .destructive) { remove(row) }
                        .tint(Style.dangerFill)
                        .identifier(.workoutDelete)
                }
            }
    }

    /// A tap shows an exercise's numbers before the workout and opens its page during it. A part of the cardio still to
    /// come shows its numbers either way.
    private func tap(_ row: WorkoutRow, _ key: String) {
        if running && (row.part == nil || row.begun(timing)) { return open(row.station.id) }
        guard editable else { return }
        withAnimation(Motion.change) { changing = changing == key ? nil : key }
    }

    private func turn(_ part: CardioPart, into kind: CardioPart.Kind) {
        shapes["\(part.id)/\(part.kind.rawValue)"] = part.shape
        model.turn(part.id, into: kind, shape: shapes["\(part.id)/\(kind.rawValue)"], in: plannedId)
    }

    /// Nothing of it is done, and it isn't all there is.
    private func canRemove(_ row: WorkoutRow, from rows: [WorkoutRow]) -> Bool {
        guard row.role != .addPart, !row.begun(timing) else { return false }
        return row.isPart || rows.filter { !$0.isPart && $0.role != .addPart }.count > 1
    }

    @ViewBuilder
    private func warmupCard(_ station: Station) -> some View {
        OverviewHeader(title: "Warmup", trailing: drillCount(station)).identifier(.workoutWarmup)
        ForEach(Array(station.slots.enumerated()), id: \.element.id) { index, slot in
            DrillRow(workout: workout, slot: slot, first: index == 0,
                     onSwap: editable ? action(Swapping.left([slot], in: station)) : nil) {
                if running {
                    open(station.id)
                } else if editable {
                    typing = workout.targets(of: slot.effort).first
                }
            }
            .cardRow(top: index == 0, bottom: !editable && index == station.slots.count - 1,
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
            AddRow(title: "Drill") { add(.drill) }
                .accessibilityLabel("Add drill")
                .cardRow(top: false, bottom: true)
                .identifier(.workoutAddDrill)
        }
    }

    private func action(_ swapping: Swapping?) -> (() -> Void)? {
        swapping.map { swapping in { swap(swapping) } }
    }

    private func drillCount(_ station: Station) -> String {
        let done = station.slots.filter { $0.logged != nil }.count
        let drills = Format.drills(station.slots.count)
        if warmupSkipped && done == 0 { return "Skipped" }
        return running ? "\(done)/\(drills)" : drills
    }

    private func setCount(_ rows: [WorkoutRow]) -> String {
        let slots = rows.filter { $0.role == .lift }.flatMap(\.station.working)
        guard !slots.isEmpty else { return "" }
        return running ? "\(slots.setsDone)/\(slots.sets.count) sets" : "\(slots.sets.count) sets"
    }

    /// Take out an exercise, a cardio or a part of one you haven't started: each of its blocks.
    private func remove(_ row: WorkoutRow) {
        let part = row.isPart ? row.part : nil
        let name = part?.kind.title ?? WorkoutNames.title(row.station, in: workout)
        model.remove(part.map { [$0.id] } ?? row.station.blocks.map(\.id), in: plannedId, saying: "\(name) removed")
    }
}

/// What the workout holds before the start; then the big clock since Start, as at the top of every page. It says Warmup
/// until the first working set or cardio step, and how long that took from then on. A workout of only cardio has no
/// warmup of its own to time.
private struct WorkoutClock: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout

    var body: some View {
        if workout.running, let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) {
            let first = workout.onlyCardio ? start : workout.workBegan(clock: model.cardioClock)
            TimelineView(.periodic(from: .now, by: 1)) { context in
                VStack(alignment: .leading, spacing: Space.xs) {
                    Text(first == nil ? "Warmup" : "Workout").label().foregroundStyle(Style.tertiary)
                    EdgeText(Format.clock(context.date.timeIntervalSince(start)), .points(64))
                        .identifier(.workoutClockTotal)
                    if let first, !workout.onlyCardio {
                        Text("Warmup \(Format.clock(first.timeIntervalSince(start)))")
                            .font(.subheadline.monospacedDigit())
                            .foregroundStyle(Style.secondary)
                    }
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

/// A cardio or a part of it, an exercise, or each exercise of a superset on its pink wash, with its numbers under it
/// when it's open to change.
private struct RowView: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let row: WorkoutRow
    /// No part of the same cardio comes before it.
    let first: Bool
    /// No part of the same cardio follows.
    let last: Bool
    let changing: String?
    let swappable: Bool
    /// The cardio step on the clock.
    let timing: String?
    let swap: (Swapping) -> Void
    let add: (Adding) -> Void
    /// Tapped, with the key that opens its numbers.
    let tap: (String) -> Void
    let type: (TargetField) -> Void
    let turn: (CardioPart, CardioPart.Kind) -> Void

    var body: some View {
        if let plan = row.plan { cardio(plan) } else { lift }
    }

    @ViewBuilder
    private func cardio(_ plan: CardioPlan) -> some View {
        switch row.role {
        case .title:
            OverviewRow(number: row.number, name: plan.name, meta: plan.progress, done: plan.station.done,
                        nameId: AccessibilityId.child(.cardioTitle, plan.station.id))
                .contentShape(Rectangle())
                .onTapGesture { tap(plan.main.id) }
        case .cardio(let part):
            VStack(spacing: 0) {
                OverviewRow(number: row.number, name: plan.name, meta: part.summary,
                            noted: part.steps.map(\.slot).noted?.notes != nil, done: part.done,
                            nameId: AccessibilityId.child(.cardioPart, part.id),
                            swapId: AccessibilityId.child(.cardioSwap, part.id), onSwap: onSwap(part, plan))
                    .contentShape(Rectangle())
                    .onTapGesture { tap(part.id) }
                numbers(part.id, of: part, note: part.steps.map(\.slot).noted, addsPart: !row.begun(timing))
            }
        case .part(let part):
            VStack(spacing: 0) {
                PartRow(part: part, first: first, last: last, now: part.steps.contains { $0.id == timing },
                        noted: part.steps.map(\.slot).noted?.notes != nil, onSwap: onSwap(part, plan))
                    .contentShape(Rectangle())
                    .onTapGesture { tap(part.id) }
                numbers(part.id, of: part, note: part.steps.map(\.slot).noted)
                    .background(alignment: .leading) {
                        if !last { PartLine().frame(width: 30) }
                    }
            }
        case .addPart:
            addPart
        case .lift:
            EmptyView()
        }
    }

    private var addPart: some View {
        AddLine(title: "Part") { add(.part(of: row.station.id)) }
            .padding(.leading, 30 + Space.m)
            .accessibilityLabel("Add part")
            .identifier(AccessibilityId.child(.workoutAddPart, row.station.id))
    }

    private func onSwap(_ part: CardioPart, _ plan: CardioPlan) -> (() -> Void)? {
        guard swappable, let swapping = Swapping.cardio(part, in: plan) else { return nil }
        return { swap(swapping) }
    }

    @ViewBuilder
    private var lift: some View {
        if row.station.kind == .superset {
            VStack(spacing: 0) {
                SupersetGroup {
                    ForEach(row.station.activities, id: \.id) { item in
                        let slots = row.station.slots.filter { $0.activityId == item.id }
                        let first = slots.first
                        OverviewRow(number: item.number, name: workout.name(item.id),
                                    meta: WorkoutNames.meta(slots, swapped: first?.plannedActivityId != nil),
                                    load: load(slots), raised: slots.raised(workout.weights),
                                    noted: slots.noted?.notes != nil,
                                    done: !slots.isEmpty && slots.allSatisfy { $0.logged != nil }, grouped: true,
                                    nameId: AccessibilityId.child(.workoutExercise, row.id + "_" + item.id),
                                    swapId: AccessibilityId.child(.workoutSwap, item.id),
                                    onSwap: onSwap(slots))
                            .contentShape(Rectangle())
                            .onTapGesture { tap(key(item.id)) }
                    }
                }
                ForEach(row.station.activities, id: \.id) { item in
                    let slots = row.station.slots.filter { $0.activityId == item.id }
                    numbers(key(item.id), activityId: item.id, note: slots.noted, last: slots.lastTime(workout.weights))
                }
            }
        } else if let item = row.station.activities.first {
            VStack(spacing: 0) {
                OverviewRow(number: item.number, name: workout.name(item.id),
                            meta: WorkoutNames.meta(row.station.slots,
                                                    swapped: row.station.slots.first?.plannedActivityId != nil),
                            load: load(row.station.slots), raised: row.station.slots.raised(workout.weights),
                            noted: row.station.slots.noted?.notes != nil, done: row.station.done,
                            nameId: AccessibilityId.child(.workoutExercise, row.id),
                            swapId: AccessibilityId.child(.workoutSwap, item.id),
                            onSwap: onSwap(row.station.slots))
                    .contentShape(Rectangle())
                    .onTapGesture { tap(row.id) }
                numbers(row.id, note: row.station.slots.noted, last: row.station.slots.lastTime(workout.weights))
            }
        }
    }

    /// The weight of its working sets, or of its warmup's when there are no others.
    private func load(_ slots: [Slot]) -> String? { slots.counted.load }

    private func key(_ activityId: String) -> String { "\(row.id)/\(activityId)" }

    private func onSwap(_ slots: [Slot]) -> (() -> Void)? {
        guard swappable, let swapping = Swapping.left(slots, in: row.station) else { return nil }
        return { swap(swapping) }
    }

    @ViewBuilder
    private func numbers(_ key: String, activityId: String? = nil, of part: CardioPart? = nil, note: PlannedEffort?,
                         last: String? = nil, addsPart: Bool = false) -> some View {
        if changing == key {
            VStack(alignment: .leading, spacing: 0) {
                if let part, part.isOne {
                    KindSwitch(kind: part.kind, allowed: { workout.canTurn(part, into: $0, timing: timing) }) { turn(part, $0) }
                        .padding(.trailing, 10)
                        .padding(.bottom, Space.s)
                }
                TargetChips(rows: workout.targets(of: row, activityId: activityId), type: type) { field, value in
                    model.retarget(workout.changes(field, to: value), in: workout.session.id)
                }
                if let last {
                    Text(last).font(.footnote.monospacedDigit()).foregroundStyle(Style.tertiary)
                        .padding(.leading, 2)
                        .padding(.bottom, Space.m)
                        .identifier(AccessibilityId.child(.workoutLast, row.id))
                }
                if let note {
                    NoteLine(effort: note, name: workout.name(note.activityId), plannedId: workout.session.id)
                }
                if addsPart { addPart }
            }
            .transition(.opacity)
        }
    }
}

/// A warmup drill, its name in line with the exercises'. The first is numbered 00.
private struct DrillRow: View {
    let workout: Workout
    let slot: Slot
    let first: Bool
    let onSwap: (() -> Void)?
    let tap: () -> Void

    var body: some View {
        HStack(spacing: Space.m) {
            Group {
                if slot.logged != nil {
                    RowCheck()
                } else if first {
                    Text("00")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(Style.tertiary)
                } else {
                    Color.clear
                }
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
            .onTapGesture(perform: tap)
            .accessibilityElement(children: .combine)
            .identifier(AccessibilityId.child(.workoutDrill, slot.effort.id))
            if let onSwap {
                SwapArrows(name: workout.name(slot.activityId), id: AccessibilityId.child(.workoutSwap, slot.effort.id),
                           swap: onSwap)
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
        case .warmup: "Warmup"
        case .exercise, .superset: station.activities.map { workout.name($0.id) }.joined(separator: " + ")
        case .cardio: CardioPlan(station, in: workout)?.name ?? ""
        }
    }

    /// `Start warmup`, `Back to Treadmill Run` or `Start Goblet Squat`: what goes to `station`, with the cardio step
    /// `timing` on the clock.
    static func button(_ station: Station, in workout: Workout, timing: String?) -> String {
        let title = title(station, in: workout)
        let name = station.kind == .warmup ? title.lowercased() : title
        return (station.started || station.slots.contains { $0.id == timing } ? "Back to " : "Start ") + name
    }

    /// `4 sets · 5–8 reps`, `3 sets · 10, 8, 6 reps` or `2 sets · 30 s each side`, with `swapped` beside it once it was.
    /// Warmup sets only count when there are no others.
    static func meta(_ all: [Slot], swapped: Bool) -> String {
        let slots = all.counted
        let noun = slots.first?.isWarmup == true ? "warmup set" : "set"
        let sided = slots.contains { $0.side != nil || $0.perSide }
        let sets = slots.sets.count
        var parts = [sets == 1 ? "1 \(noun)" : "\(sets) \(noun)s"]
        if let reps = slots.reps {
            parts.append("\(reps) reps" + (sided ? " each side" : ""))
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
