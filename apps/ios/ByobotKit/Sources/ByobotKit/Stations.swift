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
    /// so can cardio: its warmup, its intervals and its cooldown.
    public var blocks: [Block]
    /// Every set in the order you do them.
    public var slots: [Slot]
    /// Each activity in the order it first comes up, with its number in the workout: 00 for the warmup. Cardio has one,
    /// for what it mainly is.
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
    /// next exercise's own warmup sets. Cardio is one page with its warmup and cooldown. Blocks in a row of one same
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
                let run = oneCardio(blocks[i...])
                let main = run.first { !isWarmup($0) } ?? run[0]
                out.append(Station(kind: .cardio, id: block.id, blocks: run, slots: run.flatMap(slotsOf),
                                   activities: [.init(id: main.efforts[0].activityId, number: number)]))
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

    private func isWarmup(_ block: Block) -> Bool { block.efforts.allSatisfy { $0.warmup == true } }

    /// The blocks that `blocks` begins with that are one cardio: its warmups, its work of one activity and its cooldowns.
    /// What's between two of them cools down from the first and then warms up for the second. A single part between is
    /// the first's cooldown, unless only the second is that activity.
    private func oneCardio(_ blocks: ArraySlice<Block>) -> [Block] {
        let run = Array(blocks.prefix(while: isCardio))
        let does = { (block: Block) in Set(block.efforts.map(\.activityId)) }
        guard let work = run.firstIndex(where: { !isWarmup($0) }) else { return run }
        let rest = run[work...].firstIndex { isWarmup($0) || does($0) != does(run[work]) } ?? run.count
        guard let next = run[rest...].firstIndex(where: { !isWarmup($0) }) else { return run }
        let cooldowns = min(1, next - rest)
        let warmsUpForNext = cooldowns == 1 && does(run[rest]) == does(run[next]) && does(run[rest]) != does(run[work])
        return Array(run[..<(rest + (warmsUpForNext ? 0 : cooldowns))])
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

/// One line of the overview's list.
public struct WorkoutRow: Identifiable, Equatable, Sendable {
    public enum Role: Equatable, Sendable {
        /// An exercise or a superset.
        case lift
        /// Cardio with nothing before or after it.
        case cardio(CardioPart)
        /// The cardio whose parts are the lines after it.
        case title
        case part(CardioPart)
        /// Where to add a part.
        case addPart
    }

    public var station: Station
    public var role: Role
    /// Of cardio.
    public var plan: CardioPlan?
    /// Nil on what's under a title.
    public var number: Int?

    public var id: String {
        switch role {
        case .lift, .cardio: station.id
        case .title: "title/" + station.id
        case .part(let part): "part/" + part.id
        case .addPart: "add/" + station.id
        }
    }

    /// The part of the cardio it shows the numbers of.
    public var part: CardioPart? {
        switch role {
        case .cardio(let part), .part(let part): part
        case .lift, .title, .addPart: nil
        }
    }

    public var isPart: Bool { if case .part = role { true } else { false } }

    /// Some of it is logged or on the clock, as the step `timing` is.
    public func begun(_ timing: String?) -> Bool {
        (part?.steps.map(\.slot) ?? station.slots).contains { $0.logged != nil || $0.id == timing }
    }
}

extension Workout {
    /// The overview's list, without the warmup drills and with the step `timing` on the clock. Cardio of several parts is
    /// a title and a line for each. Cardio under way opens its page, so it has a line to add a part.
    public func rows(timing: String? = nil) -> [WorkoutRow] {
        stations.filter { $0.kind != .warmup }.flatMap { station in
            let number = station.activities.first?.number
            guard let plan = CardioPlan(station, in: self) else {
                return [WorkoutRow(station: station, role: .lift, number: number)]
            }
            let row = { (role: WorkoutRow.Role, number: Int?) in
                WorkoutRow(station: station, role: role, plan: plan, number: number)
            }
            let parts = plan.parts
            let only = parts.count == 1 ? row(.cardio(parts[0]), number) : nil
            let more = !station.done && only?.begun(timing) != false ? [row(.addPart, nil)] : []
            return (only.map { [$0] } ?? [row(.title, number)] + parts.map { row(.part($0), nil) }) + more
        }
    }

    /// The `workout move`s for the row dragged from `from` to `to`, counted as a list reports a drag, with the step
    /// `timing` on the clock. A part of the cardio moves among the others, never above one begun. Anything else moves
    /// whole, and cardio only until it begins.
    public func moves(row from: Int, to: Int, timing: String? = nil) -> [(id: String, position: Int)] {
        let rows = self.rows(timing: timing)
        guard rows.indices.contains(from), (0...rows.count).contains(to), to != from else { return [] }
        let row = rows[from]
        let target = to > from ? to - 1 : to
        if row.isPart {
            guard let title = rows[..<from].lastIndex(where: { $0.role == .title }) else { return [] }
            let parts = row.station.blocks.map(\.id)
            let begun = rows[(title + 1)...].prefix(parts.count).filter { $0.begun(timing) }.count
            let place = min(max(target - title - 1, 0), parts.count - 1)
            guard from - title - 1 >= begun, place >= begun else { return [] }
            return move(parts[from - title - 1], to: parts[place])
        }
        guard row.role != .addPart, row.plan == nil || !row.begun(timing) else { return [] }
        let runs = self.runs
        let run = { (row: WorkoutRow) in runs.firstIndex { !$0.isDisjoint(with: row.station.blocks.map(\.id)) } }
        guard let a = run(rows[from]) else { return [] }
        let above = to > 0 ? run(rows[to - 1]) : nil
        let below = to < rows.count ? run(rows[to]) : nil
        let within = above != nil && above == below
        guard let b = to > from ? above.map({ within ? $0 - 1 : $0 }) : below.map({ within ? $0 + 1 : $0 }), a != b,
              (b > a) == (to > from) else { return [] }
        let crossed = Set(runs[min(a, b)...max(a, b)].joined())
        guard row.plan == nil || !rows.contains(where: {
            $0.plan != nil && $0.begun(timing) && !crossed.isDisjoint(with: $0.station.blocks.map(\.id))
        }) else { return [] }
        let warmup = stations.filter { $0.kind == .warmup }.map { $0.blocks.map(\.id) }
        let groups = runs.map { run in session.blocks.map(\.id).filter(run.contains) }
        return moves(warmup + groups, from: warmup.count + a, to: warmup.count + b)
    }

    /// Move the block `id` to where the block `other` is.
    func move(_ id: String, to other: String) -> [(id: String, position: Int)] {
        let blocks = session.blocks.map(\.id)
        guard let from = blocks.firstIndex(of: id), let to = blocks.firstIndex(of: other) else { return [] }
        return moves(blocks.map { [$0] }, from: from, to: to)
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
    func moves(_ groups: [[String]], from: Int, to index: Int) -> [(id: String, position: Int)] {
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
