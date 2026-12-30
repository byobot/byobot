// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The marks down the right edge of a workout, one for each page: where each sits, and which one a tap means.
public struct Rail: Equatable, Sendable {
    /// The page's margin and the edge of its cards, short of the controls on them.
    public static let width: CGFloat = 32
    /// Kept clear above and below, for a page's title and its buttons.
    static let margin: CGFloat = 72
    /// The least Apple asks for between two things to tap, unless so many marks need the room.
    static let spacing: CGFloat = 44

    public let count: Int
    public let height: CGFloat

    /// `count` marks beside pages `height` tall.
    public init(count: Int, height: CGFloat) {
        (self.count, self.height) = (count, height)
    }

    /// How much of the height each mark has.
    public var step: CGFloat {
        count > 0 ? min(Self.spacing, max(0, height - 2 * Self.margin) / CGFloat(count)) : 0
    }

    /// The mark a tap `y` down the pages means: the closest one, or nil above or below them all.
    public func mark(at y: CGFloat) -> Int? {
        guard step > 0 else { return nil }
        let place = (y - (height - step * CGFloat(count)) / 2) / step
        guard place > -0.5, place < CGFloat(count) + 0.5 else { return nil }
        return min(max(Int(place), 0), count - 1)
    }
}
