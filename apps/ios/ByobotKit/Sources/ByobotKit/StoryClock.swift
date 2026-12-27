// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The first screen's story: a day that goes round, until an invite is accepted. It then runs on, twice as fast, to the
/// next moment the turtle stands on the ground, and gives way there to the turtle leaving.
public struct StoryClock: Sendable {
    /// How long the day takes.
    public let day: TimeInterval
    /// When the turtle stands on the ground with its hands free, in order.
    public let free: [ClosedRange<TimeInterval>]
    /// How long the turtle takes to leave.
    public let leaving: TimeInterval

    public struct Moment: Equatable, Sendable {
        /// Into the day.
        public var day: TimeInterval
        /// Into the leaving, once that began.
        public var leaving: TimeInterval?

        public init(day: TimeInterval, leaving: TimeInterval? = nil) {
            self.day = day
            self.leaving = leaving
        }
    }

    public init(day: TimeInterval, free: [ClosedRange<TimeInterval>], leaving: TimeInterval) {
        self.day = day
        self.free = free
        self.leaving = leaving
    }

    public func moment(at now: Date, since start: Date, accepted: Date? = nil) -> Moment {
        guard let accepted, now >= accepted else { return Moment(day: into(now, start)) }
        let from = into(accepted, start), stop = self.stop(after: from), since = now.timeIntervalSince(accepted)
        let run = (stop - from) / 2
        if since < run { return Moment(day: (from + since * 2).truncatingRemainder(dividingBy: day)) }
        return Moment(day: stop.truncatingRemainder(dividingBy: day), leaving: min(since - run, leaving))
    }

    /// When the turtle has left.
    public func left(since start: Date, accepted: Date) -> Date {
        let from = into(accepted, start)
        return accepted.addingTimeInterval((stop(after: from) - from) / 2 + leaving)
    }

    private func into(_ now: Date, _ start: Date) -> TimeInterval {
        max(0, now.timeIntervalSince(start)).truncatingRemainder(dividingBy: day)
    }

    /// The first free moment from `time` on, which may be in the next day.
    private func stop(after time: TimeInterval) -> TimeInterval {
        for moment in free {
            if moment.contains(time) { return time }
            if moment.lowerBound > time { return moment.lowerBound }
        }
        return day + (free.first?.lowerBound ?? 0)
    }
}
