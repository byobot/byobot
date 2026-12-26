// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// A run with a heart rate strap on, on its page and on the last one: feature_map.json's strap flow.
final class StrapTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testARunWithAStrapOn() {
        driver.launch("sample", "strap")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.track_800s")
        driver.tap("workout.start")
        XCTAssertTrue(driver.find("strap.bpm").waitForExistence(timeout: 15))
        let now = driver.find("strap.now")
        XCTAssertTrue(now.waitForExistence(timeout: 15))
        XCTAssertTrue(now.label.contains("bpm"), now.label)
        driver.tap("cardio.end")
        let caption = driver.find("cardio.caption")
        let interval = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 1 OF 6 · 800 M"),
                                                 object: caption)
        wait(for: [interval], timeout: 15)
        driver.shot("30 interval with a strap")

        driver.tap("cardio.pause")
        driver.tap("cardio.finish")
        XCTAssertNotNil(driver.showing("workout.finish"))
        let totals = driver.find("recap.totals").label
        let bpm = totals.split(separator: " ").dropLast().last.flatMap { Int($0) } ?? 0
        XCTAssertTrue(totals.hasSuffix(" bpm") && (148...152).contains(bpm), totals)
        driver.shot("31 finish page with heart rate")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        driver.gone("workout.finish")
    }
}
