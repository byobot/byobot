// Which frame of a looping animation shows at a moment.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The wake and the frame it draws share one index. A sample 0.0005 s early still counts as the new frame. The first
/// frame shows at `start`, or at some moment they all share.
public enum FrameClock {
    public static let tolerance = 0.0005
    public static let epoch = Date(timeIntervalSinceReferenceDate: 0)

    public static func index(at date: Date, since start: Date = epoch, holds: [Double]) -> Int {
        let cycle = holds.reduce(0, +)
        guard cycle > 0 else { return 0 }
        var t = date.timeIntervalSince(start).truncatingRemainder(dividingBy: cycle) + tolerance
        if t >= cycle { return 0 }
        for (i, hold) in holds.enumerated() {
            if t < hold { return i }
            t -= hold
        }
        return 0
    }

    /// The end of the frame `index(at:)` is showing, so the next wake draws the following one.
    public static func nextBoundary(after date: Date, since start: Date = epoch, holds: [Double]) -> Date {
        let cycle = holds.reduce(0, +)
        guard cycle > 0, !holds.isEmpty else { return date.addingTimeInterval(1) }
        let i = index(at: date, since: start, holds: holds)
        var end = holds.prefix(i + 1).reduce(0, +)
        let elapsed = date.timeIntervalSince(start).truncatingRemainder(dividingBy: cycle)
        if end <= elapsed { end += cycle }
        return date.addingTimeInterval(max(end - elapsed, 0.001))
    }
}
