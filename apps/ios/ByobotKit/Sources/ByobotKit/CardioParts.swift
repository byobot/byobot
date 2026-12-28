// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// How long a part of some cardio is: once, or in rounds with a rest between.
public struct CardioShape: Equatable, Sendable {
    var rounds = 1
    var duration: Measure?
    var distance: Measure?
    var rest: Measure?

    private static let steady = CardioShape(duration: .exact(1200, unit: "s"))
    private static let easy = CardioShape(duration: .exact(300, unit: "s"))

    /// What `kind` starts from when nothing else says: 20 minutes, 5 to warm up or cool down, and for intervals the `last`
    /// ones done.
    static func start(_ kind: CardioPart.Kind, last: [Metrics] = [], far: Bool = false) -> CardioShape {
        switch kind {
        case .steady: steady
        case .warmup, .cooldown: easy
        case .intervals:
            intervals(in: last) ?? CardioShape(rounds: 4, duration: far ? nil : .exact(120, unit: "s"),
                                               distance: far ? .exact(400, unit: "m") : nil, rest: .exact(60, unit: "s"))
        }
    }

    /// The sets of one length in `sets`, the most there are of any.
    private static func intervals(in sets: [Metrics]) -> CardioShape? {
        let same = Dictionary(grouping: sets.filter { $0["distance"] ?? $0["duration"] != nil }) { $0["distance"] ?? $0["duration"] }
        guard let most = same.values.max(by: { $0.count < $1.count }), most.count > 1 else { return nil }
        let rest = most.compactMap { $0["rest"]?.seconds }.max().map { ($0 / 15).rounded() * 15 } ?? 0
        return CardioShape(rounds: most.count, duration: most[0]["distance"] == nil ? most[0]["duration"] : nil,
                           distance: most[0]["distance"], rest: rest > 0 ? .exact(rest, unit: "s") : nil)
    }

    /// This, as `kind` was, turned into `new`: a length you set stays, unless it's of one interval.
    func turned(_ kind: CardioPart.Kind, into new: CardioPart.Kind, last: [Metrics]) -> CardioShape {
        let untouched = self == Self.start(kind)
        guard new != .intervals, kind != .intervals, !untouched || kind.isWarmup == new.isWarmup else {
            return Self.start(new, last: last, far: distance != nil)
        }
        return self
    }

    var targets: Metrics {
        ["duration": duration, "distance": distance, "rest": rest].compactMapValues { $0 }
    }
}

extension CardioPart {
    /// It's one activity, so it has one length to set.
    public var isOne: Bool { block.efforts.count == 1 }

    public var shape: CardioShape {
        let planned = block.efforts[0].metrics ?? [:]
        return CardioShape(rounds: max(1, block.rounds ?? 1), duration: planned["duration"], distance: planned["distance"],
                           rest: planned["rest"] ?? block.metrics?["rest"])
    }

    /// What gives it the length `new` and makes it a warmup or not.
    func changes(to new: CardioShape, warmup: Bool) -> [TargetChange] {
        let effort = block.efforts[0], now = shape
        let diff = { (code: String, a: Measure?, b: Measure?) -> [String: Measure?] in a == b ? [:] : [code: b] }
        let own = effort.metrics?["rest"] != nil
        let rest = diff("rest", now.rest, new.rest)
        let length = diff("duration", now.duration, new.duration).merging(diff("distance", now.distance, new.distance)) { a, _ in a }
        return [
            TargetChange(id: effort.id, targets: length.merging(own ? rest : [:]) { a, _ in a },
                         warmup: (effort.warmup == true) == warmup ? nil : warmup),
            TargetChange(id: block.id, targets: own ? [:] : rest, rounds: now.rounds == new.rounds ? nil : new.rounds),
        ].filter { !$0.changesNothing }
    }
}

/// A part to add to some cardio.
public struct NewCardioPart: Equatable, Sendable {
    /// Where among the workout's blocks, counting from 1.
    public var position: Int
    public var targets: Metrics
    public var warmup: Bool
    public var rounds: Int
}

extension Workout {
    /// What turns `part` into `kind`, `shape` long when it was that before, else as the `last` time you did its activity:
    /// what to change, then where it goes.
    public func turn(_ part: CardioPart, into kind: CardioPart.Kind, shape: CardioShape? = nil, last: [Metrics] = [])
        -> (changes: [TargetChange], moves: [(id: String, position: Int)]) {
        guard part.isOne, kind != part.kind else { return ([], []) }
        let new = shape ?? part.shape.turned(part.kind, into: kind, last: last)
        return (part.changes(to: new, warmup: kind.isWarmup), place(part, as: kind).map { move(part.id, to: $0) } ?? [])
    }

    /// `part` can be a warmup only where nothing it would come before has begun, with the step `timing` on the clock.
    public func canTurn(_ part: CardioPart, into kind: CardioPart.Kind, timing: String?) -> Bool {
        guard kind == .warmup, part.kind != .warmup else { return true }
        let blocks = session.blocks.map(\.id)
        let at = place(part, as: kind).flatMap(blocks.firstIndex) ?? blocks.firstIndex(of: part.id) ?? 0
        let after = Set(blocks[at...])
        return !slots.contains { after.contains($0.block.id) && ($0.logged != nil || $0.id == timing) }
    }

    /// The block whose place `part` takes as `kind`; nil where it is. A warmup goes before its cardio's work and a cooldown
    /// after it. On its own it joins the cardio beside it, else begins or ends the workout.
    private func place(_ part: CardioPart, as kind: CardioPart.Kind) -> String? {
        let all = stations
        guard kind.isWarmup, let i = all.firstIndex(where: { $0.blocks.contains { $0.id == part.id } }) else { return nil }
        let ids = all[i].blocks.map(\.id)
        let work = { (station: Station) in
            station.blocks.filter { $0.id != part.id && $0.efforts.contains { $0.warmup != true } }.map(\.id)
        }
        let at = ids.firstIndex(of: part.id) ?? 0
        let before = i > 0 && all[i - 1].kind == .cardio ? all[i - 1] : nil
        let after = i + 1 < all.count && all[i + 1].kind == .cardio ? all[i + 1] : nil
        let goal: String?
        if kind == .warmup {
            if let first = work(all[i]).first {
                goal = ids.firstIndex(of: first).flatMap { $0 < at ? first : nil }
            } else if after != nil {
                goal = nil
            } else {
                goal = before.flatMap { work($0).first } ?? all.first { $0.kind != .warmup }?.blocks.first?.id
            }
        } else if let last = work(all[i]).last {
            goal = ids.firstIndex(of: last).flatMap { $0 > at ? ids.last : nil }
        } else {
            goal = before != nil ? nil : (after ?? all.last)?.blocks.last?.id
        }
        return goal == part.id ? nil : goal
    }

    /// `activityId` as another part of `plan`, `kind` as the `last` time you did it, set as its work of that activity is.
    public func newPart(_ kind: CardioPart.Kind, of activityId: String, in plan: CardioPlan, last: [Metrics] = []) -> NewCardioPart {
        let blocks = plan.station.blocks
        let begins = session.blocks.firstIndex { $0.id == blocks[0].id } ?? 0
        let isWork = { (block: Block) in block.efforts.contains { $0.warmup != true } }
        let work = blocks.filter(isWork)
        let same = work.first { $0.efforts.map(\.activityId) == [activityId] }
        let place = switch kind {
        case .warmup: blocks.firstIndex(where: isWork) ?? blocks.count
        case .cooldown: blocks.count
        case .steady, .intervals: same == nil ? blocks.count : (blocks.lastIndex(where: isWork) ?? blocks.count - 1) + 1
        }
        let planned = same?.efforts[0].metrics ?? [:]
        let shape = CardioShape.start(kind, last: last, far: planned["distance"] != nil)
        let set = kind.isWarmup ? [:] : planned.filter { ["pace", "incline", "power", "heart_rate"].contains($0.key) }
        return NewCardioPart(position: begins + place + 1, targets: shape.targets.merging(set) { a, _ in a },
                             warmup: kind.isWarmup, rounds: shape.rounds)
    }
}
