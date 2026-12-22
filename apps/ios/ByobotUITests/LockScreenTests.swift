// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// A run with a heart rate strap on, in the app and on the Lock Screen: feature_map.json's strap_and_lock_screen flow.
final class LockScreenTests: XCTestCase {
    private var driver: AppDriver!
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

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

        XCUIDevice.shared.press(.home)
        driver.shot("31 Dynamic Island")
        XCUIDevice.shared.perform(NSSelectorFromString("pressLockButton"))
        XCUIDevice.shared.press(.home)
        let pause = springboard.buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: 20), "the interval on the Lock Screen")
        driver.shot("32 Lock Screen")
        let allow = springboard.buttons["Allow"]
        if allow.exists {
            allow.tap()
            XCTAssertTrue(allow.waitForNonExistence(timeout: 10))
        }
        let resume = springboard.buttons["Resume"]
        press(pause, until: resume)
        driver.shot("33 Lock Screen, paused")
        press(resume, until: pause)
        let skip = springboard.buttons["Skip rest"]
        press(springboard.buttons["End interval 1"], until: skip)
        press(springboard.buttons["+30s"])
        driver.shot("34 Lock Screen, rest")
        press(skip, until: springboard.buttons["End interval 2"])

        XCUIDevice.shared.press(.home)
        driver.app.activate()
        let second = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 2 OF 6 · 800 M"),
                                               object: caption)
        wait(for: [second], timeout: 20)
        driver.tap("cardio.pause")
        driver.tap("cardio.finish")
        XCTAssertTrue(driver.find("cardio.summary_heading").waitForExistence(timeout: 15))
        XCTAssertTrue(driver.app.staticTexts["Avg heart rate"].exists || driver.app.staticTexts["AVG HEART RATE"].exists)
        driver.shot("35 summary with heart rate")
        driver.tap("cardio.summary_done")
    }

    /// Press until `shown` is there: the screen goes dark within seconds, and then a tap only wakes it.
    private func press(_ button: XCUIElement, until shown: XCUIElement, line: UInt = #line) {
        for _ in 0..<4 where !shown.exists {
            press(button)
            if shown.waitForExistence(timeout: 5) { return }
        }
        XCTAssertTrue(shown.exists, "\(shown)", line: line)
    }

    /// Press a Lock Screen button, whose frame is its place inside the activity and not on the screen.
    private func press(_ button: XCUIElement) {
        let place = button.frame
        springboard.otherElements["activity-content-view"].coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: place.midX, dy: place.midY)).tap()
    }
}
