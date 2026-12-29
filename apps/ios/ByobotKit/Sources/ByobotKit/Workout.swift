// A planned session as you work through it, one slot per effort per round.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// One planned effort in one round.
public struct Slot: Identifiable, Equatable, Sendable {
    public var block: Block
    public var effort: PlannedEffort
    public var round: Int
    public var rounds: Int
    /// The activity it was planned with, when it was swapped since.
    public var plannedActivityId: String?
    public var logged: PerformedEffort?
    /// The last effort of its block in this round, so the block's rest follows it.
    public var lastInRound: Bool
    /// A timed hold done on each side in turn.
    public var perSide: Bool
    /// The set it's part of: its own, or one it shares with the other side.
    public var set: String

    public var id: String { "\(effort.id):\(round)" }
    /// What it was done as, whatever its exercise was swapped to since, or what to do while it's to come.
    public var activityId: String { logged?.activityId ?? effort.activityId }
    /// It was done as another activity than its exercise is now, as before a swap.
    public var beforeSwap: Bool { activityId != effort.activityId }
    /// What names the numbers typed for it, which stay with the activity they were typed for.
    public var draftId: String { "\(id):\(activityId)" }
    public var isTimed: Bool { effort.metrics?["duration"] != nil && effort.metrics?["reps"] == nil }
    /// The side it's done on, when that's one of the two.
    public var side: Side? { effort.side == .left || effort.side == .right ? effort.side : nil }
    /// How long its work lasts on a clock: its own duration, else the block's per round (an EMOM).
    public var workSeconds: TimeInterval? {
        (isTimed ? effort.metrics?["duration"]?.seconds : nil) ?? block.metrics?["duration"]?.seconds
    }

    /// Rest after this slot: the effort's own, else the block's at the end of a round.
    public var restSeconds: TimeInterval? {
        if let rest = effort.metrics?["rest"]?.seconds { return rest }
        return lastInRound ? block.metrics?["rest"]?.seconds : nil
    }
}

/// A planned effort's sets of one activity: the ones done before a swap are an exercise of their own.
public struct Exercise: Identifiable, Equatable, Sendable {
    public var block: Block
    public var effort: PlannedEffort
    public var activityId: String
    /// The activity it was planned with, when it was swapped since.
    public var plannedActivityId: String?
    public var done: Int
    public var total: Int
    public var id: String { activityId == effort.activityId ? effort.id : "\(effort.id)/\(activityId)" }
}

public struct Workout: Sendable {
    public let session: PlannedSession
    /// It's the workout in progress, not one still to start.
    public let running: Bool
    /// Each planned effort swapped by you or your agent, to the activity it was planned with.
    public let swappedFrom: [String: String]
    /// The weight each planned effort asks for.
    public let weights: [String: NextWeight]
    /// The plan's workout itself, for every week, rather than one day of it.
    public let place: PlanPlace?
    public let logged: [String: [Int: PerformedEffort]]
    public let library: [Activity]
    /// What a weight is in when nothing else says.
    public let usualLoadUnit: String

    public init(session: PlannedSession, running: Bool = false, swappedFrom: [String: String] = [:],
                weights: [String: NextWeight] = [:], place: PlanPlace? = nil,
                logged: [String: [Int: PerformedEffort]] = [:], library: [Activity] = [],
                usualLoadUnit: String = "kg") {
        self.session = session
        self.running = running
        self.swappedFrom = swappedFrom
        self.weights = weights
        self.place = place
        self.logged = logged
        self.library = library
        self.usualLoadUnit = usualLoadUnit
    }

    public func activity(_ id: String) -> Activity? { library.first { $0.id == id } }
    public func name(_ id: String) -> String { activity(id)?.name ?? id }

    /// Ranked swaps that can stand in for `activityId`: none already in this workout, including warmup drills, unless it's
    /// cardio, and not the activity it was planned as. `limit` keeps the first of those.
    public func replacements(_ ranked: [Alternative], swapping activityId: String, plannedActivityId: String? = nil,
                             limit: Int? = nil) -> [Alternative] {
        let isCardio = activity(activityId)?.isCardio == true
        let planned = isCardio ? [] : session.blocks.flatMap(\.efforts).map(\.activityId)
        let taken = Set(planned + [activityId] + [plannedActivityId].compactMap { $0 })
        let left = ranked.filter { !taken.contains($0.id) }
        return limit.map { Array(left.prefix($0)) } ?? left
    }

    public var exercises: [Exercise] {
        let all = slots
        return session.blocks.flatMap { block in
            block.efforts.flatMap { effort in
                let mine = all.filter { $0.effort.id == effort.id }.map { [$0] }
                return Self.swapsApart(mine, now: [effort.activityId]).map { sets in
                    Exercise(block: block, effort: effort, activityId: sets[0].activityId,
                             plannedActivityId: sets[0].plannedActivityId,
                             done: sets.filter { $0.logged != nil }.count, total: sets.count)
                }
            }
        }
    }

    /// Every slot in the order you'll do them: block by block, a superset alternating within each round.
    public var slots: [Slot] {
        var out: [Slot] = []
        for block in session.blocks {
            let rounds = max(1, block.rounds ?? 1)
            for round in 1...rounds {
                for (i, effort) in block.efforts.enumerated() {
                    var slot = Slot(block: block, effort: effort, round: round, rounds: rounds,
                                    logged: logged[effort.id]?[round], lastInRound: i == block.efforts.count - 1,
                                    perSide: false, set: "\(effort.id):\(round)")
                    slot.plannedActivityId = swappedFrom[effort.id].flatMap { $0 == slot.activityId ? nil : $0 }
                    let unilateral = activity(slot.activityId)?.tags?.contains("unilateral") ?? false
                    if slot.side != nil {
                        let before = block.efforts[..<i].filter { $0.side == effort.side && $0.activityId == effort.activityId }
                        slot.set = "\(block.id):\(slot.activityId):\(before.count):\(round)"
                    }
                    slot.perSide = slot.isTimed && unilateral && (effort.side ?? .both) == .both
                    out.append(slot)
                }
            }
        }
        return out
    }

    /// `parts`, sets or a superset's rounds, by the activities they're done as: those done before a swap first, then the
    /// ones of `now`, what the plan has them as.
    static func swapsApart(_ parts: [[Slot]], now: [String]) -> [[Slot]] {
        var out: [(activities: [String], slots: [Slot])] = []
        for part in parts {
            let activities = part.map(\.activityId)
            if let i = out.firstIndex(where: { $0.activities == activities }) {
                out[i].slots += part
            } else {
                out.append((activities, part))
            }
        }
        return (out.filter { $0.activities != now } + out.filter { $0.activities == now }).map(\.slots)
    }

    /// The rounds of the block `id` done so far, which stay when the rest of it is taken out.
    public func roundsDone(in id: String) -> Int {
        slots.filter { $0.block.id == id && $0.logged != nil }.map(\.round).max() ?? 0
    }

    /// What you logged for the same effort in the round before.
    public func previous(_ slot: Slot) -> PerformedEffort? { logged[slot.effort.id]?[slot.round - 1] }

    public var next: Slot? { slots.first { $0.logged == nil } }
    public var done: Int { slots.filter { $0.logged != nil }.count }
    public var total: Int { slots.count }

    /// A block to run on an interval clock: several rounds, each timed by the block or by every effort.
    public func isIntervalBlock(_ block: Block) -> Bool {
        (block.rounds ?? 1) > 1 && (block.metrics?["duration"] != nil
            || block.efforts.allSatisfy { e in e.metrics?["duration"] != nil && e.metrics?["reps"] == nil })
    }

    /// The slots to run on a clock from `slot`: the rest of its interval block, or a timed hold on its own.
    public func clockSlots(from slot: Slot) -> [Slot]? {
        if isIntervalBlock(slot.block) {
            return slots.filter { $0.block.id == slot.block.id && $0.logged == nil }
        }
        return slot.isTimed ? [slot] : nil
    }

    /// The phases of a running clock, from the slots it started with as they stand now.
    public func clock(_ slotIds: [String]) -> IntervalClock? {
        let byId = Dictionary(slots.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        return IntervalClock(slots: slotIds.compactMap { byId[$0] })
    }
}

extension Measure {
    /// A duration or rest in seconds: the exact value, else the bottom of the range.
    public var seconds: TimeInterval? {
        guard let n = startingNumber else { return nil }
        switch unit {
        case "min": return n * 60
        case "h": return n * 3600
        default: return n
        }
    }
}
