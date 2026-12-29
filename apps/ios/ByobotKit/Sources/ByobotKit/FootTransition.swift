// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// How the bottom of a workout gives way from the next page's name to Finish as the last page comes in.
public struct FootTransition: Equatable, Sendable {
    /// How one of the two looks at a point in the move: fully itself at `opacity == 1`, gone at `0`.
    public struct Pose: Equatable, Sendable {
        public let opacity: Double
        public let offset: CGFloat
        public let scale: CGFloat

        public init(opacity: Double, offset: CGFloat, scale: CGFloat) {
            (self.opacity, self.offset, self.scale) = (opacity, offset, scale)
        }
    }

    /// `0` on any exercise page, `1` once the last page fills the screen.
    public let progress: CGFloat

    public init(progress: CGFloat) {
        self.progress = min(max(progress, 0), 1)
    }

    /// Where the move stands while `count` pages, `stride` tall, are scrolled to `offset`.
    public static func progress(offset: CGFloat, stride: CGFloat, count: Int) -> CGFloat {
        guard count > 1 else { return count == 1 ? 1 : 0 }
        guard stride > 0 else { return 0 }
        return min(max(offset / stride - CGFloat(count - 2), 0), 1)
    }

    /// The next page's name, lifting out of the way in the first part of the move.
    public var next: Pose {
        let t = Self.ease(progress / 0.38)
        return Pose(opacity: 1 - t, offset: -12 * CGFloat(t), scale: 1 - 0.06 * CGFloat(t))
    }

    /// The Finish bar, rising into place before the page finishes settling.
    public var finish: Pose {
        let t = Self.ease((progress - 0.12) / 0.68)
        return Pose(opacity: t, offset: 16 * CGFloat(1 - t), scale: 0.96 + 0.04 * CGFloat(t))
    }

    /// Smoothly clamped `0...1` with zero velocity at both ends.
    private static func ease(_ raw: CGFloat) -> Double {
        let t = Double(min(max(raw, 0), 1))
        return t * t * (3 - 2 * t)
    }
}
