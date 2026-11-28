// The turtle on the move, frame by frame from the mascot's pixel grid, stepping like a sprite.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// Loading: the turtle walks a track that fills pink behind it, rests happy at the end, then starts over.
struct Trail: View {
    var cell: CGFloat = 2
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { geo in
            TimelineView(.animation(minimumInterval: Mascot.walkStep, paused: reduceMotion)) { timeline in
                Canvas { context, _ in
                    let step = reduceMotion ? 0 : Int(timeline.date.timeIntervalSinceReferenceDate / Mascot.walkStep)
                    draw(context, columns: Int(geo.size.width / cell), step: step)
                }
            }
        }
        .frame(height: CGFloat(Mascot.walk[0].count + 2) * cell)
        .accessibilityHidden(true)
    }

    private func draw(_ context: GraphicsContext, columns: Int, step: Int) {
        let steps = max(1, (columns - Mascot.walk[0][0].count) / 2)
        let at = step % (steps + 7)
        let walking = at < steps
        let grid = walking ? Mascot.walk[at % Mascot.walk.count] : Mascot.grid(.happy)
        context.draw(grid, at: CGPoint(x: CGFloat(2 * min(at, steps)) * cell, y: 0), cell: cell)
        let track = CGRect(x: 0, y: CGFloat(grid.count) * cell, width: CGFloat(columns) * cell, height: 2 * cell)
        var filled = track
        filled.size.width = CGFloat(walking ? columns * at / steps : columns) * cell
        context.fill(Path(track), with: .color(Mascot.colors["g"]!))
        context.fill(Path(filled), with: .color(Mascot.colors["p"]!))
    }
}

/// A session in progress: the turtle squats under a barbell, rep after rep.
struct SquattingTurtle: View {
    var cell: CGFloat = 2
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private static let rep = Mascot.squat.reduce(0.0) { $0 + $1.hold }

    var body: some View {
        TimelineView(.animation(minimumInterval: 0.03, paused: reduceMotion)) { timeline in
            Cells(grid: reduceMotion ? Mascot.squat[0].grid : frame(at: timeline.date), cell: cell)
        }
    }

    private func frame(at date: Date) -> [String] {
        var t = date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: Self.rep)
        for frame in Mascot.squat {
            if t < frame.hold { return frame.grid }
            t -= frame.hold
        }
        return Mascot.squat[0].grid
    }
}

/// Waiting on the laptop with nothing to show yet: the trail above a line of text.
struct TrailNote: View {
    let text: String

    var body: some View {
        VStack(spacing: 12) {
            Trail()
            Text(text).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }
        .padding(.vertical, 8)
    }
}
