// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// Cards in a row, `step` apart, that a swipe moves by one.
public enum CardStep {
    /// Where a swipe rests that began at `from` and would carry on to `toward`: the next card past a quarter of the way.
    /// The last card rests at the row's `end`.
    public static func rest(from: CGFloat, toward: CGFloat, step: CGFloat, end: CGFloat) -> CGFloat {
        let card = (from / step).rounded(), moved = toward / step - card
        let next = card + (moved > 0.25 ? 1 : moved < -0.25 ? -1 : 0)
        return min(max(0, next * step), max(0, end))
    }
}
