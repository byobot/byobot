// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// One page of a workout: the warm-up drills, an exercise with its sets, a superset with its rounds, or a run or other
/// cardio on its clock.
public struct Station: Identifiable, Equatable, Sendable {
    public enum Kind: Equatable, Sendable { case warmUp, exercise, superset, cardio }

    public var kind: Kind
    /// Its blocks in order. An exercise can run across several, such as its warm-up sets and then its working sets, and
    /// so can cardio, such as a warm-up, intervals and a cool-down.
    public var blocks: [Block]
    /// Every set in the order you do them.
    public var slots: [Slot]
    /// Each activity in the order it first comes up, with its number in the workout: 00 for the warm-up. Cardio has one
    /// for each of its blocks.
    public var activities: [Numbered]

    public struct Numbered: Equatable, Sendable {
        public var id: String
        public var number: Int
    }

    public var id: String { blocks.first?.id ?? "" }
    public var next: Slot? { slots.first { $0.logged == nil } }
    public var done: Bool { !slots.isEmpty && slots.allSatisfy { $0.logged != nil } }
    public var started: Bool { slots.contains { $0.logged != nil } }
    /// Sets that count: not warm-ups.
    public var working: [Slot] { slots.filter { !$0.isWarmUp } }
    public var warmUps: [Slot] { slots.filter(\.isWarmUp) }

    /// A superset's rounds, each with one slot per exercise in order.
    public var rounds: [[Slot]] {
        Dictionary(grouping: slots, by: \.round).sorted { $0.key < $1.key }.map(\.value)
    }
}

extension Slot {
    public var isWarmUp: Bool { effort.warmup == true }
}

extension Sequence where Element == Slot {
    /// Its sets in order, a left and a right side of one block together.
    public var sets: [[Slot]] {
        var out: [[Slot]] = []
        for slot in self {
            if let i = out.firstIndex(where: { $0[0].set == slot.set }) {
                out[i].append(slot)
            } else {
                out.append([slot])
            }
        }
        return out
    }

    /// How many of its sets are logged, on both sides where they have two.
    public var setsDone: Int { sets.filter { $0.allSatisfy { $0.logged != nil } }.count }
}

extension Workout {
    /// The workout's pages in order. A first block of nothing but warm-ups is the warm-up, unless it holds only the
    /// next exercise's own warm-up sets. Blocks in a row that are all cardio are one page. Blocks in a row of one same
    /// activity are one exercise; a block of several activities is a superset.
    public var stations: [Station] {
        let blocks = session.blocks
        let all = slots
        let slotsOf = { (block: Block) in all.filter { $0.block.id == block.id } }
        let single = { (block: Block) -> String? in
            let ids = Set(block.efforts.map(\.activityId))
            return ids.count == 1 ? ids.first : nil
        }
        var out: [Station] = []
        var number = 1
        var i = 0
        if let first = blocks.first, !isCardio(first), first.efforts.allSatisfy({ $0.warmup == true }) {
            let following = blocks.count > 1 ? single(blocks[1]) : nil
            if following == nil || single(first) != following {
                out.append(Station(kind: .warmUp, blocks: [first], slots: slotsOf(first),
                                   activities: Self.inOrder(first).map { .init(id: $0, number: 0) }))
                i = 1
            }
        }
        while i < blocks.count {
            let block = blocks[i]
            if isCardio(block) {
                let run = Array(blocks[i...].prefix(while: isCardio))
                out.append(Station(kind: .cardio, blocks: run, slots: run.flatMap(slotsOf),
                                   activities: run.enumerated().map { .init(id: $1.efforts[0].activityId, number: number + $0) }))
                number += run.count
                i += run.count
            } else if let activity = single(block) {
                var run = [block]
                i += 1
                while i < blocks.count, single(blocks[i]) == activity {
                    run.append(blocks[i])
                    i += 1
                }
                out.append(Station(kind: .exercise, blocks: run, slots: run.flatMap(slotsOf),
                                   activities: [.init(id: activity, number: number)]))
                number += 1
            } else {
                let ids = Self.inOrder(block)
                out.append(Station(kind: .superset, blocks: [block], slots: slotsOf(block),
                                   activities: ids.enumerated().map { .init(id: $1, number: number + $0) }))
                number += ids.count
                i += 1
            }
        }
        return out
    }

    private func isCardio(_ block: Block) -> Bool {
        !block.efforts.isEmpty && block.efforts.allSatisfy { activity($0.activityId)?.isCardio == true }
    }

    private static func inOrder(_ block: Block) -> [String] {
        block.efforts.map(\.activityId).reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
    }

    /// The station that holds `slot`.
    public func station(of slotId: String) -> Station? {
        stations.first { $0.slots.contains { $0.id == slotId } }
    }
}

/// What to log for each set not done yet: what you typed or nudged, else the plan.
public enum Carry {
    /// `drafts` with `metric` set to `value` on `slot`, and on each later set not yet done in `station` that was
    /// planned with the same `metric` as `slot` and is a warm-up just when `slot` is. A top set's change leaves the
    /// back-off sets alone; a back-off's carries to the other back-offs.
    public static func apply(_ metric: String, _ value: Measure, to slot: Slot, in station: Station,
                             drafts: [String: Metrics], planned: (Slot) -> Metrics) -> [String: Metrics] {
        var out = drafts
        let before = planned(slot)[metric]
        var started = false
        for other in station.slots {
            if other.id == slot.id { started = true }
            guard started, other.logged == nil, other.activityId == slot.activityId else { continue }
            if other.id != slot.id, other.isWarmUp != slot.isWarmUp || planned(other)[metric] != before { continue }
            var metrics = out[other.id] ?? planned(other)
            metrics[metric] = value
            out[other.id] = metrics
        }
        return out
    }
}

/// How a set felt, as you pick it when you log it, saved as reps in reserve.
public enum EffortScale: String, CaseIterable, Sendable {
    /// Easy, Solid or Failure.
    case feel
    case rir
    case rpe

    public struct Choice: Equatable, Sendable {
        public var title: String
        public var detail: String
        public var rir: Double
    }

    public var choices: [Choice] {
        switch self {
        case .feel:
            [Choice(title: "Easy", detail: "3+ RIR", rir: 3), Choice(title: "Solid", detail: "1–2 RIR", rir: 1),
             Choice(title: "Failure", detail: "0 RIR", rir: 0)]
        case .rir:
            [5, 4, 3, 2, 1, 0].map { Choice(title: $0 == 5 ? "5+" : "\($0)", detail: "RIR", rir: Double($0)) }
        case .rpe:
            [5, 6, 7, 8, 9, 10].map { Choice(title: $0 == 5 ? "≤5" : "\($0)", detail: "RPE", rir: Double(10 - $0)) }
        }
    }

    /// The choice a saved RIR falls under.
    public func choice(for rir: Double) -> Choice? {
        choices.first { rir >= $0.rir }
    }
}

/// One line of the overview's list: an exercise, a superset or one part of the cardio.
public struct WorkoutRow: Identifiable, Equatable, Sendable {
    public var station: Station
    public var part: CardioPart?
    public var number: Int

    public var id: String { part?.id ?? station.id }
    public var started: Bool { part?.started ?? station.started }
    /// The step on the clock is in it.
    public func isTimed(_ slotId: String?) -> Bool {
        (part?.steps.map(\.slot) ?? station.slots).contains { $0.id == slotId }
    }
}

extension Workout {
    /// The overview's list, without the warm-up drills.
    public var rows: [WorkoutRow] {
        stations.filter { $0.kind != .warmUp }.flatMap { station in
            let number = station.activities.first?.number ?? 0
            guard let plan = CardioPlan(station, in: self) else {
                return [WorkoutRow(station: station, part: nil, number: number)]
            }
            return plan.parts.enumerated().map { WorkoutRow(station: station, part: $1, number: number + $0) }
        }
    }

    /// The `workout move`s for the row dragged from `from` to `to`, counted as a list reports a drag, with the step
    /// `timing` on the clock. Among lifts the cardio moves whole. On its own its parts move, never above one begun.
    public func moves(row from: Int, to: Int, timing: String? = nil) -> [(id: String, position: Int)] {
        let rows = self.rows
        let target = to > from ? to - 1 : to
        guard rows.indices.contains(from), rows.indices.contains(target) else { return [] }
        let warmUp = stations.filter { $0.kind == .warmUp }.map { $0.blocks.map(\.id) }
        let begun = { (row: WorkoutRow) in row.part != nil && (row.started || row.isTimed(timing)) }
        guard rows.contains(where: { $0.part == nil }) else {
            let locked = rows.prefix(while: begun).count
            guard from >= locked, target >= locked else { return [] }
            return moves(warmUp + rows.map { [$0.id] }, from: warmUp.count + from, to: warmUp.count + target)
        }
        let pages = stations.filter { $0.kind != .warmUp }
        let moved = rows.filter { $0.station.id == rows[from].station.id }
        guard !moved.contains(where: begun), let a = pages.firstIndex(where: { $0.id == rows[from].station.id }),
              let b = pages.firstIndex(where: { $0.id == rows[target].station.id }) else { return [] }
        return moves(warmUp + pages.map { $0.blocks.map(\.id) }, from: warmUp.count + a, to: warmUp.count + b)
    }

    /// The `workout move`s that take the run of blocks at `from` in `groups` to where the run at `to` now begins.
    /// `groups` holds every block of the session once, in order, in the runs that move together.
    public func moves(_ groups: [[String]], from: Int, to index: Int) -> [(id: String, position: Int)] {
        guard index != from, groups.indices.contains(from), groups.indices.contains(index) else { return [] }
        var order = groups
        order.insert(order.remove(at: from), at: index)
        let goal = order.flatMap { $0 }
        var now = session.blocks.map(\.id)
        guard Set(goal) == Set(now), goal.count == now.count else { return [] }
        var out: [(id: String, position: Int)] = []
        for id in index > from ? groups[from].reversed() : groups[from] {
            guard let at = now.firstIndex(of: id), let to = goal.firstIndex(of: id), at != to else { continue }
            now.insert(now.remove(at: at), at: to)
            out.append((id, to + 1))
        }
        return now == goal ? out : []
    }
}
