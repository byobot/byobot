// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

extension LocalDate {
    /// Monday to Sunday of the week holding `date`, as `YYYY-MM-DD`.
    public static func week(containing date: Date = Date(), calendar: Calendar = .contract) -> [String] {
        let sinceMonday = (calendar.component(.weekday, from: date) + 5) % 7
        return (0..<7).map { adding(days: $0 - sinceMonday, to: date, calendar: calendar) }
    }
}

extension Book {
    /// Planned sessions on any of `days`. The book holds a few weeks around today, not just this one.
    public func plannedSessions(on days: [String]) -> [PlannedSession] {
        let wanted = Set(days)
        return plannedSessions.filter { wanted.contains($0.day) }
    }
}

/// How far along a week is: sessions finished and sets logged, against the plan for those days.
public struct WeekProgress: Equatable, Sendable {
    public var sessionsPlanned: Int
    public var sessionsDone: Int
    public var setsPlanned: Int
    public var setsDone: Int

    public init(_ book: Book, days: [String]) {
        let planned = book.plannedSessions(on: days)
        let finished = Set(book.finishedSessions.compactMap(\.plannedSessionId))
        sessionsPlanned = planned.count
        sessionsDone = planned.filter { finished.contains($0.id) }.count
        setsPlanned = planned.reduce(0) { $0 + $1.plannedCount }
        setsDone = planned.reduce(0) { sum, session in
            sum + min(session.plannedCount, book.logged(for: session).values.reduce(0) { $0 + $1.count })
        }
    }
}

extension Workout {
    /// Exercises in the order you'll do them, in runs that share a block. A run of two or more is a superset.
    public var groups: [[Exercise]] {
        var out: [[Exercise]] = []
        for exercise in exercises {
            if exercise.block.efforts.count > 1, let last = out.last?.last, last.block.id == exercise.block.id {
                out[out.count - 1].append(exercise)
            } else {
                out.append([exercise])
            }
        }
        return out
    }
}

extension Exercise {
    /// `4 × 6`, `2 × 60 s` or `1 set`: how many sets, and the reps or time in each.
    public var sets: String {
        let metrics = effort.metrics ?? [:]
        guard let each = metrics["reps"] ?? metrics["duration"] ?? metrics["distance"] else {
            return "\(total) set\(total == 1 ? "" : "s")"
        }
        return "\(total) × \(each.display)"
    }

    /// The planned load, such as `100 kg`, or nil.
    public var load: String? { effort.metrics?["load"]?.display }
}
