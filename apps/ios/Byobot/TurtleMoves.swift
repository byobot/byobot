// The turtle on the move, frame by frame from the mascot's pixel grid, stepping like a sprite.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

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

/// Wakes when the current hold ends, then the next, and stays quiet while paused.
struct FrameSchedule: TimelineSchedule {
    var holds: [Double]
    var start = FrameClock.epoch
    var paused = false

    func entries(from now: Date, mode: TimelineScheduleMode) -> FrameEntries {
        let cycle = holds.reduce(0, +)
        let quiet = paused || cycle <= 0 || mode == .lowFrequency
        switch mode {
        case .lowFrequency, .normal:
            return FrameEntries(holds: holds, cycle: cycle, start: start, date: now, quiet: quiet)
        @unknown default:
            return FrameEntries(holds: holds, cycle: cycle, start: start, date: now, quiet: true)
        }
    }
}

struct FrameEntries: Sequence, IteratorProtocol {
    let holds: [Double]
    let cycle: Double
    let start: Date
    var date: Date
    var quiet: Bool

    mutating func next() -> Date? {
        if quiet || cycle <= 0 || holds.isEmpty { return nil }
        date = FrameClock.nextBoundary(after: date, since: start, holds: holds)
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

/// An empty state: the turtle dozing above a line of text.
struct DozeNote: View {
    let text: String
    var identifier: AccessibilityId

    var body: some View {
        VStack(spacing: 12) {
            Loop(frames: Mascot.doze, cell: 3)
            Text(text).foregroundStyle(.secondary).multilineTextAlignment(.center).identifier(identifier)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 8)
    }
}

/// The store opening, which can take a moment after an update.
struct LoadingView: View {
    var body: some View {
        VStack(spacing: 16) {
            Walk()
            Text("Opening your logbook.").foregroundStyle(.secondary).multilineTextAlignment(.center)
                .identifier(.loadingLabel)
        }
        .padding()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
