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

    func testARunFromTheLockScreen() throws {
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
        let pause = control("Pause")
        XCTAssertTrue(pause.waitForExistence(timeout: 20), "the interval on the Lock Screen")
        driver.shot("41 Lock Screen")
        let allow = springboard.buttons["Allow"]
        if allow.exists {
            allow.tap()
            XCTAssertTrue(allow.waitForNonExistence(timeout: 10))
        }

        XCUIDevice.shared.press(.home)
        XCTAssertTrue(pause.waitForNonExistence(timeout: 10), "unlocked")
        try press("Pause", until: "Resume")
        driver.shot("42 Dynamic Island, paused")
        try press("Resume", until: "Pause")
        try press("End interval 1", until: "Skip rest")
        driver.shot("43 Dynamic Island, rest")
        control("+30s").tap()
        try press("Skip rest", until: "End interval 2")

        driver.app.activate()
        let second = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 2 OF 6 · 800 M"),
                                               object: caption)
        wait(for: [second], timeout: 20)
        driver.tap("cardio.pause")
        driver.tap("cardio.finish")
        driver.finishAnywayIfAsked()
        XCTAssertTrue(driver.find("cardio.summary_heading").waitForExistence(timeout: 15))
        driver.tap("cardio.summary_done")
    }

    /// A button on the card, which iOS lists as a button or as a switch.
    private func control(_ name: String) -> XCUIElement {
        let either = NSPredicate(format: "label == %@ AND (elementType == %lu OR elementType == %lu)", name,
                                 XCUIElement.ElementType.button.rawValue, XCUIElement.ElementType.switch.rawValue)
        return springboard.descendants(matching: .any).matching(either).firstMatch
    }

    /// Press a button in the open Dynamic Island until `shown` takes its place. The simulator holds a press made while it
    /// is locked, and a busy one can take most of a minute to run any.
    private func press(_ name: String, until shown: String, line: UInt = #line) throws {
        let button = control(name), after = control(shown)
        for _ in 0..<3 {
            open(for: button, or: after)
            if after.exists { return }
            let frame = button.frame, before = try Pixels(frame).brightness
            button.tap()
            let share = Int(100 * (try Pixels(frame).brightness) / before)
            driver.shot("42 \(name), just pressed, \(share)% as bright")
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
