// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// A run with a heart rate strap on, in the page and in the summary: feature_map.json's strap flow.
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
        driver.finishAnywayIfAsked()
        XCTAssertTrue(driver.find("cardio.summary_heading").waitForExistence(timeout: 15))
        let average = driver.find("cardio.summary_heart_rate")
        XCTAssertTrue(average.exists)
        let bpm = (average.value as? String).flatMap(Int.init) ?? 0
        XCTAssertTrue((148...152).contains(bpm), "\(bpm)")
        driver.shot("31 summary with heart rate")
        driver.tap("cardio.summary_done")
    }
}
