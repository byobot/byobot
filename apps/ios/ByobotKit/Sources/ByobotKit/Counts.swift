// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// How big a workout is and how far along, in words that fit what's in it: lifts in sets, cardio in intervals or time.
extension Workout {
    /// Lifting sets done and planned. Cardio has none.
    public var sets: (done: Int, total: Int) {
        let slots = stations.filter { $0.kind != .cardio }.flatMap(\.slots)
        return (slots.setsDone, slots.sets.count)
    }

    public var cardio: [CardioPlan] { stations.compactMap { CardioPlan($0, in: self) } }

    /// Working sets still to log. Warmup drills and warmup sets are left out.
    public var remainingWorkingSets: Int {
        let working = stations.filter { $0.kind != .warmup && $0.kind != .cardio }.flatMap(\.working)
        return working.sets.count - working.setsDone
    }

    /// Cardio whose steps aren't all logged, including a warmup or a cool-down.
    public var unfinishedCardio: [CardioPlan] { cardio.filter { !$0.station.done } }

    /// A working set or a cardio step is still to do. Unfinished warmups alone don't count.
    public var unfinished: Bool { remainingWorkingSets > 0 || !unfinishedCardio.isEmpty }

    /// About how long all of its cardio takes; nil when a step has no time.
    var cardioTime: TimeInterval? {
        cardio.reduce(TimeInterval?(0)) { sum, plan in sum.flatMap { sum in plan.estimate.map { sum + $0 } } }
    }

    /// `5 exercises · 16 sets`, `6 intervals · about 52 min`, or `15 min cardio · 2 exercises · 6 sets`.
    public var size: String {
        let sets = self.sets.total
        let cardio = self.cardio
        let time = cardioTime.map(CardioFormat.duration)
        guard sets > 0 else {
            let intervals = cardio.flatMap(\.steps).filter(\.isInterval).count
            let about = time.map { intervals > 0 ? "about \($0)" : "About \($0)" }
            let bits = [intervals > 0 ? "\(intervals) intervals" : nil, about].compactMap { $0 }
            return bits.isEmpty ? cardio.map(\.name).joined(separator: " + ") : bits.joined(separator: " · ")
        }
        let lifts = Set(stations.filter { $0.kind != .cardio }.flatMap(\.blocks).flatMap(\.efforts).map(\.id)).count
        let lifting = ["\(lifts) exercise\(lifts == 1 ? "" : "s")", "\(sets) set\(sets == 1 ? "" : "s")"]
        return ((cardio.isEmpty ? [] : [time.map { "\($0) cardio" } ?? "Cardio"]) + lifting).joined(separator: " · ")
    }

    /// `3 of 16 sets done`, `2 of 6 intervals done`, or both; its size until there's something to count.
    public var progress: String {
        let steps = cardio.flatMap(\.steps)
        let intervals = steps.filter(\.isInterval)
        let done = { (steps: [CardioStep]) in steps.filter { $0.slot.logged != nil }.count }
        var bits: [String] = []
        if !intervals.isEmpty {
            bits.append("\(done(intervals)) of \(intervals.count) intervals")
        } else if steps.count > 1 {
            bits.append("\(done(steps)) of \(steps.count) steps")
        } else if let step = steps.first, step.slot.logged != nil {
            bits.append(step.title)
        }
        if sets.total > 0 { bits.append("\(sets.done) of \(sets.total) sets") }
        return bits.isEmpty ? size : bits.joined(separator: " · ") + " done"
    }

    /// `2/4`, or `2–3/5` on a superset: which of the overview's numbered rows `station` is on, and how many there are.
    /// Cardio is on the row of its next step. Nil with one row or none.
    public func count(on station: Station) -> String? {
        guard let last = stations.last?.activities.last?.number, last > 1 else { return nil }
        var numbers = station.activities.map(\.number)
        if let parts = CardioPlan(station, in: self)?.parts {
            let part = parts.firstIndex { !$0.done } ?? parts.count - 1
            numbers = [numbers[part]]
        }
        guard let from = numbers.first, let to = numbers.last else { return nil }
        return (from == to ? "\(from)" : "\(from)–\(to)") + "/\(last)"
    }

    /// `Interval 3`, `Cool-down` or the exercise's name: what to do next.
    public var nextName: String? {
        next.map { slot in cardio(holding: slot.id)?.step(slot.id)?.title ?? name(slot.activityId) }
    }
}
