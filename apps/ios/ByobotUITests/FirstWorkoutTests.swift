// The app as a person first uses it: sign in to a server, do today's planned session and send it there. CI starts
// the server, plans the session and checks afterwards that the server has the set.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

final class FirstWorkoutTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testSignInDoTodaysSessionAndSendIt() throws {
        let env = ProcessInfo.processInfo.environment
        let server = try XCTUnwrap(env["BYOBOT_SERVER"], "the server's address")
        let account = try XCTUnwrap(env["BYOBOT_ACCOUNT"], "the account to sign in to")
        let password = try XCTUnwrap(env["BYOBOT_PASSWORD"], "its password")
        let app = driver.app
        driver.launch("fresh")

        let address = driver.find("sign_in.address")
        XCTAssertTrue(address.waitForExistence(timeout: 30))
        address.tap()
        address.typeText(server)
        driver.shot("1 server")
        driver.tap("sign_in.button")

        let page = signInPage()
        let name = page.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 30), "the server's sign-in page")
        name.tap()
        name.typeText(account)
        // The keyboard covers the password field and Allow, so move and send with it as a person would.
        page.buttons["Next"].tap()
        let secret = page.secureTextFields.firstMatch
        secret.typeText(password)
        driver.shot("2 sign in")
        secret.typeText("\n")
        // iOS may offer to save the password, and holds the sign-in until that's answered.
        let notNow = app.buttons["Not Now"]
        if notNow.waitForExistence(timeout: 10) { notNow.tap() }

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

        driver.openTab("tab.settings")
        let sync = driver.find("settings.sync")
        driver.tap("settings.sync")
        let synced = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: sync)
        wait(for: [synced], timeout: 60)
        driver.shot("7 sent")
    }

    /// The server's page in the sign-in browser, which runs outside the app.
    private func signInPage() -> XCUIApplication {
        let browser = XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")
        return browser.wait(for: .runningForeground, timeout: 15) ? browser : driver.app
    }
}
