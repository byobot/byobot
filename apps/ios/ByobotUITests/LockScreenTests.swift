// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// A run on the Lock Screen, worked from the Dynamic Island: feature_map.json's lock_screen flow.
final class LockScreenTests: XCTestCase {
    private var driver: AppDriver!
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testARunFromTheLockScreen() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.track_800s")
        driver.tap("workout.start")
        driver.tap("cardio.end")
        let caption = driver.find("cardio.caption")
        let interval = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 1 OF 6 · 800 M"),
                                                 object: caption)
        wait(for: [interval], timeout: 15)

        XCUIDevice.shared.press(.home)
        driver.shot("40 Dynamic Island")
        XCUIDevice.shared.perform(NSSelectorFromString("pressLockButton"))
        XCUIDevice.shared.press(.home)
        let pause = springboard.buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: 20), "the interval on the Lock Screen")
        driver.shot("41 Lock Screen")
        let allow = springboard.buttons["Allow"]
        if allow.exists {
            allow.tap()
            XCTAssertTrue(allow.waitForNonExistence(timeout: 10))
        }

        XCUIDevice.shared.press(.home)
        XCTAssertTrue(pause.waitForNonExistence(timeout: 10), "unlocked")
        press("Pause", until: "Resume")
        driver.shot("42 Dynamic Island, paused")
        press("Resume", until: "Pause")
        press("End interval 1", until: "Skip rest")
        driver.shot("43 Dynamic Island, rest")
        springboard.buttons["+30s"].tap()
        press("Skip rest", until: "End interval 2")

        driver.app.activate()
        let second = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 2 OF 6 · 800 M"),
                                               object: caption)
        wait(for: [second], timeout: 20)
        driver.tap("cardio.pause")
        driver.tap("cardio.finish")
        XCTAssertTrue(driver.find("cardio.summary_heading").waitForExistence(timeout: 15))
        driver.tap("cardio.summary_done")
    }

    /// Press a button in the open Dynamic Island until `shown` takes its place. The simulator holds a press made while it
    /// is locked, and a busy one can take most of a minute to run any.
    private func press(_ name: String, until shown: String, line: UInt = #line) {
        let button = springboard.buttons[name], after = springboard.buttons[shown]
        for _ in 0..<3 {
            open(for: button, or: after)
            if after.exists { return }
            button.tap()
            driver.shot("42 \(name), just pressed")
            for _ in 0..<12 where !after.waitForExistence(timeout: 5) { open(for: button, or: after) }
            if after.exists { return }
        }
        XCTFail("no \(shown) after \(name)", line: line)
    }

    /// Hold the Dynamic Island to open it, when it has closed.
    private func open(for button: XCUIElement, or other: XCUIElement) {
        guard !button.exists, !other.exists else { return }
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.035)).press(forDuration: 1.2)
        _ = button.waitForExistence(timeout: 5)
    }
}
