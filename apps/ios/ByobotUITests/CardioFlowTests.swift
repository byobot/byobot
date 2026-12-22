// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// The sample's Track 800s on the cardio screen, driven from feature_map.json's cardio_workout flow.
final class CardioFlowTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testATrackSessionFromWarmUpToTheSummary() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.track_800s")
        XCTAssertTrue(driver.find("cardio.part.demo_track_800s").waitForExistence(timeout: 15))
        driver.shot("10 cardio overview")
        driver.tap("cardio.start")
        let caption = driver.find("cardio.caption")
        XCTAssertTrue(caption.waitForExistence(timeout: 15))
        XCTAssertEqual(caption.label, "WARM-UP")
        XCTAssertEqual(driver.find("cardio.target.pace").label, "PACE, 8:51 / mi")
        driver.shot("11 cardio warm-up")
        driver.tap("cardio.end")
        let interval = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 1 OF 6 · 800 M"),
                                                 object: caption)
        wait(for: [interval], timeout: 15)
        XCTAssertEqual(driver.find("cardio.target_time").label, "Target 3:44–3:52")
        driver.shot("12 cardio interval")
        driver.tap("cardio.end")
        XCTAssertTrue(driver.find("workout.rest").waitForExistence(timeout: 15))
        driver.shot("13 cardio rest")
        driver.tap("workout.rest_add")
        XCTAssertTrue(driver.find("workout.rest").exists)
        driver.tap("workout.rest_skip")
        let second = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 2 OF 6 · 800 M"),
                                               object: caption)
        wait(for: [second], timeout: 15)
        driver.tap("cardio.overview")
        XCTAssertTrue(driver.find("cardio.part.demo_track_warm").waitForExistence(timeout: 10))
        XCTAssertTrue(driver.find("cardio.add").exists)
        driver.shot("14 cardio overview, under way")
        let parts = driver.app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@", "cardio.part."))
        XCTAssertEqual(parts.count, 3)
        driver.tap("cardio.add")
        driver.tap("add.item.steady")
        wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "count == 4"), object: parts)], timeout: 15)
        driver.app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@", "cardio.swap.")).firstMatch.tap()
        driver.tap("add.item.outdoor_walk")
        let walk = parts.matching(NSPredicate(format: "label BEGINSWITH %@", "Outdoor Walk")).firstMatch
        XCTAssertTrue(walk.waitForExistence(timeout: 15))
        driver.shot("15 cardio added and swapped")
        walk.swipeLeft()
        driver.tap("cardio.delete")
        wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "count == 3"), object: parts)], timeout: 15)
        XCTAssertTrue(driver.find("workout.undo").waitForExistence(timeout: 5))
        driver.tap("cardio.overview")
        driver.tap("cardio.pause")
        XCTAssertTrue(driver.find("cardio.resume").waitForExistence(timeout: 10))
        driver.shot("16 cardio paused")
        driver.tap("cardio.finish")
        driver.tap("save_changes.once")
        let heading = driver.find("cardio.summary_heading")
        XCTAssertTrue(heading.waitForExistence(timeout: 15))
        driver.shot("17 cardio summary")
        driver.tap("cardio.summary_done")
    }
}
