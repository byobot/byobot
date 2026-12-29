import XCTest
@testable import ByobotKit

final class PageStepTests: XCTestCase {
    func testRapidConsecutiveFlicksAdvanceEveryTime() {
        let first = PageStep.target(from: 0, start: 0, offset: 60, stride: 600, velocity: 0.8, count: 4)
        XCTAssertEqual(first, 1)
        let second = PageStep.target(from: first, start: 360, offset: 420, stride: 600, velocity: 0.8, count: 4)
        XCTAssertEqual(second, 2, "a second flick mid-flight moves to the next page instead of stalling on the first")
        let third = PageStep.target(from: second, start: 900, offset: 960, stride: 600, velocity: 0.8, count: 4)
        XCTAssertEqual(third, 3)
        let clamped = PageStep.target(from: third, start: 1800, offset: 1860, stride: 600, velocity: 0.8, count: 4)
        XCTAssertEqual(clamped, 3)
    }

    func testReversingMidDragOrMidFlightReturnsCleanly() {
        XCTAssertEqual(PageStep.target(from: 1, start: 360, offset: 300, stride: 600, velocity: -0.6, count: 4), 0,
                       "flicking down mid-flight cancels back to the page before")
        XCTAssertEqual(PageStep.target(from: 1, start: 600, offset: 900, stride: 600, velocity: -0.5, count: 4), 1,
                       "dragging up then flicking back down returns to the page you started on")
        XCTAssertEqual(PageStep.target(from: 1, start: 600, offset: 300, stride: 600, velocity: 0.5, count: 4), 1,
                       "dragging down then flicking back up returns to the page you started on")
    }

    func testSlowDragCommitsPastAQuarterAndClampsAtEnds() {
        XCTAssertEqual(PageStep.target(from: 0, start: 0, offset: 60, stride: 600, velocity: 0, count: 4), 0)
        XCTAssertEqual(PageStep.target(from: 0, start: 0, offset: 180, stride: 600, velocity: 0, count: 4), 1)
        XCTAssertEqual(PageStep.target(from: 0, start: 0, offset: 1000, stride: 600, velocity: 0, count: 4), 1,
                       "one drag moves at most one page")
        XCTAssertEqual(PageStep.target(from: 2, start: 1200, offset: 1020, stride: 600, velocity: 0, count: 4), 1)
        XCTAssertEqual(PageStep.target(from: 0, start: 0, offset: -80, stride: 600, velocity: 0, count: 4), 0)
        XCTAssertEqual(PageStep.target(from: 0, start: 0, offset: 100, stride: 0, velocity: 0.8, count: 4), 0)
        XCTAssertEqual(PageStep.target(from: 0, start: 0, offset: 100, stride: 600, velocity: 0.8, count: 1), 0)
    }
}
