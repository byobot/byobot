// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The steps of a planned session whose every effort is cardio, in the order you'll do them.
public struct CardioPlan: Sendable {
    public let workout: Workout
    public let steps: [CardioStep]

    /// Nil unless every effort is a cardio activity.
    public init?(_ workout: Workout) {
        let slots = workout.slots
        guard !slots.isEmpty, slots.allSatisfy({ workout.activity($0.activityId)?.tags?.contains("cardio") == true })
        else { return nil }
        self.workout = workout
        let firstWork = slots.firstIndex { $0.effort.warmup != true } ?? slots.count
        steps = slots.enumerated().map { i, slot in
            let kind: CardioStep.Kind
            if slot.effort.warmup == true {
                kind = i < firstWork ? .warmUp : .coolDown
            } else if slot.rounds > 1 {
                kind = .interval(number: slot.round, of: slot.rounds)
            } else {
                kind = .steady
            }
            let next = i + 1 < slots.count ? slots[i + 1] : nil
            let rest = next?.block.id == slot.block.id ? slot.restSeconds.flatMap { $0 > 0 ? $0 : nil } : nil
            let activity = workout.activity(slot.activityId)
            return CardioStep(kind: kind, slot: slot, name: activity?.name ?? slot.activityId, rest: rest,
                              logs: activity?.defaultMetrics.map(Set.init))
        }
    }

    /// The step to do now; nil once every step is logged.
    public var current: CardioStep? { steps.first { $0.slot.logged == nil } }
    /// The steps after the current one.
    public var upcoming: [CardioStep] { Array(steps.drop(while: { $0.slot.logged != nil }).dropFirst()) }
    public var finished: [CardioStep] { steps.filter { $0.slot.logged != nil } }

    /// About how long it takes: each step's time, a distance step's slowest target, and the rests.
    public var estimate: TimeInterval {
        steps.reduce(0) { $0 + ($1.seconds ?? $1.target?.upperBound ?? 0) + ($1.rest ?? 0) }
    }

    /// Steps grouped as the plan's blocks are, for the overview: a warm-up, `6 × 800 m`, a cool-down.
    public var parts: [CardioPart] {
        var out: [CardioPart] = []
        for step in steps {
            if let last = out.last, last.block.id == step.slot.block.id {
                out[out.count - 1].steps.append(step)
            } else {
                out.append(CardioPart(steps: [step]))
            }
        }
        return out
    }

    /// The `workout move`s for a part dragged from `from` to `to`, counted as a list reports a drag. Parts already
    /// begun stay where they are, and nothing moves above them.
    public func moves(from: Int, to: Int) -> [(id: String, position: Int)] {
        let all = parts
        let begun = all.prefix(while: \.started).count
        let at = to > from ? to - 1 : to
        guard all.indices.contains(from), from >= begun, at >= begun else { return [] }
        return workout.moves(all.map { [$0.id] }, from: from, to: at)
    }
}

/// One block of a cardio plan: its steps, done or to come.
public struct CardioPart: Identifiable, Equatable, Sendable {
    public var steps: [CardioStep]

    public var id: String { block.id }
    public var block: Block { steps[0].slot.block }
    public var done: Bool { steps.allSatisfy { $0.slot.logged != nil } }
    public var started: Bool { steps.contains { $0.slot.logged != nil } }

    /// `Warm-up`, `6 × 800 m`, `5 × 3:00` or the activity's name.
    public var name: String {
        let first = steps[0]
        switch first.kind {
        case .warmUp: return "Warm-up"
        case .coolDown: return "Cool-down"
        case .steady: return first.name
        case .interval(_, let of): return "\(of) × \(first.amount)"
        }
    }

    /// What's planned: the length and targets of a step, and an interval block's rest.
    public var meta: String {
        let first = steps[0]
        var bits: [String] = []
        if case .interval = first.kind {
            if let target = first.target { bits.append("Target \(CardioFormat.clock(target))") }
        } else {
            bits.append(first.amount)
        }
        bits += first.targets.map(\.inline)
        if case .interval = first.kind {
            bits.append(first.rest.map { "\(CardioFormat.clock($0)) rest" } ?? "no rest")
        }
        return bits.joined(separator: " · ")
    }
}

public struct CardioStep: Identifiable, Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        case warmUp, coolDown, steady
        case interval(number: Int, of: Int)
    }

    public var kind: Kind
    public var slot: Slot
    /// The activity's name.
    public var name: String
    /// The rest after it, before the next round.
    public var rest: TimeInterval?
    /// What its activity logs, so a swap to a bike drops a treadmill's incline; nil shows every target.
    public var logs: Set<String>?

    public var id: String { slot.id }
    var planned: Metrics { slot.effort.metrics ?? [:] }

    /// `WARM-UP`, `INTERVAL 2 OF 6 · 800 M` or the activity's name, over the step's clock.
    public var caption: String {
        switch kind {
        case .warmUp: return "WARM-UP"
        case .coolDown: return "COOL-DOWN"
        case .steady: return name.uppercased()
        case .interval(let n, let of):
            let base = "INTERVAL \(n) OF \(of)"
            return meters == nil ? base : "\(base) · \(amount.uppercased())"
        }
    }

    /// How far, in meters, when the step is a distance: it ends when you tap End.
    public var meters: Double? { planned["distance"]?.bounds("distance")?.lowerBound }

    /// How long it lasts, for a step on a countdown.
    public var seconds: TimeInterval? {
        meters == nil ? planned["duration"]?.bounds("duration")?.lowerBound : nil
    }

    /// The time to cover a distance step in.
    public var target: ClosedRange<TimeInterval>? {
        meters == nil ? nil : planned["duration"]?.bounds("duration")
    }

    /// `Warm-up`, `Interval 3` or the activity's name, in a list.
    public var title: String {
        switch kind {
        case .warmUp: return "Warm-up"
        case .coolDown: return "Cool-down"
        case .steady: return name
        case .interval(let n, _): return "Interval \(n)"
        }
    }

    /// `800 m · target 3:44–3:52`, or `3:00 · 8.0 mph`, in a list.
    public var plan: String {
        var bits = [amount]
        if let target { bits.append("target \(CardioFormat.clock(target))") }
        bits += targets.map(\.inline)
        return bits.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    /// How long it took, once logged.
    public var taken: TimeInterval? { slot.logged?.payload.metrics?["duration"]?.bounds("duration")?.lowerBound }

    /// `800 m` for a distance, else `3:00`.
    public var amount: String {
        if meters != nil, let distance = planned["distance"] { return distance.display }
        return seconds.map { CardioFormat.clock($0) } ?? ""
    }

    /// Pace, speed, incline, heart rate and power to hold, in the order they're shown.
    public var targets: [CardioTarget] {
        var out: [CardioTarget] = []
        let planned = self.planned.filter { logs?.contains($0.key) ?? true }
        if let pace = planned["pace"], let range = pace.bounds("pace") {
            if slot.activityId.hasPrefix("treadmill") {
                out.append(CardioTarget(code: "pace", label: "SPEED", value: CardioFormat.speed(range, unit: pace.unit)))
            } else {
                out.append(CardioTarget(code: "pace", label: "PACE", value: CardioFormat.pace(range, unit: pace.unit)))
            }
        }
        if let incline = planned["incline"], let range = incline.bounds("incline") {
            out.append(CardioTarget(code: "incline", label: "INCLINE", value: CardioFormat.range(range) + "%",
                                    inline: CardioFormat.range(range) + "% incline"))
        }
        if let power = planned["power"], let range = power.bounds("power") {
            out.append(CardioTarget(code: "power", label: "POWER", value: CardioFormat.range(range) + " W"))
        }
        if let heart = planned["heart_rate"], let range = heart.bounds("heart_rate") {
            out.append(CardioTarget(code: "heart_rate", label: "HEART RATE", value: CardioFormat.range(range) + " bpm"))
        }
        return out
    }

    /// How a distance step's time compares with its target.
    public func result(after seconds: TimeInterval) -> CardioResult? {
        guard let target else { return nil }
        let taken = seconds.rounded()
        if taken < target.lowerBound { return .fast(target.lowerBound - taken) }
        if taken > target.upperBound { return .slow(taken - target.upperBound) }
        return .onTarget
    }

    /// What to log once it ends: how long it took, and how far for a distance step.
    public func logged(after seconds: TimeInterval) -> Metrics {
        var out: Metrics = ["duration": .exact(seconds.rounded(), unit: "s")]
        if meters != nil, let distance = planned["distance"], let value = distance.startingNumber {
            out["distance"] = .exact(value, unit: distance.unit)
        }
        return out
    }
}

public enum CardioResult: Equatable, Sendable {
    case onTarget
    case fast(TimeInterval)
    case slow(TimeInterval)

    /// `On target`, `Fast` or `Slow`.
    public var word: String {
        switch self {
        case .onTarget: return "On target"
        case .fast: return "Fast"
        case .slow: return "Slow"
        }
    }
}

/// One target to hold during a step, such as `PACE` `8:51 / mi`.
public struct CardioTarget: Identifiable, Equatable, Sendable {
    public var code: String
    public var label: String
    public var value: String
    /// How it reads in a line of text, such as `1% incline`.
    public var inline: String

    public init(code: String, label: String, value: String, inline: String? = nil) {
        self.code = code
        self.label = label
        self.value = value
        self.inline = inline ?? value
    }

    public var id: String { code }
}

public enum CardioFormat {
    /// `3:48`, or `3:44–3:52` for a range.
    public static func clock(_ range: ClosedRange<TimeInterval>) -> String {
        range.lowerBound == range.upperBound ? clock(range.lowerBound)
            : "\(clock(range.lowerBound))–\(clock(range.upperBound))"
    }

    /// `3:48`, or `1:00:00` past an hour.
    public static func clock(_ seconds: TimeInterval) -> String {
        let total = max(0, Int(seconds.rounded()))
        let h = total / 3600, m = (total % 3600) / 60, s = total % 60
        return h > 0 ? String(format: "%d:%02d:%02d", h, m, s) : String(format: "%d:%02d", m, s)
    }

    /// `12`, or `140–155`.
    static func range(_ range: ClosedRange<Double>) -> String {
        range.lowerBound == range.upperBound ? formatNumber(range.lowerBound)
            : "\(formatNumber(range.lowerBound))–\(formatNumber(range.upperBound))"
    }

    /// Seconds per kilometer as `8:51 / mi`, `2:05 / 500m` or `5:30 / km`, per the unit the plan wrote it in.
    static func pace(_ perKm: ClosedRange<Double>, unit: String?) -> String {
        let (per, label) = paceUnit(unit)
        let lo = perKm.lowerBound * per, hi = perKm.upperBound * per
        return clock(lo...hi) + " / " + label
    }

    /// A pace as a treadmill's speed: `8.0 mph` for a plan in miles, else `12.9 km/h`.
    static func speed(_ perKm: ClosedRange<Double>, unit: String?) -> String {
        let miles = unit == "s/[mi_i]"
        let perHour = { (secondsPerKm: Double) -> Double in
            let kmh = secondsPerKm > 0 ? 3600 / secondsPerKm : 0
            return ((miles ? kmh / 1.609344 : kmh) * 10).rounded() / 10
        }
        let fast = perHour(perKm.lowerBound), slow = perHour(perKm.upperBound)
        let text = fast == slow ? String(format: "%.1f", fast) : String(format: "%.1f–%.1f", slow, fast)
        return text + (miles ? " mph" : " km/h")
    }

    /// Seconds per kilometer to the unit's own distance, and its label.
    private static func paceUnit(_ unit: String?) -> (Double, String) {
        switch unit {
        case "s/[mi_i]": return (1.609344, "mi")
        case "s/(500.m)": return (0.5, "500m")
        case "s/(100.m)": return (0.1, "100m")
        default: return (1, "km")
        }
    }
}

/// A finished cardio session: how long it took and each step's time.
public struct CardioSummary: Identifiable, Equatable, Sendable {
    public struct Row: Identifiable, Equatable, Sendable {
        public var id: String
        public var title: String
        public var seconds: TimeInterval
        public var result: CardioResult?
    }

    public var name: String
    public var duration: TimeInterval?
    public var rows: [Row]
    public var intervalsDone: Int
    public var intervals: Int

    public init(plan: CardioPlan, name: String, duration: TimeInterval?) {
        self.name = name
        self.duration = duration
        rows = plan.steps.compactMap { step in
            step.taken.map { Row(id: step.id, title: step.title, seconds: $0, result: step.result(after: $0)) }
        }
        let intervals = plan.steps.filter { if case .interval = $0.kind { return true } else { return false } }
        self.intervals = intervals.count
        intervalsDone = intervals.filter { $0.slot.logged != nil }.count
    }

    public var id: String { name + rows.map(\.id).joined(separator: ",") }
    /// How many distance intervals came in on target, out of those with a target.
    public var onTarget: (hit: Int, of: Int) {
        let judged = rows.compactMap(\.result)
        return (judged.filter { $0 == .onTarget }.count, judged.count)
    }
}

extension Measure {
    /// Its bounds in the code's own unit: an exact value at both ends, or the range it names.
    public func bounds(_ code: String) -> ClosedRange<Double>? {
        let factor = unit.flatMap { MetricRegistry.spec(code)?.factors[$0] } ?? 1
        guard let lo = value?.number ?? min ?? max, let hi = value?.number ?? max ?? min else { return nil }
        return (Swift.min(lo, hi) * factor)...(Swift.max(lo, hi) * factor)
    }
}

/// A cardio step's clock: when the step started, and the time it has stood paused.
public struct CardioClock: Equatable, Sendable {
    public var startedAt: Date
    public var pausedAt: Date?
    public var paused: TimeInterval = 0

    public init(startedAt: Date) {
        self.startedAt = startedAt
    }

    public var isPaused: Bool { pausedAt != nil }

    /// Time on the step, leaving out every pause.
    public func elapsed(at now: Date) -> TimeInterval {
        max(0, (pausedAt ?? now).timeIntervalSince(startedAt) - paused)
    }

    public func pausing(at now: Date) -> CardioClock {
        var out = self
        if out.pausedAt == nil { out.pausedAt = now }
        return out
    }

    public func resuming(at now: Date) -> CardioClock {
        var out = self
        if let at = out.pausedAt { out.paused += now.timeIntervalSince(at) }
        out.pausedAt = nil
        return out
    }

    /// When `step` ran out, if it is timed and its time is up by `now`; never while paused. The step ends then, not
    /// when the phone next looks, so a step keeps its time while the phone sleeps.
    public func ranOut(_ step: CardioStep, by now: Date) -> Date? {
        guard !isPaused, let seconds = step.seconds, elapsed(at: now) >= seconds else { return nil }
        return startedAt.addingTimeInterval(paused + seconds)
    }

    /// The next step's clock: from when `rest` runs out, or from `end` when no rest follows.
    public static func after(_ end: Date, rest: Countdown?) -> CardioClock {
        CardioClock(startedAt: rest?.endsAt ?? end)
    }
}
