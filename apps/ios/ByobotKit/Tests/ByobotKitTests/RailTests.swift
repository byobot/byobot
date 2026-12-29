import XCTest
@testable import ByobotKit

final class RailTests: XCTestCase {
    func testATapMeansTheClosestMark() {
        let rail = Rail(count: 5, height: 600)
        XCTAssertEqual(rail.step, 44)
        XCTAssertEqual((0..<5).map { rail.mark(at: 190 + 22 + CGFloat($0) * 44) }, [0, 1, 2, 3, 4], "the middle of each")
        XCTAssertEqual([rail.mark(at: 233), rail.mark(at: 235)], [0, 1], "either side of the line between two")
        XCTAssertEqual([rail.mark(at: 170), rail.mark(at: 430)], [0, 4], "just past the ends")
        XCTAssertNil(rail.mark(at: 165))
        XCTAssertNil(rail.mark(at: 435))
    }

    func testManyMarksShareTheRoomOfASmallPhone() {
        let rail = Rail(count: 16, height: 520)
        XCTAssertEqual(rail.step * 16, 520 - 2 * Rail.margin, accuracy: 0.01, "clear of the title and the buttons")
        XCTAssertGreaterThan(rail.step, 22)
        XCTAssertEqual(rail.mark(at: Rail.margin + 1), 0)
        XCTAssertEqual(rail.mark(at: 520 - Rail.margin - 1), 15)
    }

    func testNoMarksTakeNoTaps() {
        XCTAssertNil(Rail(count: 0, height: 600).mark(at: 300))
        XCTAssertNil(Rail(count: 3, height: 0).mark(at: 0))
    }
}
