// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The steps of a workout's cardio, in the order you'll do them.
public struct CardioPlan: Sendable {
    public let station: Station
    public let steps: [CardioStep]

    /// Nil unless `station` is cardio.
    public init?(_ station: Station, in workout: Workout) {
        guard station.kind == .cardio else { return nil }
        self.station = station
        let slots = station.slots
        let beforeWork = Set(workout.slots.prefix(while: \.isWarmUp).map(\.id))
        steps = slots.enumerated().map { i, slot in
            let kind: CardioStep.Kind
            if slot.isWarmUp {
                kind = beforeWork.contains(slot.id) ? .warmUp : .coolDown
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

    /// `Treadmill Run`, or each activity in order when there are several.
    public var name: String {
        steps.map(\.name).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }.joined(separator: " + ")
    }

    public func step(_ slotId: String) -> CardioStep? { steps.first { $0.id == slotId } }

    /// The clock for the step after `step`, which ended at `end` with `rest` to follow; nil when none is left.
    public func clock(after step: CardioStep, at end: Date, rest: Countdown?) -> CardioClock? {
        steps.first { $0.slot.logged == nil && $0.id != step.id }
            .map { CardioClock(slotId: $0.id, startedAt: rest?.endsAt ?? end) }
    }

    /// The step to do now; nil once every step is logged.
    public var current: CardioStep? { steps.first { $0.slot.logged == nil } }
    /// The steps not done yet.
    public var remaining: [CardioStep] { steps.filter { $0.slot.logged == nil } }
    public var finished: [CardioStep] { steps.filter { $0.slot.logged != nil } }

    /// About how long it takes: each step's time, a distance step's slowest target, and the rests. Nil when a step has
    /// neither time.
    public var estimate: TimeInterval? {
        steps.reduce(TimeInterval?(0)) { sum, step in
            guard let sum, let time = step.seconds ?? step.target?.upperBound else { return nil }
            return sum + time + (step.rest ?? 0)
        }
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
}

extension Workout {
    /// The cardio that holds the step `slotId`.
    public func cardio(holding slotId: String?) -> CardioPlan? {
        stations.first { $0.slots.contains { $0.id == slotId } }.flatMap { CardioPlan($0, in: self) }
    }

    /// Nothing but cardio, so its first step goes on the clock with the workout.
    public var onlyCardio: Bool {
        !stations.isEmpty && stations.allSatisfy { $0.kind == .cardio }
    }

    /// When working time began: the first working set or step logged, or `clock` while that cardio is under way. Nil
    /// during warmup.
    public func workBegan(clock: CardioClock?) -> Date? {
        let logged = slots.filter { !$0.isWarmUp }.compactMap { $0.logged.flatMap { Timestamp.date($0.performedAt) } }.min()
        let timed = clock.flatMap { cardio(holding: $0.slotId) == nil ? nil : $0.startedAt }
        return [logged, timed].compactMap { $0 }.min()
    }

    /// The clock as the workout, begun at `startedAt`, left it: on the step after the last one logged and the rest that
    /// followed, or on the first when the workout is only cardio. Nil when a lift was the last thing done, and while a
    /// mixed workout is still in warmup. A rest under way when the app closed counts as planned.
    public func cardioUnderWay(startedAt: Date, now: Date) -> CardioClock? {
        let done = slots.compactMap { slot in
            slot.logged.flatMap { Timestamp.date($0.payload.time.end ?? $0.performedAt) }.map { (slot: slot, end: $0) }
        }
        guard let last = done.max(by: { $0.end < $1.end }) else {
            guard onlyCardio, let step = stations.first?.next else { return nil }
            return CardioClock(slotId: step.id, startedAt: startedAt)
        }
        guard let plan = cardio(holding: last.slot.id), let next = plan.current else { return nil }
        let rest = last.slot.logged?.payload.metrics?["rest"]?.bounds("rest")?.lowerBound
            ?? plan.step(last.slot.id)?.rest ?? 0
        return CardioClock(slotId: next.id, startedAt: min(now, last.end.addingTimeInterval(rest)))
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
    public var name: String { steps[0].isInterval ? amount : steps[0].title }
    /// `Warm-up` or the activity's name, beside `amount`.
    public var title: String { steps[0].isInterval ? steps[0].name : steps[0].title }

    /// `10:00`, or `6 × 800 m` for intervals.
    public var amount: String {
        guard case .interval(_, let of) = steps[0].kind else { return steps[0].amount }
        return "\(of) × \(steps[0].amount)"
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

    public var isInterval: Bool {
        if case .interval = kind { return true }
        return false
    }

    /// Its pace reads as the machine's speed.
    var isTreadmill: Bool { slot.activityId.hasPrefix("treadmill") }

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
            if isTreadmill {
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

    /// `End interval 3`, `Skip warm-up` or `End run`: what stops it early.
    public var endLabel: String {
        switch kind {
        case .warmUp: return "Skip warm-up"
        case .coolDown: return "Skip cool-down"
        case .interval(let n, _): return "End interval \(n)"
        case .steady: return "End " + (name.split(separator: " ").last.map(String.init)?.lowercased() ?? "step")
        }
    }

    /// How a distance step's time compares with its target.
    public func result(after seconds: TimeInterval) -> CardioResult? {
        guard let target else { return nil }
        let taken = seconds.rounded()
        if taken < target.lowerBound { return .fast(target.lowerBound - taken) }
        if taken > target.upperBound { return .slow(taken - target.upperBound) }
        return .onTarget
    }

    /// Its clock once `elapsed` seconds in: the time left on a timed step, a distance step's own time so far.
    public func reading(after elapsed: TimeInterval) -> String {
        CardioFormat.clock(seconds.map { max(0, $0 - elapsed.rounded(.down)) } ?? elapsed.rounded(.down))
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

    /// `52 min`, or `1 h 10 min`.
    public static func duration(_ seconds: TimeInterval) -> String {
        let minutes = Int((seconds / 60).rounded())
        return minutes >= 60 ? "\(minutes / 60) h \(minutes % 60) min" : "\(minutes) min"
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

/// Cardio you've done: each step's time, and how the intervals went.
public struct CardioSummary: Identifiable, Equatable, Sendable {
    public struct Row: Identifiable, Equatable, Sendable {
        public var id: String
        public var title: String
        public var seconds: TimeInterval
        public var result: CardioResult?
    }

    public var id: String
    /// `Treadmill Run`.
    public var name: String
    public var rows: [Row]
    public var intervalsDone: Int
    public var intervals: Int
    /// The average over the steps a strap was on for, by how long each took.
    public var heartRate: Int?

    public init(plan: CardioPlan) {
        id = plan.station.id
        name = plan.name
        rows = plan.steps.compactMap { step in
            step.taken.map { Row(id: step.id, title: step.title, seconds: $0, result: step.result(after: $0)) }
        }
        let intervals = plan.steps.filter(\.isInterval)
        self.intervals = intervals.count
        intervalsDone = intervals.filter { $0.slot.logged != nil }.count
        let read = plan.steps.compactMap { step -> (bpm: Double, seconds: TimeInterval)? in
            guard let bpm = step.slot.logged?.payload.metrics?["heart_rate"]?.value?.number, let seconds = step.taken,
                  seconds > 0 else { return nil }
            return (bpm, seconds)
        }
        let seconds = read.reduce(0) { $0 + $1.seconds }
        heartRate = seconds > 0 ? Int((read.reduce(0) { $0 + $1.bpm * $1.seconds } / seconds).rounded()) : nil
    }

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
        return range.map { ($0.lowerBound * factor)...($0.upperBound * factor) }
    }
}

/// A cardio step's clock: which step it times, when that started, and how long it has stood paused.
public struct CardioClock: Equatable, Sendable {
    public var slotId: String
    public var startedAt: Date
    public var pausedAt: Date?
    public var paused: TimeInterval = 0

    public init(slotId: String, startedAt: Date) {
        self.slotId = slotId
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
}
