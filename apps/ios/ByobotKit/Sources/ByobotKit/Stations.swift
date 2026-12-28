// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// One page of a workout: the warmup drills, an exercise with its sets, a superset with its rounds, or a run or other
/// cardio on its clock.
public struct Station: Identifiable, Equatable, Sendable {
    public enum Kind: Equatable, Sendable { case warmup, exercise, superset, cardio }

    public var kind: Kind
    /// Its first block's. Sets done before a swap have a page of their own, so theirs says what they were done as too.
    public var id: String
    /// Its blocks in order. An exercise can run across several, such as its warmup sets and then its working sets, and
    /// so can cardio, such as a warmup, intervals and a cool-down.
    public var blocks: [Block]
    /// Every set in the order you do them.
    public var slots: [Slot]
    /// Each activity in the order it first comes up, with its number in the workout: 00 for the warmup. Cardio has one
    /// for each of its blocks.
    public var activities: [Numbered]

    public struct Numbered: Equatable, Sendable {
        public var id: String
        public var number: Int
    }

    public var next: Slot? { slots.first { $0.logged == nil } }
    public var done: Bool { !slots.isEmpty && slots.allSatisfy { $0.logged != nil } }
    public var started: Bool { slots.contains { $0.logged != nil } }
    /// Sets that count: not warmups.
    public var working: [Slot] { slots.filter { !$0.isWarmup } }
    public var warmups: [Slot] { slots.filter(\.isWarmup) }
    /// It holds sets done before a swap, so it takes no more.
    public var beforeSwap: Bool { slots.contains(where: \.beforeSwap) }

    /// A superset's rounds, each with one slot per exercise in order.
    public var rounds: [[Slot]] {
        Dictionary(grouping: slots, by: \.round).sorted { $0.key < $1.key }.map(\.value)
    }
}

extension Slot {
    public var isWarmup: Bool { effort.warmup == true }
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
    /// The workout's pages in order. A first block of nothing but warmups is the warmup, unless it holds only the
    /// next exercise's own warmup sets. Blocks in a row that are all cardio are one page. Blocks in a row of one same
    /// activity are one exercise; a block of several activities is a superset. Sets done before a swap stay as they
    /// were done, on a page before the exercise they were swapped to.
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
                let drills = slotsOf(first)
                out.append(Station(kind: .warmup, id: first.id, blocks: [first], slots: drills,
                                   activities: Self.inOrder(drills).map { .init(id: $0, number: 0) }))
                i = 1
            }
        }
        while i < blocks.count {
            let block = blocks[i]
            if isCardio(block) {
                let run = Array(blocks[i...].prefix(while: isCardio))
                out.append(Station(kind: .cardio, id: block.id, blocks: run, slots: run.flatMap(slotsOf),
                                   activities: run.map { .init(id: $0.efforts[0].activityId, number: number) }))
                number += 1
                i += run.count
                continue
            }
            let run: [Block]
            let pages: [[Slot]]
            if let activity = single(block) {
                run = Array(blocks[i...].prefix { single($0) == activity })
                pages = Self.swapsApart(run.flatMap(slotsOf).map { [$0] }, now: [activity])
            } else {
                run = [block]
                let rounds = Dictionary(grouping: slotsOf(block), by: \.round).sorted { $0.key < $1.key }.map(\.value)
                pages = Self.swapsApart(rounds, now: block.efforts.map(\.activityId))
            }
            for (n, slots) in pages.enumerated() {
                let ids = Self.inOrder(slots)
                let held = run.filter { block in slots.contains { $0.block.id == block.id } }
                if n < pages.count - 1, ids.count == 1, let last = out.last, last.kind == .exercise,
                   last.activities.map(\.id) == ids {
                    out[out.count - 1].blocks += held
                    out[out.count - 1].slots += slots
                    continue
                }
                out.append(Station(kind: ids.count == 1 ? .exercise : .superset,
                                   id: n == pages.count - 1 ? block.id : ([block.id] + ids).joined(separator: "/"),
                                   blocks: held, slots: slots,
                                   activities: ids.enumerated().map { .init(id: $1, number: number + $0) }))
                number += ids.count
            }
            i += run.count
        }
        return out
    }

    private func isCardio(_ block: Block) -> Bool {
        !block.efforts.isEmpty && block.efforts.allSatisfy { activity($0.activityId)?.isCardio == true }
    }

    private static func inOrder(_ slots: [Slot]) -> [String] {
        slots.map(\.activityId).reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
    }

    /// The station that holds `slot`.
    public func station(of slotId: String) -> Station? {
        stations.first { $0.slots.contains { $0.id == slotId } }
    }
}

/// What to log for each set not done yet: what you typed or nudged, by `draftId`, else the plan.
public enum Carry {
    /// `drafts` with `metric` set to `value` on `slot`, and on each later set not yet done in `station` that was
    /// planned with the same `metric` as `slot` and is a warmup just when `slot` is. A top set's change leaves the
    /// back-off sets alone; a back-off's carries to the other back-offs.
    public static func apply(_ metric: String, _ value: Measure, to slot: Slot, in station: Station,
                             drafts: [String: Metrics], planned: (Slot) -> Metrics) -> [String: Metrics] {
        var out = drafts
        let before = planned(slot)[metric]
        var started = false
        for other in station.slots {
            if other.id == slot.id { started = true }
            guard started, other.logged == nil, other.activityId == slot.activityId else { continue }
            if other.id != slot.id, other.isWarmup != slot.isWarmup || planned(other)[metric] != before { continue }
            var metrics = out[other.draftId] ?? planned(other)
            metrics[metric] = value
            out[other.draftId] = metrics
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
    /// Nil on the parts of a cardio after its first.
    public var number: Int?

    public var id: String { part?.id ?? station.id }
    public var started: Bool { part?.started ?? station.started }
    /// The step on the clock is in it.
    public func isTimed(_ slotId: String?) -> Bool {
        (part?.steps.map(\.slot) ?? station.slots).contains { $0.id == slotId }
    }
}

extension Workout {
    /// The overview's list, without the warmup drills.
    public var rows: [WorkoutRow] {
        stations.filter { $0.kind != .warmup }.flatMap { station in
            let number = station.activities.first?.number ?? 0
            guard let plan = CardioPlan(station, in: self) else {
                return [WorkoutRow(station: station, part: nil, number: number)]
            }
            return plan.parts.enumerated().map { WorkoutRow(station: station, part: $1, number: $0 == 0 ? number : nil) }
        }
    }

    /// The `workout move`s for the row dragged from `from` to `to`, counted as a list reports a drag, with the step
    /// `timing` on the clock. Among lifts the cardio moves whole. On its own its parts move, never above one begun.
    public func moves(row from: Int, to: Int, timing: String? = nil) -> [(id: String, position: Int)] {
        let rows = self.rows
        let target = to > from ? to - 1 : to
        guard rows.indices.contains(from), rows.indices.contains(target) else { return [] }
        let warmup = stations.filter { $0.kind == .warmup }.map { $0.blocks.map(\.id) }
        let begun = { (row: WorkoutRow) in row.part != nil && (row.started || row.isTimed(timing)) }
        guard rows.contains(where: { $0.part == nil }) else {
            let locked = rows.prefix(while: begun).count
            guard from >= locked, target >= locked else { return [] }
            return moves(warmup + rows.map { [$0.id] }, from: warmup.count + from, to: warmup.count + target)
        }
        let moved = rows.filter { $0.station.id == rows[from].station.id }
        let runs = self.runs
        let run = { (row: WorkoutRow) in runs.firstIndex { !$0.isDisjoint(with: row.station.blocks.map(\.id)) } }
        guard !moved.contains(where: begun), let a = run(rows[from]), let b = run(rows[target]) else { return [] }
        let groups = runs.map { run in session.blocks.map(\.id).filter(run.contains) }
        return moves(warmup + groups, from: warmup.count + a, to: warmup.count + b)
    }

    /// The blocks of each page after the warmup, those of pages that share one together: the sets done before a swap
    /// move with the ones after it.
    private var runs: [Set<String>] {
        stations.filter { $0.kind != .warmup }.reduce(into: []) { out, station in
            let ids = Set(station.blocks.map(\.id))
            if let last = out.last, !last.isDisjoint(with: ids) {
                out[out.count - 1].formUnion(ids)
            } else {
                out.append(ids)
            }
        }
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
