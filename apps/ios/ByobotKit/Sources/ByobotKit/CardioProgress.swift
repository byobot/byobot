// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public struct CardioProgress: Decodable, Equatable, Sendable {
    /// Seconds and meters.
    public struct Amount: Decodable, Equatable, Sendable {
        public var duration: Double
        public var distance: Double
    }

    public struct Week: Decodable, Equatable, Sendable, Identifiable {
        public var id: String
        public var duration: Double

        enum CodingKeys: String, CodingKey {
            case duration
            case id = "starts_on"
        }

        public var start: Date { LocalDate.date(id) ?? .distantPast }
    }

    public var perWeek: Amount
    /// Oldest first, this week last.
    public var weeks: [Week]
    /// What you do most first, then what you've left, the last left first.
    public var kinds: [CardioKind]
    /// Newest first.
    public var workouts: [CardioWorkout]

    enum CodingKeys: String, CodingKey {
        case weeks, kinds, workouts
        case perWeek = "per_week"
    }

    public var weekAxis: ChartAxis { ChartAxis(upTo: weeks.map(\.duration).max() ?? 0, steps: ChartAxis.seconds.filter { $0 >= 600 }) }
}

/// Miles or kilometers, as your phone's region has it.
public enum DistanceUnit: Sendable {
    case miles, kilometers

    public static var current: DistanceUnit { Locale.current.measurementSystem == .metric ? .kilometers : .miles }

    var meters: Double { self == .miles ? 1609.344 : 1000 }
    var label: String { self == .miles ? "mi" : "km" }
    var code: String { self == .miles ? "[mi_i]" : "km" }

    /// `5.1 mi`.
    public func text(_ meters: Double) -> String {
        "\((meters / self.meters).formatted(.number.precision(.fractionLength(0...1)))) \(label)"
    }
}

/// How a kind of cardio reads: a time, a pace, or a speed.
enum CardioReading: Equatable {
    /// An interval's time.
    case interval
    /// Time spent.
    case duration
    /// Seconds over `meters`.
    case pace(meters: Double, label: String)
    /// An hour's distance.
    case speed(DistanceUnit)

    /// `measure` as sport `id` gives it: a ride's speed, a rower's 500 m, a swim's 100 m, else a pace.
    init(_ measure: CardioKind.Measured, of id: String?, in unit: DistanceUnit) {
        switch (measure, id) {
        case (.interval, _): self = .interval
        case (.duration, _): self = .duration
        case (.pace, "outdoor_ride"), (.pace, "exercise_bike"): self = .speed(unit)
        case (.pace, "rower"): self = .pace(meters: 500, label: "500 m")
        case (.pace, "swimming"): self = .pace(meters: 100, label: "100 m")
        case (.pace, _): self = .pace(meters: unit.meters, label: unit.label)
        }
    }

    /// The core's seconds, or seconds a kilometer, as shown.
    func amount(_ core: Double) -> Double {
        switch self {
        case .interval, .duration: core
        case .pace(let meters, _): core * meters / 1000
        case .speed(let unit): core > 0 ? 3600 / core * 1000 / unit.meters : 0
        }
    }

    /// Its number, and the unit after it.
    func text(_ core: Double) -> (number: String, unit: String) {
        switch self {
        case .interval: (CardioFormat.clock(amount(core)), "")
        case .duration: (CardioFormat.duration(core), "")
        case .pace(_, let label): (CardioFormat.clock(amount(core)), "/ \(label)")
        case .speed(let unit): (label(amount(core)), unit == .miles ? "mph" : "km/h")
        }
    }

    /// An amount on a chart's axis. A time or a pace is drawn below zero, so faster is higher.
    func label(_ amount: Double) -> String {
        switch self {
        case .interval, .pace: CardioFormat.clock(abs(amount))
        case .duration: CardioFormat.duration(amount)
        case .speed: amount.formatted(.number.precision(.fractionLength(0...1)))
        }
    }

    /// What an axis may count in.
    var steps: [Double] {
        switch self {
        case .interval, .pace: ChartAxis.seconds
        case .duration: ChartAxis.seconds.filter { $0 >= 60 }
        case .speed: [0.5] + ChartAxis.weights
        }
    }

    func drawn(_ core: Double) -> Double {
        switch self {
        case .interval, .pace: -amount(core)
        case .duration, .speed: amount(core)
        }
    }

    func trend(from then: Double, to now: Double) -> Trend {
        switch self {
        case .interval, .pace:
            let gain = amount(then).rounded() - amount(now).rounded()
            return gain == 0 ? Trend("Same") : Trend("\(CardioFormat.span(abs(gain))) \(gain > 0 ? "faster" : "slower")", better: gain > 0)
        case .duration:
            let more = (now / 60).rounded() - (then / 60).rounded()
            return more == 0 ? Trend("Same") : Trend("\(formatNumber(abs(more))) min \(more > 0 ? "longer" : "shorter")")
        case .speed(let unit):
            let gain = (amount(now) * 10).rounded() - (amount(then) * 10).rounded()
            let by = "\(label(abs(gain) / 10)) \(unit == .miles ? "mph" : "km/h")"
            return gain == 0 ? Trend("Same") : Trend("\(by) \(gain > 0 ? "faster" : "slower")", better: gain > 0)
        }
    }
}

/// One kind of cardio over a lookback: a sport done steadily, intervals of one distance, or intervals by time.
public struct CardioKind: Decodable, Equatable, Sendable, Identifiable {
    enum Measured: String, Decodable, Sendable {
        case interval, pace, duration
    }

    struct Target: Decodable, Equatable, Sendable {
        var min: Double
        var max: Double
    }

    public struct Time: Decodable, Equatable, Sendable {
        public var workoutId: String
        var startedAt: String
        var value: Double
        public var heartRate: Double?
        var count: Int?
        var fastest: Double?
        var slowest: Double?
        var each: [Double]?
        var target: Target?
        var onTarget: Int?

        enum CodingKeys: String, CodingKey {
            case value, count, fastest, slowest, each, target
            case workoutId = "workout_id"
            case startedAt = "started_at"
            case heartRate = "heart_rate"
            case onTarget = "on_target"
        }
    }

    var activityId: String?
    var name: String?
    var distance: Measure?
    /// Intervals by time, over no distance.
    var timed: Bool?
    var measure: Measured
    public var current: Bool
    var workouts: Int
    var lastOn: String
    var now: Double
    var change: Double?
    /// In the order done.
    public var times: [Time]

    enum CodingKeys: String, CodingKey {
        case name, distance, timed, measure, current, workouts, now, change, times
        case activityId = "activity_id"
        case lastOn = "last_on"
    }

    public var id: String {
        [activityId ?? name, distance?.display ?? timed.map { _ in "intervals" }].compactMap { $0 }.joined(separator: " ")
    }

    /// `800 m`, with the sport in front where `others` do that distance too, `Treadmill Run intervals`, else the sport.
    public func title(among others: [CardioKind], in book: Book) -> String {
        let sport = CardioWorkout.sport(activityId ?? name, in: book)
        guard let distance else { return timed == true ? "\(sport) intervals" : sport }
        let shared = others.contains { $0.distance == distance && $0.activityId != activityId }
        return shared ? "\(sport) \(distance.display)" : distance.display
    }

    func reading(_ unit: DistanceUnit) -> CardioReading { CardioReading(measure, of: activityId ?? name, in: unit) }

    /// What it is now, such as `8:53` and `/ mi`.
    public func value(in unit: DistanceUnit) -> (number: String, unit: String) { reading(unit).text(now) }

    public func trend(in unit: DistanceUnit) -> Trend? {
        guard let change else { return .none(new: workouts == 1, current: current, last: lastOn) }
        return reading(unit).trend(from: now - change, to: now)
    }

    /// The latest time: `Tue, Dec 22 · 6 intervals`, or its pace.
    public func latest(in unit: DistanceUnit) -> String? {
        guard let last = times.last else { return nil }
        let value = reading(unit).text(last.value)
        let what = last.count.map { "\($0) intervals" } ?? [value.number, value.unit].filter { !$0.isEmpty }.joined(separator: " ")
        return "\(PastDay.text(String(last.startedAt.prefix(10)))) · \(what)"
    }

    /// `6 of 6 on target` for the latest time, when it had one.
    public var onTarget: Trend? {
        guard let last = times.last, let hit = last.onTarget, let count = last.count else { return nil }
        return Trend("\(hit) of \(count) on target", better: hit == count)
    }
}

/// A kind's times as a chart draws them, faster above.
public struct CardioChart: Equatable, Sendable {
    public struct Point: Equatable, Sendable, Identifiable {
        public var id: Int
        public var date: Date
        public var value: Double
        /// From the slowest interval to the fastest.
        public var spread: ClosedRange<Double>?
        public var heartRate: Double?
    }

    /// The target over the times that shared it, from halfway to the time before it to halfway to the one after.
    public struct Band: Equatable, Sendable, Identifiable {
        public var id: Int
        public var dates: ClosedRange<Date>
        public var values: ClosedRange<Double>
    }

    public var points: [Point]
    public var bands: [Band]
    public var axis: ChartAxis
    /// Each interval of the only time there is.
    public var single: [Double]?
    /// Beats a minute, once two times have them.
    public var heartRate: ChartAxis?
    private let reading: CardioReading

    public func label(_ value: Double) -> String { reading.label(value) }

    public init?(_ kind: CardioKind, in unit: DistanceUnit) {
        let reading = kind.reading(unit), times = kind.times
        guard !times.isEmpty else { return nil }
        self.reading = reading
        points = times.enumerated().map { index, time in
            let spread = time.slowest.flatMap { slow in time.fastest.map { reading.drawn(slow)...reading.drawn($0) } }
            return Point(id: index, date: Timestamp.date(time.startedAt) ?? .distantPast, value: reading.drawn(time.value),
                         spread: spread, heartRate: time.heartRate)
        }
        let dates = points.map(\.date)
        let edges = [dates[0] - 172_800] + zip(dates, dates.dropFirst()).map { $0 + $1.timeIntervalSince($0) / 2 }
            + [dates[dates.count - 1] + 172_800]
        bands = []
        for (index, time) in times.enumerated() {
            guard let target = time.target else { continue }
            if index > 0, times[index - 1].target == target {
                bands[bands.count - 1].dates = bands[bands.count - 1].dates.lowerBound...edges[index + 1]
            } else {
                bands.append(Band(id: index, dates: edges[index]...edges[index + 1],
                                  values: reading.drawn(target.max)...reading.drawn(target.min)))
            }
        }
        single = times.count == 1 ? times[0].each.map { $0.map(reading.drawn) } : nil
        let ends = points.flatMap { [$0.spread?.lowerBound, $0.spread?.upperBound, $0.value].compactMap { $0 } }
        let targets = bands.flatMap { [$0.values.lowerBound, $0.values.upperBound] }
        axis = ChartAxis(ends + targets, steps: reading.steps)
        let beats = points.compactMap(\.heartRate)
        heartRate = beats.count > 1 ? ChartAxis(beats, steps: ChartAxis.weights) : nil
    }
}

/// A workout with cardio in it.
public struct CardioWorkout: Decodable, Equatable, Sendable, Identifiable {
    struct Intervals: Decodable, Equatable, Sendable {
        var count: Int
        var distance: Measure?
        /// Seconds.
        var duration: Double?

        var each: String { distance?.display ?? CardioFormat.clock(duration ?? 0) }
    }

    public var id: String
    public var sessionId: String?
    var startedAt: String
    var name: String?
    var activityId: String?
    var duration: Double?
    var distance: Double?
    var heartRate: Double?
    var intervals: Intervals?
    var pace: Double?
    /// The run you logged with no distance, to add one to.
    public var lacksDistance: String?

    enum CodingKeys: String, CodingKey {
        case id, name, duration, distance, intervals, pace
        case sessionId = "session_id"
        case startedAt = "started_at"
        case activityId = "activity_id"
        case heartRate = "heart_rate"
        case lacksDistance = "lacks_distance"
    }

    /// `Outdoor Run` for an activity, `Swimming` for a sport the library doesn't have.
    static func sport(_ id: String?, in book: Book) -> String {
        guard let id else { return "Cardio" }
        return book.activity(id)?.name ?? id.prefix(1).uppercased() + id.dropFirst()
    }

    public func title(in book: Book) -> String { Self.sport(name ?? activityId, in: book) }

    /// `Yesterday`.
    public var day: String { PastDay.text(String(startedAt.prefix(10))) }

    private var inMeters: Bool { activityId == "rower" || name == "swimming" }

    /// The unit to type its distance in, and the one that's stored.
    public func typedUnit(_ unit: DistanceUnit) -> (label: String, code: String) {
        inMeters ? ("m", "m") : (unit.label, unit.code)
    }

    /// What it came to: `6 × 800 m` or `4 × 4:00` over `50 min`, or `5.1 mi` over `8:52 / mi`.
    public func size(in unit: DistanceUnit) -> (main: String, more: String?) {
        let time = duration.map(CardioFormat.duration)
        if let intervals { return ("\(intervals.count) × \(intervals.each)", time) }
        guard let distance else { return (time ?? "Done", heartRate.map { "\(formatNumber($0)) bpm" }) }
        let far = inMeters ? "\(Int(capped: distance).formatted()) m" : unit.text(distance)
        let pace = pace.map { CardioReading(.pace, of: activityId ?? name, in: unit).text($0) }
        return (far, pace.map { "\($0.number) \($0.unit)" } ?? time)
    }
}

extension CardioFormat {
    /// `5 s`, or `1:05` from a minute on.
    static func span(_ seconds: Double) -> String { seconds < 60 ? "\(formatNumber(seconds)) s" : clock(seconds) }
}
