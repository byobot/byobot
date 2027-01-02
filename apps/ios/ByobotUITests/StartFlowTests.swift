// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// Starting a workout your plan didn't ask for: a card on Today, one found or one built on the spot.
final class StartFlowTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testAPastWorkoutIsFoundChangedAndDoneAgain() {
        driver.launch("sample")
        driver.tap("today.else", timeout: 30)
        XCTAssertTrue(driver.find("start.workout.easy_run").waitForExistence(timeout: 15), "done yesterday")
        XCTAssertTrue(driver.find("start.workout.lower_body").exists, "done three days ago")
        driver.shot("90 start something else")

        driver.search("romanian")
        XCTAssertTrue(driver.find("start.workout.lower_body").waitForExistence(timeout: 5), "by an exercise in it")
        XCTAssertTrue(driver.find("add.item.barbell_romanian_deadlift").exists, "and the exercise")
        XCTAssertFalse(driver.find("start.workout.easy_run").exists)
        driver.shot("91 search")
        driver.tap("start.workout.lower_body")

        XCTAssertNotNil(driver.showing("start.name", label: "Lower body"))
        driver.shot("92 workout")
        driver.tap("workout.change")
        add("walking", "walking_lunge")
        driver.app.navigationBars.buttons.firstMatch.tap()
        XCTAssertNotNil(driver.showing("today.plan_line.walking_lunge"), "changed before the start")
        driver.shot("93 changed")
        driver.tapShowing("start.start")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 15), "the overview, as for a planned one")
        driver.tap("workout.continue")
        driver.page(to: "workout.finish")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 15), "straight back on Today, with no changes to keep")
    }

    func testAWorkoutIsBuiltFromTheListAndStarted() {
        driver.launch("sample", dark: true)
        driver.tap("today.else", timeout: 30)
        XCTAssertTrue(driver.scroll(to: "add.item.barbell_shrug").exists, "listed with no search")
        driver.search("back squat")
        driver.tap("add.item.barbell_back_squat")
        driver.search("hamstrings")
        driver.tap("add.item.barbell_romanian_deadlift")
        XCTAssertEqual(driver.find("add.picked").label, "Add 2 exercises")
        driver.shot("94 two picked")
        driver.tap("add.picked")
        XCTAssertNotNil(driver.showing("start.name", label: "Lower body"), "named by what it works")
        XCTAssertNotNil(driver.showing("today.plan_line.barbell_romanian_deadlift"))
        driver.shot("95 built")
        driver.tapShowing("start.start")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 15))
    }

    func testLongNamesStayClearOfTheirMarks() throws {
        var tallest: [CGFloat] = []
        for large in [false, true] {
            driver.launch("sample", dark: true, large: large)
            driver.tap("today.else", timeout: 30)
            driver.search("machine")
            XCTAssertTrue(driver.first("add.item.").waitForExistence(timeout: 5))
            driver.shot(large ? "105 long names, large text" : "104 long names")
            let top = driver.app.searchFields.firstMatch.frame.maxY, keyboard = driver.app.keyboards.firstMatch
            let bottom = (keyboard.exists ? keyboard.frame.minY : driver.app.frame.maxY) - 60
            let rows = driver.app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'add.item.'"))
                .allElementsBoundByIndex.map(\.frame).filter { $0.minY > top && $0.maxY < bottom }
            XCTAssertFalse(rows.isEmpty)
            for row in rows {
                XCTAssertGreaterThan(try Pixels(row.insetBy(dx: 16, dy: 4)).widestGap, 12, "\(row)")
            }
            tallest.append(rows.map(\.height).max() ?? 0)
        }
        XCTAssertGreaterThan(tallest[1], tallest[0], "the text is large")
    }

    func testAnExerciseYourGymLacksTheEquipmentForAsksToAddIt() {
        driver.launch("sample")
        driver.tap("today.else", timeout: 30)
        driver.search("quads")
        XCTAssertTrue(driver.find("add.item.barbell_back_squat").waitForExistence(timeout: 5), "the quads come first")
        let hack = driver.scroll(to: "add.item.hack_squat")
        XCTAssertTrue(hack.label.contains("Needs hack squat machine"), hack.label)
        driver.shot("101 what the gym lacks, in gray")
        hack.tap()
        XCTAssertNotNil(driver.showing("equipment.question", label: "Add a hack squat machine to Example Gym?"))
        driver.shot("102 the question")
        driver.tap("equipment.add")
        XCTAssertTrue(driver.waitFor("add.picked", label: "Add Hack Squat"))
        let fits = NSPredicate(format: "NOT label CONTAINS 'Needs'")
        wait(for: [XCTNSPredicateExpectation(predicate: fits, object: hack)], timeout: 15)

        let extensions = "add.item.machine_seated_leg_extension"
        driver.tap(extensions)
        driver.tap("equipment.skip")
        XCTAssertTrue(driver.waitFor("add.picked", label: "Add 2 exercises"))
        XCTAssertTrue(driver.find(extensions).label.contains("Needs"), "the gym stays as it was")
        driver.shot("103 both picked")
        driver.tap("add.picked")
        XCTAssertNotNil(driver.showing("today.plan_line.hack_squat"))
    }

    func testACardIsSwipedToChangedAndStarted() {
        driver.launch("sample", "unplanned")
        let start = driver.find("today.start")
        XCTAssertTrue(start.waitForExistence(timeout: 30))
        let first = start.label
        let page = driver.app.frame.width
        let before = cards()
        XCTAssertGreaterThan(before.count, 2, "\(before)")
        XCTAssertEqual(before[0].minX, 20, accuracy: 1)
        XCTAssertLessThan(before[1].minX, page - 20, "the next card's edge shows")
        XCTAssertEqual(before[0].height, before[2].height, accuracy: 1, "all as tall as the tallest")
        driver.shot("96 today, nothing planned")

        driver.first("today.card").swipeLeft(velocity: .fast)
        XCTAssertTrue(driver.waitFor("today.start", label: "Upper body"), "\(first), then \(start.label)")
        XCTAssertEqual(cards()[1].minX, 20, accuracy: 1, "one card, however hard the swipe: \(cards())")
        driver.shot("97 the next card")

        driver.tapShowing("workout.change")
        add("walking", "walking_lunge")
        driver.app.navigationBars.buttons.firstMatch.tap()
        XCTAssertNotNil(driver.showing("today.plan_line.walking_lunge"), "still in front, and changed")
        driver.shot("98 a changed card")
        driver.tap("today.start")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 15))
        driver.app.navigationBars.buttons.firstMatch.tap()
        XCTAssertEqual(driver.find("today.session_name").label, "Upper body", "in progress, and back to it from Today")
        driver.tap("today.continue")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 15))
    }

    func testACardioWorkoutStartsOnItsClock() {
        driver.launch("sample")
        driver.tap("today.else", timeout: 30)
        driver.tap("start.workout.easy_run")
        XCTAssertNotNil(driver.showing("start.name", label: "Easy run"))
        driver.tapShowing("start.start")
        XCTAssertTrue(driver.find("cardio.clock").waitForExistence(timeout: 15))
    }

    /// Where each card comes to rest, front to back.
    private func cards() -> [CGRect] {
        var last: [CGRect] = []
        for _ in 0..<10 {
            let frames = driver.app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'today.card'"))
                .allElementsBoundByIndex.map(\.frame)
            if frames == last { break }
            last = frames
            RunLoop.current.run(until: Date().addingTimeInterval(0.5))
        }
        return last
    }

    /// Add an exercise to the workout that's open to change.
    private func add(_ text: String, _ id: String) {
        XCTAssertTrue(driver.find("workout.start").waitForExistence(timeout: 15))
        driver.app.swipeUp()
        driver.tap("workout.add_exercise")
        driver.search(text)
        driver.tap("add.item.\(id)")
        driver.gone("add.cancel")
    }

    func testAWorkoutAnAgentStartedOpensLikeAnyOther() {
        driver.launch("sample", "started")
        XCTAssertTrue(driver.find("today.session_name").waitForExistence(timeout: 30))
        XCTAssertEqual(driver.find("today.session_name").label, "Squats")
        driver.tap("today.continue")
        XCTAssertTrue(driver.find("workout.exercise.b1").waitForExistence(timeout: 15))
        driver.shot("99 started by an agent")
        driver.tap("workout.exercise.b1")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"))
        driver.tapShowing("workout.add_set")
        driver.tapShowing("workout.log_set")
        driver.tapShowing("workout.effort.solid")
        driver.page(to: "workout.finish")
        let totals = driver.find("recap.totals").label
        XCTAssertTrue(totals.contains("800 kg"), totals)
        driver.shot("100 finish page, started by an agent")
    }
}
