// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest
@testable import ByobotKit

final class TrailLayoutTests: XCTestCase {
    func testTheDynamicIslandPhoneKeepsASixPointCell() {
        let cell = TrailLayout.cell(width: 440, height: 956, topInset: 59)
        XCTAssertEqual(cell, 6)
        XCTAssertEqual(TrailLayout.skip(width: 440, cell: cell), 8)
        XCTAssertEqual(TrailLayout.sky(cell: cell, topInset: 59, height: 956), 66)
        XCTAssertEqual(TrailLayout.band(width: 440, height: 956, topInset: 59), 306)
        XCTAssertGreaterThanOrEqual(TrailLayout.visible(width: 440, cell: cell), 440)
    }

    func testTheShortestPhoneKeepsACellThatCoversItsWidth() {
        let cell = TrailLayout.cell(width: 375, height: 667, topInset: 20)
        XCTAssertEqual(cell, 4)
        XCTAssertEqual(TrailLayout.skip(width: 375, cell: cell), 8)
        XCTAssertEqual(TrailLayout.sky(cell: cell, topInset: 20, height: 667), 24)
        XCTAssertEqual(TrailLayout.band(width: 375, height: 667, topInset: 20), 184)
        XCTAssertGreaterThanOrEqual(TrailLayout.visible(width: 375, cell: cell), 375)
        XCTAssertLessThan(TrailLayout.visible(width: 375, cell: 3), 375)
    }

    func testAPhoneTooShortForSixPointsKeepsFourPointsWhenTheFullReelCoversIt() {
        let cell = TrailLayout.cell(width: 393, height: 852, topInset: 59)
        XCTAssertEqual(cell, 4)
        XCTAssertEqual(TrailLayout.skip(width: 393, cell: cell), 0)
        XCTAssertGreaterThanOrEqual(TrailLayout.visible(width: 393, cell: cell), 393)
        XCTAssertLessThan((TrailLayout.columns - 8) * 4, 393)
        XCTAssertLessThanOrEqual(TrailLayout.band(width: 393, height: 852, topInset: 59), 852 - 336 - 260)
    }

    func testANarrowPhoneKeepsTheTrailAcrossTheScreen() {
        let cell = TrailLayout.cell(width: 390, height: 844, topInset: 47)
        XCTAssertEqual(cell, 4)
        XCTAssertEqual(TrailLayout.skip(width: 390, cell: cell), 0)
        XCTAssertGreaterThanOrEqual(TrailLayout.visible(width: 390, cell: cell), 390)
        XCTAssertLessThan((TrailLayout.columns - 8) * 4, 390)
    }
}
