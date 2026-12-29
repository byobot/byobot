// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// Which page of a workout a vertical swipe lands on: one page per flick, even when you flick again before the last one
/// finishes settling.
public enum PageStep {
    /// Target page index when a drag starting at `start` (headed for `base`) lifts at `offset` with `velocity` (pt/ms).
    public static func target(from base: Int, start: CGFloat, offset: CGFloat, stride: CGFloat,
                              velocity: CGFloat, count: Int) -> Int {
        guard count > 1, stride > 0 else { return 0 }
        let last = count - 1
        let anchor = min(max(base, 0), last)
        let page = offset / stride
        let began = start / stride
        let next: Int
        if velocity > 0.2 {
            next = page < began - 0.1 ? anchor : anchor + 1
        } else if velocity < -0.2 {
            next = page > began + 0.1 ? anchor : anchor - 1
        } else {
            let moved = page - CGFloat(anchor)
            if moved > 0.25 {
                next = anchor + 1
            } else if moved < -0.25 {
                next = anchor - 1
            } else {
                next = Int(page.rounded())
            }
        }
        return min(max(next, 0), last)
    }
}
