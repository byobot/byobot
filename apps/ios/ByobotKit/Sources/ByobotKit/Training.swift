// Done-as-planned values, +/- nudges, and rest and interval clocks.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public enum Prefill {
    /// Targets you read off a sensor rather than do, so "done as planned" doesn't make them up.
    static let measured: Set<String> = ["rest", "heart_rate"]

    /// What "done as planned" logs: what `next` asks of the set, else an exact target as is and a range's bottom unless
    /// the last round already fell inside it. A load planned for another gym gives way to the last round's or last
    /// time's here, and an exercise without one takes the last round's.
    public static func asPlanned(_ slot: Slot, next: NextWeight? = nil, previous: PerformedEffort?, lastTime: Metrics?,
                                 atAnotherGym: Bool = false) -> Metrics {
        let previous = previous?.activityId == slot.activityId ? previous : nil
        let sets = next?.sets ?? []
        let asked = (sets.indices.contains(slot.round - 1) ? sets[slot.round - 1] : sets.last) ?? [:]
        var out: Metrics = [:]
        for (name, target) in slot.effort.metrics ?? [:] where !measured.contains(name) {
            if name != "rir", let value = asked[name] {
                out[name] = value
            } else if let last = previous?.metrics?[name], fits(last, target) {
                out[name] = last
            } else if let value = target.value {
                out[name] = Measure(value: value, unit: target.unit)
            } else if let n = target.min ?? target.max {
                out[name] = Measure(value: .number(n), unit: target.unit)
            }
        }
        if atAnotherGym {
            out["load"] = previous?.metrics?["load"] ?? lastTime?["load"] ?? out["load"]
        } else if out["load"] == nil {
            out["load"] = previous?.metrics?["load"]
        }
        return out
    }

    static func fits(_ measure: Measure, _ target: Measure) -> Bool {
        guard measure.unit == target.unit else { return false }
        if let value = target.value { return measure.value == value }
        guard let n = measure.value?.number else { return false }
        return (target.min.map { n >= $0 } ?? true) && (target.max.map { n <= $0 } ?? true)
    }
}

public enum Nudge {
    public static func step(_ metric: String, unit: String?) -> Double? {
        switch (metric, unit) {
        case ("reps", _), ("rir", _), ("heart_rate", _): return 1
        case ("load", "[lb_av]"): return 5
        case ("load", _): return 2.5
        case ("rpe", _), ("incline", _): return 0.5
        case ("duration", "min"), ("rest", "min"): return 0.5
        case ("duration", "h"): return 0.25
        case ("duration", _), ("rest", _): return 5
        case ("distance", "m"), ("distance", "[yd_i]"), ("distance", "[ft_i]"): return 50
        case ("distance", _): return 0.1
        case ("power", _): return 5
        case ("pace", _): return 5
        default: return nil
        }
    }

    /// One step up (`+1`) or down (`-1`), kept within the metric's bounds.
    public static func apply(_ metrics: Metrics, _ name: String, _ direction: Int) -> Metrics {
        guard var measure = metrics[name], let n = measure.value?.number, let step = step(name, unit: measure.unit) else {
            return metrics
        }
        var next = ((n + Double(direction) * step) * 1000).rounded() / 1000
        next = max(MetricRegistry.spec(name)?.minimum ?? 0, next)
        if MetricRegistry.spec(name)?.exclusiveMinimum == true, next <= 0 { return metrics }
        if let top = MetricRegistry.spec(name)?.maximum { next = min(top, next) }
        measure.value = .number(next)
        var out = metrics
        out[name] = measure
        return out
    }
}

public struct Countdown: Codable, Equatable, Sendable {
    public var startedAt: Date
    public var seconds: TimeInterval
    /// The set it follows, by slot id, whose rest it is.
    public var after: String?

    public init(startedAt: Date, seconds: TimeInterval, after: String? = nil) {
        self.startedAt = startedAt
        self.seconds = seconds
        self.after = after
    }

    public var endsAt: Date { startedAt.addingTimeInterval(seconds) }
    public func remaining(at now: Date) -> TimeInterval { max(0, endsAt.timeIntervalSince(now)) }
    public func elapsed(at now: Date) -> TimeInterval { min(seconds, max(0, now.timeIntervalSince(startedAt))) }
    public func isDone(at now: Date) -> Bool { remaining(at: now) <= 0 }
    public func adding(_ more: TimeInterval) -> Countdown {
        Countdown(startedAt: startedAt, seconds: max(0, seconds + more), after: after)
    }

    /// The rest taken by `now`: wall time from its start, up to when it runs out. Time added counts only once it
    /// has passed.
    public func taken(at now: Date) -> TimeInterval {
        max(0, min(now, endsAt).timeIntervalSince(startedAt))
    }
}

/// An interval block or a hold running on the clock, with the slots it started with.
public struct RunningClock: Equatable, Sendable {
    public var plannedSessionId: String
    public var slotIds: [String]
    public var startedAt: Date

    public init(plannedSessionId: String, slotIds: [String], startedAt: Date) {
        self.plannedSessionId = plannedSessionId
        self.slotIds = slotIds
        self.startedAt = startedAt
    }
}

/// Work and rest phases for timed slots: a hold, each side of a hold, or a whole interval block.
public struct IntervalClock: Equatable, Sendable {
    public struct Phase: Equatable, Sendable {
        public enum Kind: Equatable, Sendable { case work, rest }
        public var kind: Kind
        public var seconds: TimeInterval
        public var slot: Slot
        public var side: Side?
        /// The slot's last work phase, after which it is logged.
        public var finishesSlot: Bool
    }

    public var phases: [Phase]

    /// Nil unless every slot has a time.
    public init?(slots: [Slot]) {
        var phases: [Phase] = []
        for (i, slot) in slots.enumerated() {
            guard let work = slot.workSeconds, work > 0 else { return nil }
            let sides: [Side?] = slot.perSide ? [.left, .right] : [nil]
            for (j, side) in sides.enumerated() {
                phases.append(Phase(kind: .work, seconds: work, slot: slot, side: side, finishesSlot: j == sides.count - 1))
            }
            if i < slots.count - 1, let rest = slot.restSeconds, rest > 0 {
                phases.append(Phase(kind: .rest, seconds: rest, slot: slot, side: nil, finishesSlot: false))
            }
        }
        guard !phases.isEmpty else { return nil }
        self.phases = phases
    }

    public var total: TimeInterval { phases.reduce(0) { $0 + $1.seconds } }

    /// Where the clock is after `elapsed` seconds; nil once it has run out.
    public func position(elapsed: TimeInterval) -> (index: Int, remaining: TimeInterval)? {
        var start: TimeInterval = 0
        for (i, phase) in phases.enumerated() {
            if elapsed < start + phase.seconds { return (i, start + phase.seconds - elapsed) }
            start += phase.seconds
        }
        return nil
    }

    /// Slots whose work has finished by `elapsed`, in order.
    public func finishedSlots(elapsed: TimeInterval) -> [Slot] {
        var start: TimeInterval = 0
        var out: [Slot] = []
        for phase in phases {
            start += phase.seconds
            if start > elapsed { break }
            if phase.kind == .work, phase.finishesSlot { out.append(phase.slot) }
        }
        return out
    }
}
