// The app as a person first uses it: sign in, do today's session, send it, connect WHOOP and invite someone. CI starts
// the server, plans the session and checks afterwards that the server has the set and the new account.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

final class FirstWorkoutTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testSignInDoTodaysSessionSendItAndInviteSomeone() throws {
        let env = ProcessInfo.processInfo.environment
        let server = try XCTUnwrap(env["BYOBOT_SERVER"], "the server's address")
        let account = try XCTUnwrap(env["BYOBOT_ACCOUNT"], "the account to sign in to")
        let password = try XCTUnwrap(env["BYOBOT_PASSWORD"], "its password")
        driver.launch("fresh")

        let address = driver.find("sign_in.address")
        XCTAssertTrue(address.waitForExistence(timeout: 30))
        address.tap()
        address.typeText(server)
        driver.shot("1 server")
        driver.tap("sign_in.button")

        let page = XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")
        let name = page.textFields.firstMatch
        let secret = page.secureTextFields.firstMatch
        XCTAssertTrue(secret.waitForExistence(timeout: 90), "the server's sign-in page, in a browser outside the app")
        // The keyboard covers the password field once it's up, so fill that first, then the account above it.
        secret.tap()
        secret.typeText(password)
        name.tap()
        name.typeText(account)
        driver.shot("2 sign in")
        // XCTest can't scroll to the keyboard's own Done button, so tap where it is.
        page.toolbars["Toolbar"].buttons["Done"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(page.keyboards.firstMatch.waitForNonExistence(timeout: 10), "the keyboard off the Allow button")
        page.buttons["Allow"].tap()
        XCTAssertTrue(secret.waitForNonExistence(timeout: 60), "the sign-in page closes after Allow")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 60), "today's planned session, from the server")
        driver.shot("3 today")
        driver.tap("today.start")

        XCTAssertTrue(driver.find("workout.log_set").waitForExistence(timeout: 10))
        driver.shot("4 workout")
        driver.tap("workout.log_set")

        XCTAssertTrue(driver.find("workout.finish").waitForExistence(timeout: 10))
        driver.shot("5 set logged")
        driver.tap("workout.finish")
        driver.tap("workout.finish_confirm")
        XCTAssertTrue(driver.find("summary.close").waitForExistence(timeout: 10), "the session's summary")
        driver.shot("6 finished")
        driver.tap("summary.close")

        driver.openTab("settings")
        let sync = driver.find("settings.sync")
        driver.tap("settings.sync")
        let synced = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: sync)
        wait(for: [synced], timeout: 60)
        driver.shot("7 sent")

        driver.tap("settings.whoop", timeout: 30)
        let browsers = [driver.app, XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")]
        let shown = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            browsers.contains { $0.links["Continue to WHOOP"].exists }
        }, object: nil)
        wait(for: [shown], timeout: 60)
        driver.shot("8 whoop")
        let close = try XCTUnwrap(browsers.first { $0.buttons["Close"].exists }, "the browser's Close button")
        close.buttons["Close"].tap()
        driver.tap("settings.invite", timeout: 30)
        let invitee = driver.find("invite.name")
        XCTAssertTrue(invitee.waitForExistence(timeout: 10))
        invitee.tap()
        invitee.typeText("guest")
        driver.tap("invite.send")
        XCTAssertTrue(driver.find("invite.link").waitForExistence(timeout: 30), "the link for guest to set a password")
        driver.shot("9 invited")
        driver.tap("invite.done")
    }
}
