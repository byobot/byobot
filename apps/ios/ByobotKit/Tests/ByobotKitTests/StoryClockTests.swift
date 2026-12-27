import Foundation
import XCTest
@testable import ByobotKit

final class StoryClockTests: XCTestCase {
    private let clock = StoryClock(day: 10, free: [0...2, 5...6], leaving: 1.5)
    private let start = Date(timeIntervalSinceReferenceDate: 1_000)

    private func moment(_ now: TimeInterval, accepted: TimeInterval? = nil) -> StoryClock.Moment {
        clock.moment(at: start + now, since: start, accepted: accepted.map { start + $0 })
    }

    func testTheDayGoesRoundUntilAnInviteIsAccepted() {
        XCTAssertEqual(moment(3).day, 3)
        XCTAssertEqual(moment(13).day, 3)
        XCTAssertNil(moment(13).leaving)
    }

    func testStandingOnTheGroundTheTurtleLeavesAtOnce() {
        XCTAssertEqual(moment(1, accepted: 1), .init(day: 1, leaving: 0))
        XCTAssertEqual(moment(2, accepted: 1), .init(day: 1, leaving: 1))
        XCTAssertEqual(moment(9, accepted: 1), .init(day: 1, leaving: 1.5), "and stays gone")
        XCTAssertEqual(clock.left(since: start, accepted: start + 1), start + 2.5)
    }

    func testWithItsHandsFullItFinishesTwiceAsFastFirst() {
        XCTAssertEqual(moment(3.5, accepted: 3), .init(day: 4))
        XCTAssertEqual(moment(4, accepted: 3), .init(day: 5, leaving: 0))
        XCTAssertEqual(clock.left(since: start, accepted: start + 3), start + 5.5)
    }

    func testLateInTheDayItGoesOnIntoTheNext() {
        XCTAssertEqual(moment(8.5, accepted: 8), .init(day: 9))
        XCTAssertEqual(moment(9, accepted: 8), .init(day: 0, leaving: 0))
    }
}
