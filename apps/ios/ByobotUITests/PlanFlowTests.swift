// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// The Plan tab over the sample's plan, and what it does to the weeks.
final class PlanFlowTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    private func openPlan(dark: Bool = false) {
        driver.launch("sample", dark: dark)
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("plan")
        XCTAssertTrue(driver.find("plan.plans").waitForExistence(timeout: 15))
    }

    /// Where the seven day buttons are: each big enough to press, and together as wide as the button with `id`.
    private func dayButtons(asWideAs id: String, file: StaticString = #filePath, line: UInt = #line) -> CGRect {
        XCTAssertFalse(driver.restingTop("days.day.monday").isNaN, "the days show", file: file, line: line)
        let days = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"]
        let frames = days.map { driver.find("days.day.\($0)").frame }
        for (day, frame) in zip(days, frames) {
            XCTAssertGreaterThanOrEqual(min(frame.width, frame.height), 44, "\(day): \(frame)", file: file, line: line)
        }
        let row = frames.dropFirst().reduce(frames[0]) { $0.union($1) }
        let button = driver.find(id).frame
        XCTAssertEqual(row.minX, button.minX, accuracy: 3, "\(row), \(button)", file: file, line: line)
        XCTAssertEqual(row.maxX, button.maxX, accuracy: 3, "\(row), \(button)", file: file, line: line)
        let size = frames[0].size
        driver.shot("the day buttons, each \(Int(size.width)) by \(Int(size.height)), \(Int(row.width)) wide over a button of "
            + "\(Int(button.width))")
        return row
    }

    func testThePlanShowsItsWeekAndAWorkoutToChange() {
        openPlan(dark: true)
        XCTAssertTrue(driver.find("plan.plans").label.contains("Example strength"), driver.find("plan.plans").label)
        XCTAssertEqual(driver.find("plan.size").label, "4 days · 27 sets · 1 cardio day")
        let lower = driver.first("plan.workout.lower_body")
        XCTAssertTrue(lower.label.contains("10 sets") && lower.label.contains("Barbell Romanian Deadlift"), lower.label)
        driver.shot("110 plan")
        driver.scroll(to: "plan.body_map")
        driver.shot("111 plan, scrolled down")
        driver.app.swipeDown()
        lower.tap()

        let squat = driver.find("workout.exercise.demo_lower_main")
        XCTAssertTrue(squat.waitForExistence(timeout: 15))
        XCTAssertTrue(squat.label.contains("3 sets · 5 reps") && !squat.label.contains("kg"), squat.label)
        driver.shot("112 workout in the plan")
        squat.tap()
        driver.tap("workout.planned.demo_lower_main_sets")
        driver.tap("keypad.key.5")
        driver.tap("keypad.done")
        driver.tap("workout.planned.demo_lower_squat_effort")
        driver.app.buttons["Solid, 1–2 RIR"].tap()
        XCTAssertFalse(driver.find("workout.planned.demo_lower_squat_load").exists, "a plan has no weights")
        XCTAssertTrue(driver.waitFor("workout.exercise.demo_lower_main", label: "5 sets"))
        XCTAssertEqual(driver.find("workout.planned.demo_lower_squat_effort").value as? String, "Solid")
        driver.shot("113 workout in the plan, changed")
        driver.scroll(to: "plan.body_map")
        driver.shot("114 the body, for this workout")
        driver.app.swipeDown()
        driver.app.swipeDown()
        driver.app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(driver.waitFor("plan.size", label: "29 sets"), driver.find("plan.size").label)

        driver.openTab("week")
        driver.tap("week.session.lower_body")
        let day = driver.find("workout.exercise.demo_lower_main")
        XCTAssertTrue(day.waitForExistence(timeout: 15))
        XCTAssertTrue(day.label.contains("5 sets · 5 reps") && day.label.contains("80 kg"), "the week follows the plan: \(day.label)")
        day.tap()
        XCTAssertTrue(driver.find("workout.last.demo_lower_main").waitForExistence(timeout: 5))
        XCTAssertTrue(driver.find("workout.last.demo_lower_main").label.contains("77.5 kg × 5, 5"))
        driver.shot("115 next weights")
    }

    func testAWorkoutOfThePlanIsAddedMovedAndDeleted() {
        openPlan()
        driver.tap("plan.add_workout")
        let name = driver.find("new_workout.name")
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.tap()
        name.typeText("Arms")
        let days = dayButtons(asWideAs: "new_workout.add")
        XCTAssertLessThanOrEqual(days.maxY, name.frame.minY, "the days are above the name")
        driver.shot("116 new workout")
        driver.tap("new_workout.add")
        XCTAssertTrue(driver.find("plan.workout_name").waitForExistence(timeout: 15))
        driver.tap("workout.add_exercise")
        driver.tap("add.item.dumbbell_curl")
        XCTAssertTrue(driver.first("workout.exercise.").waitForExistence(timeout: 15))
        driver.tap("plan.days")
        _ = dayButtons(asWideAs: "days.done")
        driver.tap("days.day.sunday")
        driver.shot("117 days")
        driver.tap("days.done")
        XCTAssertTrue(driver.waitFor("plan.days", label: "Sun"), driver.find("plan.days").label)
        driver.tap("plan.more")
        driver.shot("118 a workout's menu")
        driver.tap("plan.delete")
        let undo = driver.find("workout.undo")
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        XCTAssertFalse(driver.first("plan.workout.arms").exists)
        undo.tap()
        XCTAssertTrue(driver.first("plan.workout.arms").waitForExistence(timeout: 10), "back in the plan")
    }

    func testAnotherPlanIsFollowedForAWeekAndTheLastOneDeleted() {
        openPlan()
        driver.tap("plan.plans")
        driver.shot("119 plans")
        driver.tap("plans.add")
        let name = driver.app.alerts.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.typeText("Travel")
        driver.app.alerts.buttons["Create"].firstMatch.tap()
        XCTAssertTrue(driver.find("plan.name").waitForExistence(timeout: 15))
        XCTAssertEqual(driver.find("plan.name").label, "Travel")
        driver.tap("plan.follow")
        driver.tap("follow.week")
        driver.shot("120 follow for a week")
        driver.tap("follow.confirm")
        driver.gone("follow.confirm")
        driver.shot("121 a plan for next week")
        for plan in ["travel", "example_strength"] {
            if plan != "travel" { driver.tap("plans.plan.\(plan)") }
            driver.tap("plan.more")
            driver.tap("plan.delete")
            if plan == "travel" { XCTAssertTrue(driver.find("plans.add").waitForExistence(timeout: 10)) }
        }
        XCTAssertTrue(driver.find("workout.undo").waitForExistence(timeout: 5))
        driver.app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(driver.find("plan.empty").waitForExistence(timeout: 10))
        RunLoop.current.run(until: Date().addingTimeInterval(6))
        driver.shot("122 no plan yet")
        driver.openTab("week")
        XCTAssertFalse(driver.find("week.session.lower_body").exists)
    }

    func testADayIsSkippedMovedAndPutBack() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        let lower = driver.find("week.session.lower_body")
        XCTAssertTrue(lower.waitForExistence(timeout: 10))
        lower.press(forDuration: 1.2)
        XCTAssertTrue(driver.find("week.skip").waitForExistence(timeout: 5))
        driver.shot("123 a day's menu")
        driver.tap("week.skip")
        XCTAssertTrue(driver.waitFor("week.session.lower_body", label: "Skipped"), lower.label)
        driver.shot("124 a day skipped")
        lower.press(forDuration: 1.2)
        driver.tap("week.restore")
        XCTAssertTrue(driver.waitFor("week.session.lower_body", label: "10 sets"), lower.label)
        lower.press(forDuration: 1.2)
        driver.tap("week.move")
        driver.app.buttons["Tomorrow"].tap()
        let undo = driver.find("workout.undo")
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        driver.shot("125 a day moved")
        undo.tap()
        XCTAssertTrue(driver.waitFor("week.session.lower_body", label: "10 sets"), lower.label)
    }
}
