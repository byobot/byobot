// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public struct StrengthProgress: Decodable, Equatable, Sendable {
    public struct Workout: Decodable, Equatable, Sendable, Identifiable {
        public var id: String
        public var name: String?
        public var startedAt: String
        public var endedAt: String?
        public var sets: Int

        enum CodingKeys: String, CodingKey {
            case name, sets
            case id = "session_id"
            case startedAt = "started_at"
            case endedAt = "ended_at"
        }

        public var duration: TimeInterval? {
            guard let end = endedAt.flatMap(Timestamp.date), let start = Timestamp.date(startedAt) else { return nil }
            return end.timeIntervalSince(start)
        }
    }

    public var setsPerWeek: [String: Double]
    /// What you do most first, then what you've left, the last left first.
    public var exercises: [LiftProgress]
    /// Newest first.
    public var workouts: [Workout]

    enum CodingKeys: String, CodingKey {
        case exercises, workouts
        case setsPerWeek = "sets_per_week"
    }
}

/// One exercise over a lookback: its best set now, against then.
public struct LiftProgress: Decodable, Equatable, Sendable, Identifiable {
    struct Change: Decodable, Equatable, Sendable {
        var code: String
        var by: Double
        var unit: String?
        var better: Bool?
    }

    public var id: String
    var locationId: String?
    var lastOn: String
    public var current: Bool
    var firstTime: Bool
    var best: Metrics
    var change: Change?

    enum CodingKeys: String, CodingKey {
        case current, best, change
        case id = "activity_id"
        case locationId = "location_id"
        case lastOn = "last_on"
        case firstTime = "first_time"
    }

    /// `230 lb × 5`, in its number and what follows it.
    public var text: SetText { SetText(best) }

    public var trend: Trend? {
        guard let change else { return .none(new: firstTime, current: current, last: lastOn) }
        guard change.by != 0 else { return Trend("Same") }
        let better = change.better == true, up = change.by > 0
        let amount = Measure.exact(abs(change.by), unit: change.unit)
        switch change.code {
        case "reps": return Trend("\(amount.display) \(abs(change.by) == 1 ? "rep" : "reps") \(up ? "up" : "down")", better: better)
        case "assistance": return Trend("\(amount.display) \(up ? "more" : "less") help", better: better)
        case "duration": return Trend("\(CardioFormat.span(amount.own("duration"))) \(up ? "longer" : "shorter")", better: better)
        default: return Trend("\(amount.display) \(up ? "up" : "down")", better: better)
        }
    }
}

/// A set in two parts, such as `230` and `lb × 5`.
public struct SetText: Equatable, Sendable {
    public var number: String
    public var rest: String
    public var line: String { rest.isEmpty ? number : "\(number) \(rest)" }

    init(_ set: Metrics) {
        let reps = set["reps"]?.value?.number
        let count = reps.map(formatNumber)
            ?? set["duration"].flatMap { $0.value?.number == nil ? nil : CardioFormat.clock($0.own("duration")) }
            ?? set["distance"]?.display
        guard let lead = SetText.leading(set), let measure = set[lead], let value = measure.value?.number else {
            (number, rest) = (count ?? "–", "")
            return
        }
        switch lead {
        case "load", "assistance":
            number = formatNumber(value)
            let unit = (measure.unit.map(UnitLabel.text) ?? "") + (lead == "assistance" ? " help" : "")
            rest = count.map { "\(unit) × \($0)" } ?? unit
        case "duration": (number, rest) = (count ?? "–", "")
        default: (number, rest) = (formatNumber(value), lead == "reps" ? (value == 1 ? "rep" : "reps") : measure.unit.map(UnitLabel.text) ?? "")
        }
    }

    /// What makes one set better than another, by the first of these it has.
    static func leading(_ set: Metrics) -> String? {
        ["load", "assistance", "reps", "duration", "distance"].first { (set[$0]?.value?.number ?? 0) > 0 }
    }
}

/// One exercise's own page: where it stands, and each workout with it over the lookback.
public struct LiftHistory: Decodable, Equatable, Sendable {
    public struct Time: Decodable, Equatable, Sendable {
        public var on: String
        public var locationId: String?
        public var sets: Int
        var best: Metrics
        public var text: SetText { SetText(best) }

        enum CodingKeys: String, CodingKey {
            case on, sets, best
            case locationId = "location_id"
        }
    }

    public var exercise: LiftProgress?
    /// In the order done.
    public var times: [Time]

    /// The best set of each workout, at one gym for a weight, with the best of the days around each. Help is below
    /// zero, so less of it is higher.
    public struct Chart: Equatable, Sendable {
        public struct Point: Equatable, Sendable, Identifiable {
            public var id: Int
            public var date: Date
            public var value: Double
            public var best: Double
        }

        public var points: [Point]
        public var axis: ChartAxis
        /// The best set now.
        public var top: Point
        var code: String

        /// `230`, or `1:30` for a time.
        public func label(_ value: Double) -> String {
            code == "duration" ? CardioFormat.clock(abs(value)) : formatNumber(abs(value))
        }
    }

    public var chart: Chart? {
        guard let exercise, let code = SetText.leading(exercise.best) else { return nil }
        let weight = code == "load" || code == "assistance"
        let factor = Measure.exact(1, unit: exercise.best[code]?.unit).own(code)
        let sign = code == "assistance" ? -1.0 : 1
        let read = times.compactMap { time -> (Date, Double)? in
            guard !weight || time.locationId == exercise.locationId, let measure = time.best[code],
                  (measure.value?.number ?? 0) > 0, let date = LocalDate.date(time.on) else { return nil }
            return (date, sign * (code == "duration" ? measure.own(code) : measure.own(code) / factor))
        }
        let points = read.enumerated().map { index, time in
            let near = read.filter { abs($0.0.timeIntervalSince(time.0)) <= 10.5 * 86_400 }
            return Chart.Point(id: index, date: time.0, value: time.1, best: near.map(\.1).max() ?? time.1)
        }
        let best = sign * (code == "duration" ? exercise.best[code]?.own(code) ?? 0 : exercise.best[code]?.value?.number ?? 0)
        guard let last = points.last else { return nil }
        let steps = code == "duration" ? ChartAxis.seconds : ChartAxis.weights
        return Chart(points: points, axis: ChartAxis(points.map(\.value), steps: steps),
                     top: points.last { abs($0.value - best) < 1e-6 } ?? last, code: code)
    }
}

extension Measure {
    /// Its value in `code`'s own unit.
    func own(_ code: String) -> Double { bounds(code)?.lowerBound ?? 0 }
}
