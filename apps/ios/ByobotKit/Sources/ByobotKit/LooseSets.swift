// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The session you're in when an agent or the command line started it with no plan, or logged sets in it that answer
/// none: the workout those sets make, so it opens like any other. Nothing is written until you change something in it.
struct LooseSets: Sendable {
    /// Its workout as saved so far.
    let saved: PlannedSession?
    private(set) var workout: PlannedSession
    /// Its session, with the workout it now carries out.
    let session: (was: PerformedSession, now: PerformedSession)
    /// Its sets that had no place, each as it was and with the one it has now.
    private(set) var sets: [(was: PerformedEffort, now: PerformedEffort)] = []

    /// Nil when `session` carries out one of `planned`, and every set has its place.
    init?(_ session: PerformedSession, efforts: [PerformedEffort], planned: [PlannedSession]) {
        let asked = session.plannedSessionId
        guard asked == nil || asked == session.id || !planned.contains(where: { $0.id == asked }) else { return nil }
        saved = planned.first { $0.id == session.id }
        workout = saved ?? PlannedSession(id: session.id, payload: PlannedSessionPayload(
            time: RecordTime(start: session.startedAt), name: session.payload.name ?? "Workout",
            locationId: session.payload.locationId, blocks: []))
        var now = session
        now.payload.links = Links(partOf: session.payload.links?.partOf, answers: Ref(kind: "planned_session", id: session.id))
        self.session = (session, now)

        let mine = efforts.filter { $0.sessionId == session.id }
        let placed = Set(workout.blocks.flatMap { $0.efforts.map(\.id) })
        var taken: [String: Set<Int>] = [:]
        var loose: [PerformedEffort] = []
        for effort in mine {
            if effort.plannedSessionId == session.id, let part = effort.plannedEffortId, placed.contains(part) {
                taken[part, default: []].insert(effort.round ?? 1)
            } else if effort.plannedSessionId == nil || effort.plannedSessionId == asked {
                loose.append(effort)
            }
        }
        if saved != nil && asked == session.id && loose.isEmpty { return nil }
        for effort in loose { place(effort, &taken) }
    }

    /// Give `effort` the next set of its exercise, which grows by one when none is left.
    private mutating func place(_ effort: PerformedEffort, _ taken: inout [String: Set<Int>]) {
        let payload = effort.payload
        var blocks = workout.blocks
        let targets = payload.metrics?.filter { !Block.measured.contains($0.key) }
        let next = PlannedEffort(id: "", activityId: payload.activityId, side: payload.side,
                                 warmup: payload.warmup == true ? true : nil, metrics: targets?.isEmpty == false ? targets : nil)
        let same = { (planned: PlannedEffort) in
            planned.activityId == next.activityId && planned.side == next.side && (planned.warmup == true) == (next.warmup == true)
        }
        let spots = blocks.enumerated().flatMap { b, block in
            block.efforts.enumerated().filter { same($1) }.map { e, planned in
                let done = taken[planned.id] ?? [], rounds = block.rounds ?? 1
                return (block: b, effort: e, round: (1...rounds).first { !done.contains($0) } ?? rounds + 1)
            }
        }
        let isOpen = { (spot: (block: Int, effort: Int, round: Int)) in spot.round <= blocks[spot.block].rounds ?? 1 }
        let spot = spots.first(where: isOpen) ?? spots.last { spot in
            blocks[spot.block].efforts.allSatisfy { $0.activityId == next.activityId }
        }
        if let spot, !isOpen(spot) {
            blocks[spot.block].rounds = spot.round
            blocks[spot.block].efforts[spot.effort].metrics = next.metrics
        }
        let found = spot ?? Self.append(next, to: &blocks)
        workout.payload.blocks = blocks
        let part = blocks[found.block].efforts[found.effort].id
        taken[part, default: []].insert(found.round)
        var now = effort
        now.payload.round = found.round
        now.payload.links = Links(partOf: payload.links?.partOf,
                                  answers: Ref(kind: "planned_session", id: workout.id, part: part),
                                  derivedFrom: payload.links?.derivedFrom)
        sets.append((effort, now))
    }

    /// A block of its own, unless it's the other side of the last one.
    private static func append(_ effort: PlannedEffort, to blocks: inout [Block]) -> (block: Int, effort: Int, round: Int) {
        var effort = effort
        if effort.side != nil, let last = blocks.last, last.efforts.count == 1, let other = last.efforts.first,
           other.activityId == effort.activityId, other.side != nil, other.side != effort.side {
            effort.id = "\(last.id)_2"
            blocks[blocks.count - 1].efforts.append(effort)
            return (blocks.count - 1, 1, 1)
        }
        let ids = Set(blocks.map(\.id))
        let id = ((blocks.count + 1)...).lazy.map { "b\($0)" }.first { !ids.contains($0) } ?? "b"
        effort.id = "\(id)_1"
        blocks.append(Block(id: id, rounds: 1, efforts: [effort]))
        return (blocks.count - 1, 0, 1)
    }

    /// The workout with `block` as its first.
    mutating func begin(with block: Block) { workout.payload.blocks = [block] }
}
