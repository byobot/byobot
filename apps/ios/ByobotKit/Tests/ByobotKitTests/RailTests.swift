import XCTest
@testable import ByobotKit

final class RailTests: XCTestCase {
    func testATapMeansTheClosestMark() {
        let rail = Rail(marks: [.dot, .pill, .pill, .pill, .dot], height: 600)
        XCTAssertEqual(rail.scale, 1)
        XCTAssertEqual(rail.step(for: .pill), 34)
        XCTAssertEqual(rail.step(for: .dot), 20)
        XCTAssertEqual([239, 266, 300, 334, 361].map { rail.mark(at: CGFloat($0)) }, [0, 1, 2, 3, 4], "the middle of each")
        XCTAssertEqual([rail.mark(at: 248), rail.mark(at: 250)], [0, 1], "either side of the line between a dot and a pill")
        XCTAssertEqual([rail.mark(at: 282), rail.mark(at: 284)], [1, 2], "either side of the line between two pills")
        XCTAssertEqual([rail.mark(at: 214), rail.mark(at: 386)], [0, 4], "just past the ends")
        XCTAssertNil(rail.mark(at: 210))
        XCTAssertNil(rail.mark(at: 390))
    }

    func testManyMarksShareTheRoomOfASmallPhone() {
        let marks: [Rail.Mark] = [.dot] + Array(repeating: .pill, count: 14) + [.dot]
        let rail = Rail(marks: marks, height: 520)
        let total = 2 * rail.step(for: .dot) + 14 * rail.step(for: .pill)
        XCTAssertEqual(total, 520 - 2 * Rail.margin, accuracy: 0.01, "clear of the title and the buttons")
        XCTAssertGreaterThan(rail.step(for: .pill), 22)
        XCTAssertLessThan(rail.step(for: .dot), rail.step(for: .pill))
        XCTAssertEqual(rail.mark(at: Rail.margin + 1), 0)
        XCTAssertEqual(rail.mark(at: 520 - Rail.margin - 1), 15)
    }

    func testNoMarksTakeNoTaps() {
        XCTAssertNil(Rail(marks: [], height: 600).mark(at: 300))
        XCTAssertNil(Rail(marks: [.dot, .pill, .dot], height: 0).mark(at: 0))
    }
}
