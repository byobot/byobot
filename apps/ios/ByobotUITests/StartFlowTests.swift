// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// Starting something else than what's up next, in the sample: a workout done before, and one built on the spot.
final class StartFlowTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testAPastWorkoutIsFoundChangedAndDoneAgain() {
        driver.launch("sample")
        driver.tap("today.else", timeout: 30)
        XCTAssertTrue(driver.find("start.workout.lower_body").waitForExistence(timeout: 15), "done three days ago")
        driver.shot("90 choose")
        driver.app.buttons["Cardio"].tap()
        XCTAssertTrue(driver.find("start.workout.outdoor_ride").waitForExistence(timeout: 5), "one not done yet")
        XCTAssertFalse(driver.find("start.workout.lower_body").exists)
        driver.shot("91 choose cardio")
        driver.app.buttons["Strength"].tap()

        driver.tap("start.search")
        driver.find("start.search").typeText("romanian")
        XCTAssertTrue(driver.find("start.workout.lower_body").waitForExistence(timeout: 5), "by an exercise in it")
        XCTAssertFalse(driver.find("start.workout.outdoor_ride").exists)
        driver.shot("92 search")
        driver.tap("start.workout.lower_body")

        XCTAssertNotNil(driver.showing("start.name", label: "Lower body"))
        driver.shot("93 workout")
        driver.tap("workout.change")
        XCTAssertTrue(driver.find("workout.start").waitForExistence(timeout: 15))
        driver.app.swipeUp()
        driver.tap("workout.add_exercise")
        driver.app.searchFields.firstMatch.tap()
        driver.app.searchFields.firstMatch.typeText("walking")
        driver.tap("add.item.walking_lunge")
        driver.gone("add.cancel")
        driver.app.navigationBars.buttons.firstMatch.tap()
        XCTAssertNotNil(driver.showing("today.plan_line.walking_lunge"), "changed before the start")
        driver.shot("94 changed")
        driver.tapShowing("start.start")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 15), "the overview, as for a planned one")
        driver.shot("95 started")
        driver.tap("workout.continue")
        driver.page(to: "workout.finish")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 15), "straight back on Today, with no changes to keep")
    }

    func testAWorkoutIsBuiltFromTheAddListAndStarted() {
        driver.launch("sample", dark: true)
        driver.tap("today.else", timeout: 30)
        driver.tap("start.build")
        driver.tap("add.item.barbell_back_squat")
        driver.tap("add.item.barbell_romanian_deadlift")
        XCTAssertEqual(driver.find("add.picked").label, "Add 2 exercises")
        driver.shot("96 build your own")
        driver.tap("add.picked")
        XCTAssertNotNil(driver.showing("start.name", label: "Lower body"), "named by what it works")
        XCTAssertNotNil(driver.showing("today.plan_line.barbell_romanian_deadlift"))
        driver.shot("97 built")
        driver.tapShowing("start.start")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 15))
    }

    func testTodayWithNothingPlannedHoldsEverythingYouCanStart() {
        driver.launch("sample", "unplanned")
        XCTAssertTrue(driver.find("start.workout.lower_body").waitForExistence(timeout: 30))
        XCTAssertFalse(driver.find("today.start").exists)
        driver.shot("99 today, nothing planned")
        driver.tap("start.workout.lower_body")
        driver.tapShowing("start.start")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 15))
        driver.app.navigationBars.buttons.firstMatch.tap()
        XCTAssertEqual(driver.find("today.session_name").label, "Lower body", "in progress, and back to it from Today")
        driver.tap("today.continue")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 15))
    }

    func testACardioWorkoutStartsOnItsClock() {
        driver.launch("sample")
        driver.tap("today.else", timeout: 30)
        driver.app.buttons["Cardio"].tap()
        driver.tap("start.workout.outdoor_ride")
        XCTAssertNotNil(driver.showing("start.name", label: "Outdoor Ride"))
        let next = driver.find("start.next").label
        driver.app.swipeUp()
        XCTAssertNotNil(driver.showing("start.name", label: next), "the next in the list")
        driver.shot("98 swiped")
        driver.app.swipeDown()
        XCTAssertNotNil(driver.showing("start.name", label: "Outdoor Ride"))
        driver.tapShowing("start.start")
        XCTAssertTrue(driver.find("cardio.clock").waitForExistence(timeout: 15))
    }

    func testAWorkoutAnAgentStartedOpensLikeAnyOther() {
        driver.launch("sample", "started")
        XCTAssertTrue(driver.find("today.session_name").waitForExistence(timeout: 30))
        XCTAssertEqual(driver.find("today.session_name").label, "Squats")
        driver.tap("today.continue")
        XCTAssertTrue(driver.find("workout.exercise.b1").waitForExistence(timeout: 15))
        driver.shot("100 started by an agent")
        driver.tap("workout.exercise.b1")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"))
        driver.tapShowing("workout.add_set")
        driver.tapShowing("workout.log_set")
        driver.tapShowing("workout.effort.solid")
        driver.page(to: "workout.finish")
        let totals = driver.find("recap.totals").label
        XCTAssertTrue(totals.contains("800 kg"), totals)
        driver.shot("101 finish page, started by an agent")
    }
}
