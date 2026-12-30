// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The marks down the right edge of a workout, one for each page: where each sits, and which one a tap means.
public struct Rail: Equatable, Sendable {
    /// A pill for an exercise, or a dot for the warmup or the last page.
    public enum Mark: Equatable, Sendable { case dot, pill }

    /// The page's margin and the edge of its cards, short of the controls on them.
    public static let width: CGFloat = 32
    /// Kept clear above and below, for a page's title and its buttons.
    static let margin: CGFloat = 72
    /// Room for each exercise pill when the rail fits without crowding.
    public static let pillStep: CGFloat = 34
    /// Room for a dot, tighter so its gap to the pill beside it matches the gap between pills.
    public static let dotStep: CGFloat = 20

    public let marks: [Mark]
    public let height: CGFloat

    /// `marks` beside pages `height` tall.
    public init(marks: [Mark], height: CGFloat) {
        (self.marks, self.height) = (marks, height)
    }

    /// How much the rail shrinks to fit between the margins, at most `1`.
    public var scale: CGFloat {
        let natural = marks.reduce(CGFloat(0)) { $0 + Self.naturalStep(for: $1) }
        guard natural > 0 else { return 0 }
        return min(1, max(0, height - 2 * Self.margin) / natural)
    }

    /// How much of the height a mark of `kind` takes.
    public func step(for kind: Mark) -> CGFloat {
        Self.naturalStep(for: kind) * scale
    }

    /// The mark a tap `y` down the pages means: the closest one, or nil above or below them all.
    public func mark(at y: CGFloat) -> Int? {
        let scale = self.scale
        guard !marks.isEmpty, scale > 0 else { return nil }
        let total = marks.reduce(CGFloat(0)) { $0 + Self.naturalStep(for: $1) * scale }
        let top = (height - total) / 2
        let cushion = Self.pillStep * scale / 2
        guard y > top - cushion, y < top + total + cushion else { return nil }
        var edge = top
        for (index, kind) in marks.enumerated() {
            edge += Self.naturalStep(for: kind) * scale
            if y < edge { return index }
        }
        return marks.count - 1
    }

    private static func naturalStep(for kind: Mark) -> CGFloat {
        kind == .dot ? dotStep : pillStep
    }
}
