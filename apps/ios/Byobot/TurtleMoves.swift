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

/// The loading screen: the turtle walks across on a dashed ground, off the right edge and back in from the left.
struct Walk: View {
    var cell: CGFloat = 4
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { geo in
            TimelineView(.animation(minimumInterval: Mascot.walkStep, paused: reduceMotion)) { timeline in
                Canvas { context, _ in
                    let step = Int(timeline.date.timeIntervalSinceReferenceDate / Mascot.walkStep)
                    draw(context, columns: Int(geo.size.width / cell), step: step)
                }
            }
        }
        .frame(height: CGFloat(Mascot.walk[0].count + 1) * cell)
        .accessibilityHidden(true)
    }

    private func draw(_ context: GraphicsContext, columns: Int, step: Int) {
        let width = Mascot.walk[0][0].count, height = Mascot.walk[0].count
        for x in stride(from: 0, to: columns, by: 4) {
            let dash = CGRect(x: CGFloat(x) * cell, y: CGFloat(height) * cell, width: 2 * cell, height: cell)
            context.fill(Path(dash), with: .color(Mascot.colors["g"]!))
        }
        if reduceMotion {
            context.draw(Mascot.grid(.idle), at: CGPoint(x: CGFloat((columns - width) / 2) * cell, y: 0), cell: cell)
            return
        }
        let x = 2 * (step % ((columns + width) / 2 + 1)) - width
        context.draw(Mascot.walk[step % Mascot.walk.count], at: CGPoint(x: CGFloat(x) * cell, y: 0), cell: cell)
    }
}

/// The wake and the frame it draws share one index. A sample 0.0005 s early still counts as the new frame.
private enum FrameClock {
    static let tolerance = 0.0005

    static func index(at date: Date, holds: [Double]) -> Int {
        let cycle = holds.reduce(0, +)
        guard cycle > 0 else { return 0 }
        var t = date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: cycle) + tolerance
        if t >= cycle { return 0 }
        for (i, hold) in holds.enumerated() {
            if t < hold { return i }
            t -= hold
        }
        return 0
    }

    /// The end of the frame `index(at:)` is showing, so the next wake draws the following one.
    static func nextBoundary(after date: Date, holds: [Double]) -> Date {
        let cycle = holds.reduce(0, +)
        guard cycle > 0, !holds.isEmpty else { return date.addingTimeInterval(1) }
        let i = index(at: date, holds: holds)
        var end = holds.prefix(i + 1).reduce(0, +)
        let elapsed = date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: cycle)
        if end <= elapsed { end += cycle }
        return date.addingTimeInterval(max(end - elapsed, 0.001))
    }
}

/// Wakes when the current hold ends, then the next, and stays quiet while paused.
private struct FrameSchedule: TimelineSchedule {
    var holds: [Double]
    var paused = false

    func entries(from start: Date, mode: TimelineScheduleMode) -> FrameEntries {
        let cycle = holds.reduce(0, +)
        let quiet = paused || cycle <= 0 || mode == .lowFrequency
        switch mode {
        case .lowFrequency, .normal:
            return FrameEntries(holds: holds, cycle: cycle, date: start, quiet: quiet)
        @unknown default:
            return FrameEntries(holds: holds, cycle: cycle, date: start, quiet: true)
        }
    }
}

private struct FrameEntries: Sequence, IteratorProtocol {
    let holds: [Double]
    let cycle: Double
    var date: Date
    var quiet: Bool

    mutating func next() -> Date? {
        if quiet || cycle <= 0 || holds.isEmpty { return nil }
        date = FrameClock.nextBoundary(after: date, holds: holds)
        return date
    }
}

/// Frames that each hold for their own time, over and over; the first frame stands still under Reduce Motion.
struct Loop: View {
    let frames: [(grid: [String], hold: Double)]
    var cell: CGFloat = 2
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        TimelineView(FrameSchedule(holds: frames.map(\.hold), paused: reduceMotion)) { timeline in
            Cells(grid: reduceMotion ? frames[0].grid : frame(at: timeline.date), cell: cell)
        }
    }

    private func frame(at date: Date) -> [String] {
        frames[FrameClock.index(at: date, holds: frames.map(\.hold))].grid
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

/// An empty state: the turtle dozing above a line of text.
struct DozeNote: View {
    let text: String

    var body: some View {
        VStack(spacing: 12) {
            Loop(frames: Mascot.doze, cell: 3)
            Text(text).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 8)
    }
}

/// The first plan coming in from a newly paired laptop, on a screen of its own.
struct LoadingView: View {
    var body: some View {
        VStack(spacing: 16) {
            Walk()
            Text("Getting your plan from your laptop.").foregroundStyle(.secondary).multilineTextAlignment(.center)
        }
        .padding()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
