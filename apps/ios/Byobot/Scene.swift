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

    /// Read off the main thread, for a long one.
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

/// A story across the width of the screen, from its first frame each time `playing` turns on. Its last frame stands
/// still under Reduce Motion.
struct SceneView: View {
    static let height: CGFloat = 74 * cell
    private static let cell: CGFloat = 3

    let name: String
    var playing = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var reel: Reel?
    @State private var start = Date()

    var body: some View {
        Color.clear
            .frame(height: Self.height)
            .overlay {
                if let reel {
                    TimelineView(FrameSchedule(holds: reel.holds, start: start, paused: reduceMotion || !playing)) { timeline in
                        Self.picture(reel.frames[frame(of: reel, at: timeline.date)])
                    }
                }
            }
            .clipped()
            .accessibilityHidden(true)
            .task(id: name) {
                reel = Reel(name)
                start = Date()
            }
            .onChange(of: playing) { start = Date() }
    }

    static func picture(_ frame: CGImage) -> some View {
        Image(decorative: frame, scale: 1).interpolation(.none).resizable()
            .frame(width: CGFloat(frame.width) * cell, height: CGFloat(frame.height) * cell)
    }

    private func frame(of reel: Reel, at date: Date) -> Int {
        if reduceMotion { return reel.frames.count - 1 }
        return playing ? FrameClock.index(at: date, since: start, holds: reel.holds) : 0
    }
}
