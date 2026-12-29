// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import ImageIO
import SwiftUI

/// A story drawn as a GIF, a pixel to a cell of the mascot's grid: its frames, and how long each holds.
struct Reel: @unchecked Sendable {
    let frames: [CGImage]
    let holds: [Double]

    /// The one that shows `seconds` in.
    func frame(at seconds: TimeInterval) -> CGImage {
        frames[FrameClock.index(at: FrameClock.epoch + seconds, holds: holds)]
    }

    /// Read off the main thread, so a page can move meanwhile.
    nonisolated static func read(_ name: String) async -> Reel? { Reel(name) }

    init?(_ name: String) {
        guard let url = Bundle.main.url(forResource: name, withExtension: "gif"),
              let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let read = (0..<CGImageSourceGetCount(source)).compactMap { i -> (CGImage, Double)? in
            guard let frame = CGImageSourceCreateImageAtIndex(source, i, nil),
                  let properties = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any],
                  let gif = properties[kCGImagePropertyGIFDictionary] as? [CFString: Any],
                  let hold = gif[kCGImagePropertyGIFUnclampedDelayTime] as? Double else { return nil }
            return (frame, hold)
        }
        guard !read.isEmpty else { return nil }
        frames = read.map(\.0)
        holds = read.map(\.1)
    }
}

/// A story on a card, from its first frame each time `playing` turns on. Its last frame stands still under Reduce
/// Motion.
struct SceneCard: View {
    let name: String
    var playing = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.displayScale) private var scale
    @State private var reel: Reel?
    @State private var start = Date()

    var body: some View {
        SceneLayout(scale: scale) {
            Color.clear.overlay {
                if let reel {
                    TimelineView(FrameSchedule(holds: reel.holds, start: start, paused: reduceMotion || !playing)) { timeline in
                        Image(decorative: reel.frames[frame(of: reel, at: timeline.date)], scale: 1)
                            .interpolation(.none).resizable()
                    }
                }
            }
        }
        .background(Style.surface)
        .clipShape(RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
        .outlined(Radius.card)
        .accessibilityHidden(true)
        .task(id: name) {
            reel = await Reel.read(name)
            start = Date()
        }
        .onChange(of: playing) { start = Date() }
    }

    private func frame(of reel: Reel, at date: Date) -> Int {
        if reduceMotion { return reel.frames.count - 1 }
        return playing ? FrameClock.index(at: date, since: start, holds: reel.holds) : 0
    }
}

/// A story filling the width it's given, centered, its sides cut off where they don't fit. The ground it draws in its
/// last row is left out, so what stands on it stands on the bottom edge.
private struct SceneLayout: Layout {
    let scale: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.replacingUnspecifiedDimensions().width
        return CGSize(width: width, height: SceneGrid.cell(filling: width, scale: scale) * Double(SceneGrid.rows - 1))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let cell = SceneGrid.cell(filling: bounds.width, scale: scale)
        let size = CGSize(width: cell * Double(SceneGrid.columns), height: cell * Double(SceneGrid.rows))
        let left = ((bounds.width - size.width) / 2 * scale).rounded() / scale
        for picture in subviews {
            picture.place(at: CGPoint(x: bounds.minX + left, y: bounds.minY), proposal: ProposedViewSize(size))
        }
    }
}
