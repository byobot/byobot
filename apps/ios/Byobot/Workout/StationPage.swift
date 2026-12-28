// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// One page of the workout: the warmup, or an exercise or superset with its sets.
struct StationPage: View {
    let workout: Workout
    let station: Station
    let resting: Bool
    @Binding var warmupSkipped: Bool
    let swap: (Swapping) -> Void
    let skip: () -> Void

    var body: some View {
        if station.kind == .warmup {
            WarmupPage(workout: workout, station: station, skipped: $warmupSkipped, skip: skip)
        } else {
            ExercisePage(workout: workout, station: station, resting: resting, swap: swap)
        }
    }
}

/// An exercise's sets, or a superset's rounds, with the set you're on as a card to type or nudge and log.
private struct ExercisePage: View {
    @EnvironmentObject var model: AppModel
    @AppStorage(EffortScale.storageKey) private var scale = EffortScale.feel
    let workout: Workout
    let station: Station
    let resting: Bool
    let swap: (Swapping) -> Void
    /// A set you tapped to change.
    @State private var editing: String?
    /// Log was pressed: the effort chips show in its place.
    @State private var picking = false
    @State private var typing: Typing?
    /// In a superset, the exercise you tapped.
    @State private var focus: String?
    @State private var warmupsOpen = false
    @State private var info = false

    private enum Mode { case current, future, logged }

    private enum Row: Identifiable {
        case set(Slot)
        case round([Slot])
        case folded(Int)
        case addWarmup

        var id: String {
            switch self {
            case .set(let slot): slot.id
            case .round(let slots): "round:" + slots.map(\.id).joined(separator: ",")
            case .folded: "folded"
            case .addWarmup: "add_warmup"
            }
        }
    }

    private var superset: Bool { station.kind == .superset }

    /// The exercise open on the page: in a superset, the one you tapped, else the one up next.
    private var open: String {
        if let focus, station.slots.contains(where: { $0.activityId == focus }) { return focus }
        return station.next?.activityId ?? station.activities.first?.id ?? ""
    }

    private var mine: [Slot] { station.slots.filter { $0.activityId == open } }
    private var mineNext: Slot? { mine.first { $0.logged == nil } }

    /// The set on the card: the one you tapped, the set a rest follows, else the open exercise's next.
    private var target: Slot? {
        if let editing, let slot = station.slots.first(where: { $0.id == editing }) { return slot }
        if resting, let after = model.rest?.after, let slot = station.slots.first(where: { $0.id == after }) {
            return slot
        }
        return mineNext
    }

    private var restShown: Bool { resting && station.next != nil }
    /// The rest covers the card, unless you tapped a set to change.
    private var restOnCard: Bool { restShown && editing == nil }

    private var clock: (running: RunningClock, phases: IntervalClock)? {
        guard let running = model.clock, running.slotIds.contains(where: { id in station.slots.contains { $0.id == id } }),
              let phases = model.intervalClock(running) else { return nil }
        return (running, phases)
    }

    var body: some View {
        let target = self.target
        let before = rowsBefore(target)
        let restRow = restShown && editing != nil
        VStack(alignment: .leading, spacing: 14) {
            header
            ScrollViewReader { proxy in
                List {
                    ForEach(before) { row($0, target: target, line: !(restShown && $0.id == before.last?.id)) }
                    if restRow {
                        RestPillRow().cardRow(afterRows: !before.isEmpty)
                    }
                    if let clock {
                        ClockPill(clock: clock.phases, startedAt: clock.running.startedAt)
                            .cardRow(afterRows: !before.isEmpty || restRow)
                            .id("card")
                    } else if let target {
                        card(target)
                            .overlay {
                                if restOnCard, let rest = model.rest {
                                    GeometryReader { box in
                                        RestPill(rest: rest, fills: true)
                                            .frame(width: box.size.width, height: box.size.height)
                                    }
                                }
                            }
                            .cardRow(afterRows: !before.isEmpty || restRow)
                            .id("card")
                    }
                    ForEach(rowsAfter(target)) { row($0, target: target) }
                    if !station.beforeSwap {
                        AddRow(title: "Set", action: addSet)
                            .plainRow()
                            .identifier(.workoutAddSet)
                    }
                }
                .overviewList()
                .scrollBounceBehavior(.basedOnSize)
                .animation(Motion.change, value: station.slots.map(\.logged?.id))
                .onChange(of: target?.id) { withAnimation(Motion.change) { proxy.scrollTo("card") } }
            }
            footer(target)
                .frame(maxWidth: .infinity, minHeight: 56, maxHeight: 56, alignment: .bottom)
                .padding(.horizontal, Space.page)
                .padding(.trailing, 14)
        }
        .padding(.top, Space.l)
        .onChange(of: station.next?.id) {
            editing = nil
            picking = false
            focus = nil
        }
        .onChange(of: resting) { if resting { picking = false } }
        .sheet(item: $typing) { typing in
            NumberPad(title: typing.title, start: typing.start, unit: typing.unit,
                      entry: typing.field == "reps" ? .whole : .decimal) {
                set(typing.field, to: .exact(typing.field == "reps" ? $0.rounded() : $0, unit: unit(typing)),
                    on: typing.slot)
            }
        }
        .sheet(isPresented: $info) { EffortInfoSheet() }
    }

    private var header: some View {
        let number = station.activities.first { $0.id == open }?.number ?? 0
        let name = workout.name(open)
        let size: CGFloat = name.count > 24 ? (superset ? 22 : 24) : (superset ? 26 : 30)
        return VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .top, spacing: 12) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(String(format: "%02d", number))
                        .font(.footnote.weight(superset ? .bold : .semibold).monospacedDigit())
                        .foregroundStyle(superset ? Style.accent : Style.tertiary)
                    Text(name)
                        .font(.system(size: size, weight: .bold))
                        .foregroundStyle(Style.text)
                        .lineLimit(3)
                        .fixedSize(horizontal: false, vertical: true)
                        .identifier(.workoutPageTitle)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if let noted = mine.noted {
                    NoteButton(effort: noted, name: name, plannedId: workout.session.id)
                }
                if let swapping = Swapping.left(mine, in: station) {
                    Button {
                        swap(swapping)
                    } label: {
                        Label("Swap", systemImage: "arrow.left.arrow.right")
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(Style.text)
                            .padding(.horizontal, 12)
                            .frame(height: 34)
                            .background(Style.raised, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Swap \(name)")
                    .identifier(.workoutSwap)
                }
            }
            if !superset {
                Text(meta).foregroundStyle(Style.secondary)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
                    .identifier(.workoutPageMeta)
            }
        }
        .padding(.horizontal, Space.page)
        .padding(.trailing, 14)
    }

    /// `4 sets · 5 reps`, and what it stands in for once swapped.
    private var meta: String {
        let swapped = mine.first?.plannedActivityId
        let text = WorkoutNames.meta(mine, swapped: false)
        return swapped.map { "\(text) (for \(workout.name($0)))" } ?? text
    }

    private func rowsBefore(_ target: Slot?) -> [Row] {
        let covered = restOnCard ? target?.id : nil
        if superset {
            return station.rounds.filter { round in
                round.allSatisfy { $0.logged != nil } && !round.contains { $0.id == covered }
            }.map(Row.round)
        }
        let logged = mine.filter { $0.logged != nil }
        let shown = logged.filter { $0.id != covered }
        let warmups = mine.filter(\.isWarmup)
        let foldable = !warmups.isEmpty && warmups.allSatisfy { $0.logged != nil } && logged.contains { !$0.isWarmup }
        var rows: [Row] = foldable
            ? [.folded(warmups.count)] + shown.filter { warmupsOpen || !$0.isWarmup }.map(Row.set)
            : shown.map(Row.set)
        if canAddWarmup, !mine.contains(where: { $0.isWarmup && $0.logged == nil }) { rows.append(.addWarmup) }
        return rows
    }

    private func rowsAfter(_ target: Slot?) -> [Row] {
        if superset { return station.rounds.filter { !$0.allSatisfy { $0.logged != nil } }.map(Row.round) }
        let shown = target.flatMap { mode($0) == .current ? $0.id : nil }
        var rows = mine.filter { $0.logged == nil && $0.id != shown }.map(Row.set)
        if canAddWarmup, mine.contains(where: { $0.isWarmup && $0.logged == nil }) {
            let lastWarmup = rows.lastIndex { if case .set(let slot) = $0 { slot.isWarmup } else { false } }
            rows.insert(.addWarmup, at: lastWarmup.map { $0 + 1 } ?? 0)
        }
        return rows
    }

    /// Warmup sets can be added until the first working set is logged.
    private var canAddWarmup: Bool {
        !superset && !station.beforeSwap && !mine.contains { !$0.isWarmup && $0.logged != nil }
    }

    @ViewBuilder
    private func row(_ row: Row, target: Slot?, line: Bool = true) -> some View {
        switch row {
        case .set(let slot):
            SetRow(label: label(slot, short: true), text: Self.text(values(slot), timed: slot.isTimed),
                   previous: previous(slot).map { Self.text($0, timed: slot.isTimed) },
                   rir: slot.logged?.payload.metrics?["rir"]?.value?.number, done: slot.logged != nil,
                   warmup: slot.isWarmup, beat: beat(slot), on: target?.id == slot.id && editing == slot.id,
                   side: slot.side, line: line)
                .contentShape(Rectangle())
                .onTapGesture { toggle(slot) }
                .plainRow()
                .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                    Button(role: .destructive) { delete(slot) } label: { Text("Delete") }
                }
                .identifier(AccessibilityId.child(.workoutSetRow, slot.id))
        case .round(let slots):
            RoundRow(number: (station.rounds.firstIndex(of: slots) ?? 0) + 1, cells: slots.map { slot in
                RoundRow.Cell(id: slot.id, text: Self.text(values(slot), timed: slot.isTimed),
                              previous: previous(slot).map { Self.text($0, timed: slot.isTimed) },
                              rir: slot.logged?.payload.metrics?["rir"]?.value?.number, done: slot.logged != nil,
                              on: target?.id == slot.id, beat: beat(slot)) {
                    focus = slot.activityId
                    toggle(slot)
                }
            }, line: line)
            .plainRow()
            .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                if slots.allSatisfy({ $0.logged == nil }), let slot = slots.first {
                    Button(role: .destructive) { delete(slot) } label: { Text("Delete") }
                }
            }
        case .folded(let count):
            Button {
                withAnimation(Motion.change) { warmupsOpen.toggle() }
            } label: {
                HStack(spacing: 12) {
                    Text("W").font(.footnote.weight(.semibold)).foregroundStyle(Style.tertiary).frame(width: 18)
                    Text(count == 1 ? "1 warmup" : "\(count) warmups").font(.subheadline).foregroundStyle(Style.secondary)
                    Image(systemName: "chevron.down")
                        .font(.caption.weight(.bold))
                        .foregroundStyle(Style.tertiary)
                        .rotationEffect(.degrees(warmupsOpen ? 180 : 0))
                    Spacer()
                    RowCheck()
                }
                .frame(height: 36)
                .padding(.horizontal, 6)
                .overlay(alignment: .bottom) { Rectangle().fill(Style.line).frame(height: 1).opacity(line ? 1 : 0) }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .plainRow()
            .identifier(.workoutWarmupSets)
        case .addWarmup:
            AddRow(title: "Warmup set", action: addWarmup)
                .plainRow()
                .identifier(.workoutAddWarmupSet)
        }
    }

    private func card(_ slot: Slot) -> some View {
        let mode = mode(slot)
        let trailing: SetCard.Trailing = if picking && mode == .current {
            .info({ info = true })
        } else if editing == slot.id && mode != .current {
            .done({ close() })
        } else if editing == nil, let text = previousLabel(slot) {
            .previous(text)
        } else {
            .none
        }
        return SetCard(label: label(slot, short: false), side: slot.side, trailing: trailing, fields: fields(slot),
                       values: shown(slot),
                       typing: typing?.slot.id == slot.id ? typing?.field : nil,
                       onType: { field in typing = Typing(slot: slot, field: field, measure: shown(slot)[field]) },
                       onNudge: { field, direction in nudge(field, direction, on: slot) },
                       onHeader: editing == nil ? nil : { close() })
            .accessibilityElement(children: .contain)
            .identifier(.workoutSetCard)
    }

    @ViewBuilder
    private func footer(_ target: Slot?) -> some View {
        if restOnCard {
            RestBar(onAdd: { model.addRest() }, onSkip: { model.endRest() })
        } else if clock != nil {
            Button("Stop") { model.stopClock() }
                .buttonStyle(BarButtonStyle(prominent: false))
                .identifier(.workoutClockStop)
        } else if let target {
            switch mode(target) {
            case .current:
                if let slots = workout.clockSlots(from: target) {
                    Button {
                        model.startClock(slots, for: workout.session)
                    } label: {
                        Label("Start", systemImage: "play.fill")
                    }
                    .buttonStyle(BarButtonStyle(prominent: true))
                    .identifier(.workoutClock)
                } else if picking && !target.isWarmup {
                    EffortChips(scale: scale) { log(target, rir: $0) }
                        .transition(.opacity)
                } else {
                    Button(logLabel(target)) {
                        if target.isWarmup {
                            log(target, rir: nil)
                        } else {
                            withAnimation(Motion.change) { picking = true }
                        }
                    }
                    .buttonStyle(BarButtonStyle(prominent: true))
                    .identifier(.workoutLogSet)
                }
            case .future:
                Button("Done") { close() }
                    .buttonStyle(BarButtonStyle(prominent: true))
                    .identifier(.workoutDoneEditing)
            case .logged:
                if target.isWarmup {
                    Button("Done") { close() }
                        .buttonStyle(BarButtonStyle(prominent: true))
                        .identifier(.workoutDoneEditing)
                } else {
                    EffortChips(scale: scale, selected: target.logged?.payload.metrics?["rir"]?.value?.number) {
                        setEffort(target, $0)
                    }
                }
            }
        }
    }

    private func mode(_ slot: Slot) -> Mode {
        if slot.logged != nil { return .logged }
        return !resting && slot.id == mineNext?.id ? .current : .future
    }

    private func logLabel(_ slot: Slot) -> String {
        if let side = slot.side { return "Log \(side.rawValue) side" }
        return slot.isWarmup ? "Log warmup" : "Log set \(workingIndex(slot).map { $0 + 1 } ?? 1)"
    }

    /// `W` or `2` in a row, once for both sides of a set; `Warmup 1 of 3` or `Set 2 of 4` on the card.
    private func label(_ slot: Slot, short: Bool) -> String {
        let sets = station.slots.filter { $0.activityId == slot.activityId && $0.isWarmup == slot.isWarmup }.sets
        let index = sets.firstIndex { $0.contains { $0.id == slot.id } } ?? 0
        if short { return sets[index].first?.id != slot.id ? "" : slot.isWarmup ? "W" : "\(index + 1)" }
        return "\(slot.isWarmup ? "Warmup" : "Set") \(index + 1) of \(sets.count)"
    }

    private func workingIndex(_ slot: Slot) -> Int? {
        station.slots.filter { $0.activityId == slot.activityId && !$0.isWarmup }.firstIndex { $0.id == slot.id }
    }

    private func fields(_ slot: Slot) -> [String] {
        if slot.isTimed { return ["duration"] }
        let loaded = values(slot)["load"] != nil || workout.activity(slot.activityId)?.isLoaded == true
        return loaded ? ["load", "reps"] : ["reps"]
    }

    private func values(_ slot: Slot) -> Metrics {
        slot.logged?.payload.metrics ?? model.drafts[slot.draftId] ?? model.book.asPlanned(slot, in: workout)
    }

    /// Its values, with a weight not set yet as only a unit.
    private func shown(_ slot: Slot) -> Metrics {
        var out = values(slot)
        if fields(slot).contains("load"), out["load"] == nil { out["load"] = Measure(unit: workout.usualLoadUnit) }
        return out
    }

    /// What you did in the same set last time here.
    private func previous(_ slot: Slot) -> Metrics? {
        guard !slot.isWarmup, let index = workingIndex(slot) else { return nil }
        let last = model.book.lastTime(slot.activityId)
        guard !last.elsewhere, last.sets.indices.contains(index) else { return nil }
        return last.sets[index]
    }

    /// `DEC 18 · 60 × 5`.
    private func previousLabel(_ slot: Slot) -> String? {
        guard let metrics = previous(slot) else { return nil }
        let text = Self.text(metrics, timed: slot.isTimed)
        guard let date = model.book.lastTime(slot.activityId).date.flatMap({ LocalDate.date($0) }) else { return text }
        return "\(date.formatted(.dateTime.month(.abbreviated).day())) · \(text)"
    }

    /// More weight than last time, or as much for more reps.
    private func beat(_ slot: Slot) -> Bool {
        guard let done = slot.logged?.payload.metrics, let before = previous(slot) else { return false }
        let load = { (m: Metrics) in m["load"]?.value?.number ?? 0 }
        let reps = { (m: Metrics) in m["reps"]?.value?.number ?? 0 }
        return load(done) > load(before) || (load(done) == load(before) && reps(done) > reps(before))
    }

    /// `60 × 5`, `8 reps` or `30 s`.
    static func text(_ metrics: Metrics, timed: Bool) -> String {
        if timed { return WorkoutNames.target(metrics) }
        let reps = SetCard.number(metrics["reps"])
        guard let load = metrics["load"] else { return "\(reps) reps" }
        return "\(SetCard.number(load)) × \(reps)"
    }

    private func unit(_ typing: Typing) -> String? {
        switch typing.field {
        case "reps": nil
        case "duration": "s"
        default: typing.measure?.unit
        }
    }

    private func toggle(_ slot: Slot) {
        withAnimation(Motion.change) {
            picking = false
            editing = editing == slot.id || mode(slot) == .current ? nil : slot.id
        }
    }

    private func close() {
        withAnimation(Motion.change) {
            editing = nil
            picking = false
        }
    }

    private func nudge(_ field: String, _ direction: Int, on slot: Slot) {
        if let measure = Nudge.apply(shown(slot), field, direction)[field] { set(field, to: measure, on: slot) }
    }

    private func set(_ field: String, to measure: Measure, on slot: Slot) {
        if let effort = slot.logged {
            var metrics = effort.payload.metrics ?? [:]
            metrics[field] = measure
            model.edit(effort, metrics: metrics, side: effort.payload.side, notes: effort.payload.notes)
        } else {
            model.drafts = Carry.apply(field, measure, to: slot, in: station, drafts: model.drafts,
                                       planned: { model.book.asPlanned($0, in: workout) })
        }
    }

    private func log(_ slot: Slot, rir: Double?) {
        var metrics = values(slot)
        if let rir { metrics["rir"] = .exact(rir) }
        Haptics.lift()
        withAnimation(Motion.change) {
            picking = false
            editing = nil
            focus = nil
            model.log(slot, metrics: metrics, in: workout.session)
        }
    }

    private func setEffort(_ slot: Slot, _ rir: Double) {
        guard let effort = slot.logged else { return }
        var metrics = effort.payload.metrics ?? [:]
        metrics["rir"] = .exact(rir)
        model.edit(effort, metrics: metrics, side: effort.payload.side, notes: effort.payload.notes)
        close()
    }

    private func delete(_ slot: Slot) {
        let message = slot.isWarmup ? "Warmup set removed" : "Set removed"
        if editing == slot.id { close() }
        if let effort = slot.logged { return model.removeLogged(effort, saying: message) }
        let block = slot.block
        let rounds = block.rounds ?? 1
        if rounds > 1 {
            model.setRounds(rounds - 1, of: block.id, in: workout.session.id, saying: message)
        } else if block.efforts.count > 1 {
            model.remove([slot.effort.id], in: workout.session.id, saying: message)
        } else {
            model.remove([block.id], in: workout.session.id, saying: message)
        }
    }

    /// One more warmup set before the working sets: like the last one, else half the first working weight.
    private func addWarmup() {
        var targets: Metrics = [:]
        if let last = mine.last(where: \.isWarmup) {
            targets = values(last).filter { ["load", "reps"].contains($0.key) }
        } else if let first = mine.first(where: { !$0.isWarmup }) {
            let work = values(first)
            if let load = work["load"], let n = load.value?.number {
                let step = Nudge.step("load", unit: load.unit) ?? 2.5
                targets["load"] = .exact(max(0, (n / 2 / step).rounded() * step), unit: load.unit)
            }
            targets["reps"] = .exact(5)
        }
        if let first = station.blocks.first, first.efforts.allSatisfy({ $0.warmup == true }) {
            let rounds = first.rounds ?? 1
            if first.efforts.count == 1, rounds > 1 {
                model.setRounds(rounds + 1, of: first.id, in: workout.session.id)
            } else {
                model.add(open, to: first.id, targets: targets, warmup: true, in: workout.session.id)
            }
        } else {
            let position = (workout.session.blocks.firstIndex { $0.id == station.id } ?? 0) + 1
            model.add(open, at: position, targets: targets, warmup: true, rounds: 1, in: workout.session.id)
        }
    }

    /// One more working set, like the last; a round more in a superset.
    private func addSet() {
        guard let last = station.blocks.last else { return }
        let rounds = last.rounds ?? 1
        if superset || last.efforts.count == 1 || rounds > 1 {
            model.setRounds(rounds + 1, of: last.id, in: workout.session.id)
        } else if let effort = last.efforts.last {
            model.add(effort.activityId, to: last.id, targets: effort.metrics ?? [:], in: workout.session.id)
        }
    }
}

/// A set in the list: its number, what was done or is planned, last time's, and a check once logged.
private struct SetRow: View {
    let label: String
    let text: String
    let previous: String?
    let rir: Double?
    let done: Bool
    let warmup: Bool
    let beat: Bool
    let on: Bool
    var side: Side?
    var line = true

    var body: some View {
        HStack(spacing: 12) {
            Text(label)
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Style.tertiary)
                .frame(width: 18, alignment: .leading)
            HStack(spacing: 6) {
                if let rir { EffortDot(rir: rir) }
                Text(text)
                    .font(warmup ? .subheadline : .body)
                    .foregroundStyle(on || (done && !warmup) ? Style.text : done ? Style.secondary : Style.tertiary)
                if let side {
                    Text(side == .left ? "Left" : "Right").font(.subheadline)
                        .foregroundStyle(done || on ? Style.secondary : Style.tertiary)
                }
                if beat { BeatArrow() }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Text(previous ?? "").font(.subheadline).foregroundStyle(on ? Style.secondary : Style.tertiary)
                .frame(width: 64, alignment: .trailing)
            Group {
                if done { RowCheck() } else { Color.clear }
            }
            .frame(width: 24)
        }
        .frame(height: done ? 36 : 42)
        .padding(.horizontal, 6)
        .background {
            if on {
                RoundedRectangle(cornerRadius: 8).fill(Style.raised)
                    .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(Style.accent, lineWidth: 1.5) }
            }
        }
        .overlay(alignment: .bottom) { Rectangle().fill(Style.line).frame(height: 1).opacity(line ? 1 : 0) }
    }
}

/// A superset round: one cell per exercise, each tapped to open it, and a check once all are logged.
private struct RoundRow: View {
    struct Cell: Identifiable {
        let id: String
        let text: String
        let previous: String?
        let rir: Double?
        let done: Bool
        let on: Bool
        let beat: Bool
        let tap: () -> Void
    }

    let number: Int
    let cells: [Cell]
    var line = true

    var body: some View {
        HStack(spacing: 10) {
            Text("\(number)")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Style.tertiary)
                .frame(width: 16, alignment: .leading)
            ForEach(cells) { cell in
                Button(action: cell.tap) {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 5) {
                            if let rir = cell.rir { EffortDot(rir: rir) }
                            Text(cell.text).foregroundStyle(cell.done || cell.on ? Style.text : Style.tertiary).lineLimit(1)
                            if cell.beat { BeatArrow() }
                        }
                        Text(cell.previous ?? " ").font(.caption)
                            .foregroundStyle(cell.on ? Style.secondary : Style.tertiary).lineLimit(1)
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background {
                        if cell.on {
                            RoundedRectangle(cornerRadius: 10).fill(Style.raised)
                                .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(Style.accent, lineWidth: 1.5) }
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .identifier(AccessibilityId.child(.workoutSetRow, cell.id))
            }
            Group {
                if cells.allSatisfy(\.done) { RowCheck() } else { Color.clear }
            }
            .frame(width: 24)
        }
        .frame(minHeight: 48)
        .overlay(alignment: .bottom) { Rectangle().fill(Style.line).frame(height: 1).opacity(line ? 1 : 0) }
    }
}

/// The rest between sets, as a row in the page's list.
private struct RestPillRow: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        if let rest = model.rest {
            RestPill(rest: rest)
                .transition(.asymmetric(insertion: .move(edge: .top).combined(with: .opacity),
                                        removal: .scale(scale: 0.9, anchor: .top).combined(with: .opacity)))
        }
    }
}

/// A hold's or an interval block's time left in its phase, draining like the rest.
private struct ClockPill: View {
    let clock: IntervalClock
    let startedAt: Date

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.25)) { context in
            let elapsed = context.date.timeIntervalSince(startedAt)
            if let position = clock.position(elapsed: elapsed) {
                let phase = clock.phases[position.index]
                let left = phase.seconds > 0 ? position.remaining / phase.seconds : 0
                VStack(spacing: 6) {
                    Text(title(phase)).label().foregroundStyle(Style.tertiary).identifier(.workoutClockPhase)
                    Text(Format.clock(position.remaining))
                        .font(.system(size: 36, weight: .bold).monospacedDigit())
                        .foregroundStyle(Style.text)
                        .identifier(.workoutClockRemaining)
                    if phase.slot.rounds > 1 {
                        Text("Round \(phase.slot.round) of \(phase.slot.rounds)").font(.footnote).foregroundStyle(Style.secondary)
                    }
                }
                .frame(maxWidth: .infinity, minHeight: 112)
                .background(alignment: .leading) {
                    GeometryReader { box in
                        Rectangle().fill(Style.drain).frame(width: box.size.width * left)
                            .animation(.linear(duration: 0.25), value: left)
                    }
                }
                .background(Style.surface)
                .clipShape(RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
                .accessibilityElement(children: .contain)
                .identifier(.workoutClock)
            }
        }
    }

    private func title(_ phase: IntervalClock.Phase) -> String {
        switch (phase.kind, phase.side ?? phase.slot.side) {
        case (.rest, _): "Rest"
        case (.work, .some(let side)): "\(side.rawValue) side"
        case (.work, .none): "Work"
        }
    }
}

/// How hard a logged set was, as a small pink dot.
private struct EffortDot: View {
    let rir: Double

    var body: some View {
        Circle()
            .fill(EffortShade.fill(rir))
            .overlay { if rir >= 3 { Circle().strokeBorder(Style.accent, lineWidth: 1) } }
            .frame(width: 8, height: 8)
    }
}

/// More than last time.
private struct BeatArrow: View {
    var body: some View {
        Image(systemName: "arrow.up")
            .font(.caption.weight(.heavy))
            .foregroundStyle(Style.accent)
            .accessibilityLabel("More than last time")
    }
}

private extension View {
    /// A List row that draws only itself, at the page's margins.
    func plainRow() -> some View {
        listRowInsets(EdgeInsets(top: 0, leading: Space.page, bottom: 0, trailing: Space.page + 14))
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
    }

    /// A card in the page's list, with `Space.m` from the set rows beside it.
    func cardRow(afterRows: Bool) -> some View {
        listRowInsets(EdgeInsets(top: afterRows ? Space.m : 0, leading: Space.page,
                                 bottom: Space.m, trailing: Space.page + 14))
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
    }
}
