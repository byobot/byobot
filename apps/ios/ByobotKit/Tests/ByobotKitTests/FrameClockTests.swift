import Foundation
import XCTest
@testable import ByobotKit

/// FrameClock over the mascot's own holds in brand/mascot.json.
final class FrameClockTests: XCTestCase {
    private struct Mascot: Decodable {
        struct Frame: Decodable { let hold: Double }
        struct Frames: Decodable { let frames: [Frame] }
        struct Doze: Decodable { let frames: Int; let hold: Double }
        let squat: Frames
        let doze: Doze
    }

    private func sequences() throws -> [[Double]] {
        let data = try Data(contentsOf: Fixtures.root.appendingPathComponent("brand/mascot.json"))
        let m = try JSONDecoder().decode(Mascot.self, from: data)
        return [m.squat.frames.map(\.hold), Array(repeating: m.doze.hold, count: m.doze.frames)]
    }

    private func at(_ seconds: Double) -> Date { Date(timeIntervalSinceReferenceDate: seconds) }

    func testIndexAtEachBoundaryIsTheNewFrame() throws {
        for holds in try sequences() {
            let cycle = holds.reduce(0, +)
            // From the reference date, and from the cycle that holds a time near now.
            for origin in [0.0, 8.17e8] {
                let base = origin - origin.truncatingRemainder(dividingBy: cycle)
                var covered = 0.0
                for (i, hold) in holds.enumerated() {
                    covered += hold
                    let new = (i + 1) % holds.count
                    XCTAssertEqual(FrameClock.index(at: at(base + covered), holds: holds), new)
                    XCTAssertEqual(FrameClock.index(at: at(base + covered - 0.0004), holds: holds), new)
                    XCTAssertEqual(FrameClock.index(at: at(base + covered - 0.01), holds: holds), i)
                }
            }
        }
    }

    func testAStoryBeginsAtItsStart() throws {
        for holds in try sequences() {
            let start = at(8.17e8 + 0.123)
            XCTAssertEqual(FrameClock.index(at: start, since: start, holds: holds), 0)
            let wake = FrameClock.nextBoundary(after: start, since: start, holds: holds)
            XCTAssertEqual(wake.timeIntervalSince(start), holds[0], accuracy: 0.001)
            XCTAssertEqual(FrameClock.index(at: wake, since: start, holds: holds), 1)
        }
    }

    func testWakeDrawsTheFollowingFrame() throws {
        for holds in try sequences() {
            var t = at(0)
            for _ in 0..<40 {
                let shown = FrameClock.index(at: t, holds: holds)
                let wake = FrameClock.nextBoundary(after: t, holds: holds)
                XCTAssertGreaterThan(wake, t)
                XCTAssertEqual(FrameClock.index(at: wake, holds: holds), (shown + 1) % holds.count)
                t = wake
            }
        }
    }

    func testASceneFillsItsCardWithWholePixels() {
        for (width, scale) in [(335.0, 3.0), (353, 3), (362, 3), (380, 3), (400, 3), (374, 2), (335, 2)] {
            let cell = SceneGrid.cell(filling: width, scale: scale)
            XCTAssertEqual(cell * scale, (cell * scale).rounded(), accuracy: 1e-9)
            XCTAssertGreaterThanOrEqual(cell * Double(SceneGrid.columns), width)
            XCTAssertGreaterThan(width / cell, 124, "the turtle and what it lifts stay in view")
        }
    }
}
