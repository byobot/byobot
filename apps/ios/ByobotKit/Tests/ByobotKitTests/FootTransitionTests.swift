import XCTest
@testable import ByobotKit

final class FootTransitionTests: XCTestCase {
    func testProgressMovesOnlyAcrossTheLastTransition() {
        XCTAssertEqual(FootTransition.progress(offset: -80, stride: 600, count: 4), 0)
        XCTAssertEqual(FootTransition.progress(offset: 0, stride: 600, count: 4), 0)
        XCTAssertEqual(FootTransition.progress(offset: 600, stride: 600, count: 4), 0)
        XCTAssertEqual(FootTransition.progress(offset: 1200, stride: 600, count: 4), 0)
        XCTAssertEqual(FootTransition.progress(offset: 1500, stride: 600, count: 4), 0.5, accuracy: 0.001)
        XCTAssertEqual(FootTransition.progress(offset: 1800, stride: 600, count: 4), 1)
        XCTAssertEqual(FootTransition.progress(offset: 1950, stride: 600, count: 4), 1)
    }

    func testProgressHandlesShortAndEmptyPagers() {
        XCTAssertEqual(FootTransition.progress(offset: 0, stride: 600, count: 2), 0)
        XCTAssertEqual(FootTransition.progress(offset: 300, stride: 600, count: 2), 0.5, accuracy: 0.001)
        XCTAssertEqual(FootTransition.progress(offset: 600, stride: 600, count: 2), 1)
        XCTAssertEqual(FootTransition.progress(offset: 0, stride: 600, count: 1), 1)
        XCTAssertEqual(FootTransition.progress(offset: 0, stride: 600, count: 0), 0)
        XCTAssertEqual(FootTransition.progress(offset: 300, stride: 0, count: 4), 0)
    }

    func testPosesAtRestAndMidSwipe() {
        let start = FootTransition(progress: 0)
        XCTAssertEqual(start.next, .init(opacity: 1, offset: 0, scale: 1))
        XCTAssertEqual(start.finish.opacity, 0)
        XCTAssertGreaterThan(start.finish.offset, 0)
        XCTAssertLessThan(start.finish.scale, 1)

        let end = FootTransition(progress: 1)
        XCTAssertEqual(end.next.opacity, 0)
        XCTAssertLessThan(end.next.offset, 0)
        XCTAssertLessThan(end.next.scale, 1)
        XCTAssertEqual(end.finish, .init(opacity: 1, offset: 0, scale: 1))

        let mid = FootTransition(progress: 0.5)
        XCTAssertEqual(mid.next.opacity, 0)
        XCTAssertGreaterThan(mid.finish.opacity, 0)
        XCTAssertLessThan(mid.finish.opacity, 1)

        XCTAssertEqual(FootTransition(progress: 0.8).finish, .init(opacity: 1, offset: 0, scale: 1),
                       "Finish is settled before the tail of the scroll")
    }

    func testHandoffIsMonotonicWithoutABlankVoid() {
        var lastNext = 1.0
        var lastFinish = 0.0
        for step in 0...100 {
            let transition = FootTransition(progress: CGFloat(step) / 100)
            XCTAssertLessThanOrEqual(transition.next.opacity, lastNext + 0.0001)
            XCTAssertGreaterThanOrEqual(transition.finish.opacity, lastFinish - 0.0001)
            XCTAssertGreaterThan(transition.next.opacity + transition.finish.opacity, 0.2,
                                 "no blank void at \(step)% of the swipe")
            lastNext = transition.next.opacity
            lastFinish = transition.finish.opacity
        }
    }
}
