// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The first screen's story, a day of training that starts again each night. Its ground is the bottom edge.
struct DayStory: View {
    static let clock = StoryClock(day: 720 * frame, free: standing, leaving: 47.5 * frame)
    private static let frame: TimeInterval = 0.03
    private static let standing: [ClosedRange<TimeInterval>] = [
        0...95 * frame, 112 * frame...132 * frame, 292 * frame...342 * frame, 465 * frame...530 * frame,
        607 * frame...719 * frame,
    ]
    /// The turtle stretches at sunrise: the picture that stands still under Reduce Motion.
    private static let sunrise = 56 * frame
    private static let cell: CGFloat = 6

    let start: Date
    /// When an invite was accepted, which the turtle leaves with.
    let accepted: Date?
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var world: Reel?
    @State private var turtle: Reel?
    @State private var leaves: Reel?

    var body: some View {
        Color.clear
            .overlay(alignment: .bottom) {
                if let world, let turtle, let leaves {
                    TimelineView(.animation(minimumInterval: Self.frame, paused: reduceMotion)) { timeline in
                        let now = moment(at: timeline.date)
                        ZStack(alignment: .bottom) {
                            Self.picture(world.frame(at: now.day))
                            Self.picture(now.leaving.map { leaves.frame(at: $0) } ?? turtle.frame(at: now.day))
                        }
                    }
                }
            }
            .clipped()
            .accessibilityHidden(true)
            .task(id: scheme) {
                async let world = Reel.read("day_world_\(scheme.reels)")
                async let turtle = Reel.read("day_turtle_\(scheme.reels)")
                async let leaves = Reel.read("day_accept_\(scheme.reels)")
                (self.world, self.turtle, self.leaves) = await (world, turtle, leaves)
            }
    }

    private func moment(at date: Date) -> StoryClock.Moment {
        reduceMotion ? StoryClock.Moment(day: Self.sunrise) : Self.clock.moment(at: date, since: start, accepted: accepted)
    }

    private static func picture(_ frame: CGImage) -> some View {
        Image(decorative: frame, scale: 1).interpolation(.none).resizable()
            .frame(width: CGFloat(frame.width) * cell, height: CGFloat(frame.height) * cell)
    }
}

extension ColorScheme {
    /// What the reels drawn for it end in.
    var reels: String { self == .dark ? "dark" : "light" }
}
