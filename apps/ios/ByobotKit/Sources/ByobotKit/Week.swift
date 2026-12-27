// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

extension LocalDate {
    /// Monday to Sunday of the week holding `date`, as `YYYY-MM-DD`.
    public static func week(containing date: Date = Date(), calendar: Calendar = .contract) -> [String] {
        let sinceMonday = (calendar.component(.weekday, from: date) + 5) % 7
        return (0..<7).map { adding(days: $0 - sinceMonday, to: date, calendar: calendar) }
    }

    /// `Dec 14 – 20`, or `Dec 28 – Jan 3`.
    public static func range(_ first: String, _ last: String) -> String {
        guard let a = date(first), let b = date(last) else { return "" }
        let start = a.formatted(.dateTime.month(.abbreviated).day())
        let sameMonth = first.prefix(7) == last.prefix(7)
        return "\(start) – \(sameMonth ? b.formatted(.dateTime.day()) : b.formatted(.dateTime.month(.abbreviated).day()))"
    }

    public static func weekday(of date: Date = Date(), calendar: Calendar = .contract) -> Weekday {
        Weekday.allCases[(calendar.component(.weekday, from: date) + 5) % 7]
    }
}

extension Book {
    /// Your plan's sessions on any of `days`. The book holds a few weeks around today, not just this one.
    public func plannedSessions(on days: [String]) -> [PlannedSession] {
        let wanted = Set(days)
        return plannedSessions.filter { wanted.contains($0.day) && !isUnplanned($0) }
    }
}

/// How far along a week is: sessions finished and lifting sets logged, against the plan for those days.
public struct WeekProgress: Equatable, Sendable {
    public var sessionsPlanned: Int
    public var sessionsDone: Int
    public var setsPlanned: Int
    public var setsDone: Int

    public init(_ book: Book, days: [String]) {
        let planned = book.plannedSessions(on: days).filter(\.isOn)
        let finished = Set(book.finishedSessions.compactMap(\.plannedSessionId))
        sessionsPlanned = planned.count
        sessionsDone = planned.filter { finished.contains($0.id) }.count
        let sets = planned.map { book.workout($0).sets }
        setsPlanned = sets.reduce(0) { $0 + $1.total }
        setsDone = sets.reduce(0) { $0 + $1.done }
    }
}

extension Workout {
    /// Each exercise's sets in the order you'll do them, warmup sets only where it has no others: a drill, an exercise or
    /// a part of the cardio on its own, and the exercises of a superset together.
    public var groups: [[[Slot]]] {
        stations.flatMap { station -> [[[Slot]]] in
            switch station.kind {
            case .warmup: station.slots.sets.map { [$0] }
            case .exercise: [[station.slots.counted]]
            case .superset: [station.activities.map { item in station.slots.filter { $0.activityId == item.id }.counted }]
            case .cardio: (CardioPlan(station, in: self)?.parts ?? []).map { [$0.steps.map(\.slot)] }
            }
        }
    }
}

extension Sequence where Element == Slot {
    /// The working sets, or the warmup's when there are no others.
    public var counted: [Slot] {
        let working = filter { !$0.isWarmup }
        return working.isEmpty ? Array(self) : working
    }

    /// The reps of each set: `5`, `5–8` when every set has the range, or `10, 8, 6` when they differ. Nil without any.
    public var reps: String? {
        let all = each { $0["reps"] }
        return Set(all).count > 1 ? all.joined(separator: ", ") : all.first
    }

    /// `4 × 6`, `2 × 60 s`, `1 × 5, 3 × 8`, `10, 8, 6` or `1 set`: how many sets, and the reps or time in each.
    public var amount: String {
        let all = each { $0["reps"] ?? $0["duration"] ?? $0["distance"] }
        guard !all.isEmpty else { return "\(sets.count) set\(sets.count == 1 ? "" : "s")" }
        let runs = all.reduce(into: [(target: String, count: Int)]()) { out, target in
            if out.last?.target == target { out[out.count - 1].count += 1 } else { out.append((target, 1)) }
        }
        return runs.count > 1 && runs.count == all.count ? all.joined(separator: ", ")
            : runs.map { "\($0.count) × \($0.target)" }.joined(separator: ", ")
    }

    /// The planned load, `100 kg`, or `60–80 kg` when the sets' differ. Nil without one.
    public var load: String? {
        let loads = compactMap { $0.effort.metrics?["load"] }
        let ranges = loads.compactMap(\.range)
        guard Set(loads.map(\.display)).count > 1, Set(loads.map(\.unit)).count == 1,
              let low = ranges.map(\.lowerBound).min(), let high = ranges.map(\.upperBound).max() else {
            return loads.first?.display
        }
        return Measure(min: low, max: high, unit: loads[0].unit).display
    }

    /// The load goes up from last time.
    public func raised(_ weights: [String: NextWeight]) -> Bool {
        contains { weights[$0.effort.id]?.raised == true }
    }

    /// `Dec 28 · 185 lb × 8, 8, 7`: the last time, as its weight was worked out from. Nil before a first time.
    public func lastTime(_ weights: [String: NextWeight]) -> String? {
        lazy.compactMap { weights[$0.effort.id]?.last }.first { !$0.sets.isEmpty }?.line
    }

    /// `target` of each set in order.
    private func each(_ target: (Metrics) -> Measure?) -> [String] {
        sets.compactMap { target($0[0].effort.metrics ?? [:])?.display }
    }
}
