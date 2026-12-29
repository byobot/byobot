// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// What a workout came to: each exercise and run beside the last time, and the totals.
public struct Recap: Equatable, Sendable {
    /// An exercise, a run or its intervals.
    public struct Item: Identifiable, Equatable, Sendable {
        public var id: String
        public var name: String
        /// `82.5 kg × 5, 5, 6`, `3:47 average` or `15:00 · 138 bpm`; nil with none of it done.
        public var done: String?
        /// `3 sets left`; nil once it's all done.
        public var left: String?
        /// `Dec 23 · 80 kg × 5, 5, 5`.
        public var last: String?
        /// `Treadmill Walk · 5:00 warmup, 5:00 cooldown`: what went around it.
        public var around: String?
        public var change: Change?
        /// How long each interval over a distance took, and the time to do it in.
        public var intervals: [Interval] = []
        public var target: ClosedRange<TimeInterval>?

        /// `6 of 6 in 3:44–3:52`; nil without a time to aim for.
        public var onTarget: String? {
            guard let target, !intervals.isEmpty else { return nil }
            return "\(hits) of \(intervals.count) in \(CardioFormat.clock(target))"
        }

        public var allOnTarget: Bool { hits == intervals.count }
        private var hits: Int { intervals.filter { $0.result == .onTarget }.count }
    }

    public struct Interval: Identifiable, Equatable, Sendable {
        public var id: String
        public var seconds: TimeInterval
        public var result: CardioResult?
    }

    /// Against the last time you did it.
    public enum Change: Equatable, Sendable {
        case new
        /// `5 kg`, `1 rep` or `5 s faster`.
        case up(String)
        case down(String)
    }

    /// A line for what isn't the work itself: `Warmup`, `5 drills`.
    public struct Aside: Identifiable, Equatable, Sendable {
        public var id: String
        public var title: String
        public var value: String
    }

    public var items: [Item] = []
    public var asides: [Aside] = []
    /// Working sets done and planned. Cardio has none.
    public var setsDone = 0
    public var sets = 0
    /// The weight moved in the working sets.
    public var kilograms = 0.0
    public var meters = 0.0
    /// The average over the steps a strap was on for, by how long each took.
    public var heartRate: Int?
    /// The cardio you did longest, warmups aside.
    public var cardio: String?
    /// The units most of it was logged in.
    var loadUnit: String?
    var distanceUnit: String?

    public var unfinished: [Item] { items.filter { $0.left != nil } }
    /// Something was logged.
    public var begun: Bool { items.contains { $0.done != nil || $0.around != nil } || !asides.isEmpty }

    /// `6,050 kg`, in the unit you lift in.
    public func weight(_ kilograms: Double) -> String { Self.amount(kilograms, "load", in: loadUnit ?? "kg") }

    /// `6,050 kg · 7 sets · 47 min`, or `4,800 m · 50 min · 164 bpm`.
    public func totals(after seconds: TimeInterval) -> String {
        var bits: [String] = []
        if kilograms > 0 { bits.append(weight(kilograms)) }
        if sets > 0 {
            let count = "\(sets) set\(sets == 1 ? "" : "s")"
            bits.append(setsDone < sets ? "\(setsDone) of \(count)" : count)
        }
        if meters > 0 { bits.append(Self.amount(meters, "distance", in: distanceUnit ?? "m")) }
        bits.append(CardioFormat.duration(seconds))
        if let heartRate { bits.append("\(heartRate) bpm") }
        return bits.joined(separator: " · ")
    }

    /// The thing to picture it by. `turn` is the workout's place among yours, and `seconds` how long it took.
    public func comparison(turn: Int, after seconds: TimeInterval) -> Comparison? {
        guard begun else { return nil }
        let miles = loadUnit.map { $0 == "[lb_av]" } ?? distanceUnit.map { $0 == "[mi_i]" }
            ?? (Locale.current.measurementSystem == .us)
        return Comparison.lifted(kilograms, turn: turn) ?? Comparison.passed(meters, on: cardio)
            ?? Comparison.during(seconds, on: setsDone > 0 ? nil : cardio, miles: miles)
    }

    static func amount(_ standard: Double, _ code: String, in unit: String) -> String {
        let own = standard / (MetricRegistry.spec(code)?.factors[unit] ?? 1)
        let digits = code == "distance" && unit != "m" ? 0...2 : 0...0
        return "\(own.formatted(.number.precision(.fractionLength(digits)))) \(UnitLabel.text(unit))"
    }
}

extension Workout {
    /// What it came to with `efforts`, every set of its session, and the kilograms `lifted` in them, beside the
    /// `lastTimes` before it.
    public func recap(_ efforts: [PerformedEffort], lifted: Double, lastTimes: [String: LastTime]) -> Recap {
        var out = Recap()
        out.kilograms = lifted
        let planned = Set(logged.values.flatMap(\.values).map(\.id))
        let extras = efforts.filter { !planned.contains($0.id) && $0.isWorkingSet }
        let isCardio = { (id: String) in activity(id)?.isCardio == true }

        var lifts = Lifts()
        for station in stations {
            switch station.kind {
            case .warmup:
                let drills = Set(station.slots.filter { $0.logged != nil }.map(\.activityId)).count
                if drills > 0 {
                    out.asides.append(.init(id: station.id, title: "Warmup", value: "\(drills) drill\(drills == 1 ? "" : "s")"))
                }
            case .exercise, .superset:
                station.working.sets.forEach { lifts.add($0) }
            case .cardio:
                guard let plan = CardioPlan(station, in: self) else { continue }
                let easy = plan.parts.filter { $0.kind.isWarmup && $0.steps[0].taken != nil }
                let work = plan.parts.filter { !$0.kind.isWarmup }.flatMap(\.byActivity)
                for (i, part) in work.enumerated() {
                    lifts.order.append(.cardio(part, around: i == 0 ? Recap.around(easy) : nil))
                }
                if work.isEmpty {
                    out.asides += easy.map {
                        .init(id: $0.id, title: $0.kind.title, value: CardioFormat.clock($0.steps[0].taken ?? 0))
                    }
                }
            }
        }
        for effort in extras where !isCardio(effort.activityId) { lifts.add(effort) }

        for entry in lifts.order {
            switch entry {
            case .lift(let id):
                out.items.append(.init(lifts.done[id] ?? [], left: lifts.left[id] ?? 0, id: id, name: name(id),
                                       last: lifts.last(id, in: lastTimes)))
            case .cardio(let part, let around):
                var item = Recap.Item(part, last: lastTimes[part.steps[0].slot.activityId])
                item.around = around
                out.items.append(item)
            }
        }
        for effort in extras where isCardio(effort.activityId) {
            out.items.append(.init(steady: effort.payload.metrics ?? [:], id: effort.id, name: name(effort.activityId),
                                   last: lastTimes[effort.activityId]))
        }

        out.setsDone = lifts.done.values.reduce(0) { $0 + $1.count }
        out.sets = out.setsDone + lifts.left.values.reduce(0, +)
        out.loadUnit = Recap.most(efforts.filter(\.isWorkingSet).map { $0.payload.metrics?["load"]?.unit })
        out.add(cardio: efforts.filter { isCardio($0.activityId) })
        return out
    }
}

extension Recap {
    fileprivate mutating func add(cardio efforts: [PerformedEffort]) {
        let far = efforts.compactMap { $0.payload.metrics?["distance"] }
        meters = far.reduce(0) { $0 + ($1.bounds("distance")?.lowerBound ?? 0) }
        distanceUnit = Self.most(far.map(\.unit))
        let work = efforts.contains(where: \.isWorkingSet) ? efforts.filter(\.isWorkingSet) : efforts
        let timed = efforts.map { (effort: $0, seconds: $0.payload.metrics?["duration"]?.bounds("duration")?.lowerBound ?? 0) }
        let mainly = Set(work.map(\.id))
        cardio = Dictionary(grouping: timed.filter { mainly.contains($0.effort.id) }, by: \.effort.activityId)
            .max { a, b in
                let (x, y) = (a.value.reduce(0) { $0 + $1.seconds }, b.value.reduce(0) { $0 + $1.seconds })
                return (x, b.key) < (y, a.key)
            }?.key
        let read = timed.compactMap { step in
            step.effort.payload.metrics?["heart_rate"]?.value?.number.map { (bpm: $0, seconds: step.seconds) }
        }
        let seconds = read.reduce(0) { $0 + $1.seconds }
        heartRate = seconds > 0 ? Int((read.reduce(0) { $0 + $1.bpm * $1.seconds } / seconds).rounded()) : nil
    }

    /// `Treadmill Walk · 5:00 warmup, 5:00 cooldown`, naming each activity that isn't the one it's around.
    fileprivate static func around(_ parts: [CardioPart]) -> String? {
        let times = { (parts: [CardioPart]) in
            parts.map { "\(CardioFormat.clock($0.steps[0].taken ?? 0)) \($0.kind.rawValue)" }.joined(separator: ", ")
        }
        guard !parts.isEmpty else { return nil }
        let names = parts.map(\.other)
        if Set(names).count == 1 { return [names[0], times(parts)].compactMap { $0 }.joined(separator: " · ") }
        return parts.map { [$0.other, times([$0])].compactMap { $0 }.joined(separator: " · ") }.joined(separator: ", ")
    }

    fileprivate static func most(_ units: [String?]) -> String? {
        Dictionary(grouping: units.compactMap { $0 }, by: { $0 }).max { ($0.value.count, $1.key) < ($1.value.count, $0.key) }?.key
    }
}

/// The exercises and runs in the order they come up, with each exercise's sets together wherever they were done.
private struct Lifts {
    enum Entry {
        case lift(String)
        case cardio(CardioPart, around: String?)
    }

    var order: [Entry] = []
    var done: [String: [Metrics]] = [:]
    var left: [String: Int] = [:]
    /// Done one arm or leg at a time.
    var sided: Set<String> = []

    /// A set with a side for each arm or leg counts by the weaker one, once both are done.
    mutating func add(_ set: [Slot]) {
        let logged = set.compactMap(\.logged)
        let id = logged.first?.activityId ?? set[0].activityId
        see(id)
        if set.count > 1 { sided.insert(id) }
        if logged.count < set.count {
            left[id, default: 0] += 1
        } else {
            done[id, default: []] += Self.weaker(logged.map { $0.payload.metrics ?? [:] })
        }
    }

    /// The last time's sets, counted the same way.
    func last(_ id: String, in lastTimes: [String: LastTime]) -> LastTime? {
        guard var last = lastTimes[id], sided.contains(id), last.sets.count.isMultiple(of: 2) else { return lastTimes[id] }
        last.sets = stride(from: 0, to: last.sets.count, by: 2).flatMap { Self.weaker(Array(last.sets[$0...$0 + 1])) }
        return last
    }

    private static func weaker(_ sides: [Metrics]) -> [Metrics] {
        sides.min { $0.amount < $1.amount }.map { [$0] } ?? []
    }

    mutating func add(_ effort: PerformedEffort) {
        see(effort.activityId)
        done[effort.activityId, default: []].append(effort.payload.metrics ?? [:])
    }

    private mutating func see(_ id: String) {
        guard done[id] == nil, left[id] == nil else { return }
        done[id] = []
        order.append(.lift(id))
    }
}

extension Metrics {
    /// Reps, else seconds.
    fileprivate var amount: Double { self["reps"]?.value?.number ?? seconds ?? 0 }
    fileprivate var seconds: Double? { self["duration"]?.bounds("duration")?.lowerBound }
    fileprivate var meters: Double? { self["distance"]?.bounds("distance")?.lowerBound }
    fileprivate var kilograms: Double? { self["load"]?.bounds("load")?.lowerBound }
}

extension Recap.Item {
    fileprivate init(_ sets: [Metrics], left: Int, id: String, name: String, last: LastTime?) {
        self.init(id: id, name: name, done: LastTime.line(sets), left: left > 0 ? "\(left) set\(left == 1 ? "" : "s") left" : nil)
        guard let last, !last.elsewhere else { return }
        if last.sets.isEmpty {
            change = sets.isEmpty ? nil : .new
        } else {
            self.last = last.line
            change = left > 0 || sets.isEmpty ? nil : Self.change(sets, last.sets)
        }
    }

    fileprivate init(_ part: CardioPart, last: LastTime?) {
        let done = part.steps.compactMap { $0.slot.logged?.payload.metrics }
        guard part.kind == .intervals else {
            self.init(steady: done.first, id: part.id, name: part.steps[0].name, last: last)
            if done.isEmpty { left = [part.steps[0].amount, "left"].filter { !$0.isEmpty }.joined(separator: " ") }
            return
        }
        self.init(id: "\(part.id)/\(part.steps[0].slot.activityId)", name: part.steps[0].name)
        let undone = part.steps.filter { $0.slot.logged == nil }.count
        if undone > 0 { left = "\(undone) interval\(undone == 1 ? "" : "s") left" }
        guard !done.isEmpty else { return }
        guard let meters = part.steps[0].meters else {
            self.done = "\(done.count) × \(Self.length(of: done))"
            return
        }
        intervals = part.steps.compactMap { step in
            step.taken.map { .init(id: step.id, seconds: $0, result: step.result(after: $0)) }
        }
        target = part.steps[0].target
        let same = last?.sets.filter { $0.meters.map { abs($0 - meters) < 1 } ?? false } ?? []
        let amount = "\(done.count) × \(part.steps[0].amount)"
        compare(done, last: last, same)
        self.done = [amount, self.done].compactMap { $0 }.joined(separator: " · ")
    }

    /// `4:00`, or `3:20–4:00` when some were cut short.
    private static func length(of intervals: [Metrics]) -> String {
        let times = intervals.compactMap(\.seconds)
        guard let low = times.min(), let high = times.max() else { return "" }
        return CardioFormat.clock(low...high)
    }

    fileprivate init(steady metrics: Metrics?, id: String, name: String, last: LastTime?) {
        self.init(id: id, name: name)
        guard let metrics else { return }
        done = Self.steady(metrics)
        guard let before = last?.sets.first else { return }
        self.last = last.flatMap { $0.dated(Self.steady(before)) }
        if let far = metrics.meters, let then = before.meters, abs(far - then) <= then / 100 {
            change = Self.faster(metrics.seconds, before.seconds)
        }
    }

    /// Intervals over one distance, by their average time.
    private mutating func compare(_ sets: [Metrics], last: LastTime?, _ before: [Metrics]) {
        let average = { (sets: [Metrics]) -> Double? in
            let times = sets.compactMap(\.seconds)
            return times.isEmpty ? nil : (times.reduce(0, +) / Double(times.count)).rounded()
        }
        let text = { (seconds: Double) in "\(CardioFormat.clock(seconds)) average" }
        done = average(sets).map(text)
        guard let last, let then = average(before) else { return }
        self.last = last.dated(text(then))
        if left == nil { change = Self.faster(average(sets), then) }
    }

    /// `5 km · 25:10 · 150 bpm`.
    private static func steady(_ metrics: Metrics) -> String {
        [metrics["distance"]?.display, metrics.seconds.map(CardioFormat.clock),
         metrics["heart_rate"]?.value?.number.map { "\(Int(capped: $0)) bpm" }].compactMap { $0 }.joined(separator: " · ")
    }

    private static func faster(_ now: Double?, _ then: Double?) -> Recap.Change? {
        guard let now, let then, now.rounded() != then.rounded() else { return nil }
        let seconds = "\(Int(capped: abs(now - then))) s"
        return now < then ? .up("\(seconds) faster") : .down("\(seconds) slower")
    }

    /// A heavier top set, else more reps or time over the sets done both times, else more sets.
    private static func change(_ now: [Metrics], _ then: [Metrics]) -> Recap.Change? {
        let said = { (more: Bool, text: String) -> Recap.Change in more ? .up(text) : .down(text) }
        let top = { (sets: [Metrics]) in sets.max { ($0.kilograms ?? 0) < ($1.kilograms ?? 0) }?["load"] }
        if let load = top(now), let before = top(then), let a = load.bounds("load")?.lowerBound,
           let b = before.bounds("load")?.lowerBound, abs(a - b) > 0.05 {
            let own = abs(a - b) / (load.unit.flatMap { MetricRegistry.spec("load")?.factors[$0] } ?? 1)
            return said(a > b, Measure.exact((own * 10).rounded() / 10, unit: load.unit).display)
        }
        let more = zip(now, then).reduce(0) { $0 + $1.0.amount - $1.1.amount }
        if more != 0 {
            let amount = Int(capped: abs(more))
            return said(more > 0, now[0]["reps"] == nil ? "\(amount) s" : "\(amount) rep\(amount == 1 ? "" : "s")")
        }
        let sets = now.count - then.count
        return sets == 0 ? nil : said(sets > 0, "\(abs(sets)) set\(abs(sets) == 1 ? "" : "s")")
    }
}

extension LastTime {
    /// `Dec 17 · 135 kg × 5, 5, 5`.
    var line: String? { dated(Self.line(sets)) }

    func dated(_ text: String?) -> String? {
        let day = date.flatMap { LocalDate.date($0) }?.formatted(.dateTime.month(.abbreviated).day())
        return [day, text].compactMap { $0 }.joined(separator: " · ")
    }

    /// `140 kg × 5, 5, 5`, with each change of weight after a dot: `100 kg × 5 · 90 kg × 8, 8`.
    static func line(_ sets: [Metrics]) -> String? {
        guard !sets.isEmpty else { return nil }
        var runs: [(load: String?, sets: [Metrics])] = []
        for metrics in sets {
            let load = metrics["load"]?.display
            if let last = runs.last, last.load == load {
                runs[runs.count - 1].sets.append(metrics)
            } else {
                runs.append((load, [metrics]))
            }
        }
        return runs.map { run in
            let amounts = run.sets.compactMap { metrics in
                metrics["reps"].map(\.display) ?? metrics.seconds.map(CardioFormat.clock)
            }
            guard !amounts.isEmpty else { return run.load ?? "\(run.sets.count) set\(run.sets.count == 1 ? "" : "s")" }
            let list = amounts.joined(separator: ", ")
            if let load = run.load { return "\(load) × \(list)" }
            return run.sets[0]["reps"] == nil ? list : "\(list) reps"
        }.joined(separator: " · ")
    }
}
