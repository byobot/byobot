// The app as a person first uses it: sign in to a server, do today's planned session and send it there. CI starts
// the server, plans the session and checks afterwards that the server has the set.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

final class FirstWorkoutTests: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
    }

    func testSignInDoTodaysSessionAndSendIt() throws {
        let env = ProcessInfo.processInfo.environment
        let server = try XCTUnwrap(env["BYOBOT_SERVER"], "the server's address")
        let account = try XCTUnwrap(env["BYOBOT_ACCOUNT"], "the account to sign in to")
        let password = try XCTUnwrap(env["BYOBOT_PASSWORD"], "its password")
        app.launch()

        let address = app.textFields["byobot.example.com"]
        XCTAssertTrue(address.waitForExistence(timeout: 30))
        address.tap()
        address.typeText(server)
        screenshot("1 server")
        app.buttons["Sign in"].tap()

        // The server's page opens in the sign-in browser, which runs outside the app and can take a while to start.
        let page = XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")
        let name = page.textFields.firstMatch
        let secret = page.secureTextFields.firstMatch
        XCTAssertTrue(secret.waitForExistence(timeout: 90), "the server's sign-in page")
        // The keyboard covers the password field once it's up, so fill that first, then the account above it.
        secret.tap()
        secret.typeText(password)
        name.tap()
        name.typeText(account)
        screenshot("2 sign in")
        name.typeText("\n")
        // iOS may offer to save the password. An offer that holds the sign-in stays until answered; one that doesn't
        // goes away with the sign-in page, so only a held one is answered. The offer belongs to the sign-in browser, so
        // it's found there and the tap waits for that browser to finish showing it.
        let start = app.buttons["Start"]
        let notNow = page.buttons["Not Now"]
        if !start.waitForExistence(timeout: 15) && notNow.exists { notNow.tap() }
        XCTAssertTrue(start.waitForExistence(timeout: 60), "today's planned session, from the server")
        screenshot("3 today")
        start.tap()

        let done = app.buttons["Done as planned"]
        XCTAssertTrue(done.waitForExistence(timeout: 10))
        screenshot("4 workout")
        done.tap()

        let finish = app.buttons["Finish session"].firstMatch
        XCTAssertTrue(finish.waitForExistence(timeout: 10))
        screenshot("5 set logged")
        finish.tap()
        app.buttons["Finish"].firstMatch.tap()
        let close = app.buttons["Close"]
        XCTAssertTrue(close.waitForExistence(timeout: 10), "the session's summary")
        screenshot("6 finished")
        close.tap()

        app.tabBars.buttons["settings"].tap()
        let sync = app.buttons["Sync now"]
        for _ in 0..<10 where !sync.isHittable { app.swipeUp() }
        XCTAssertTrue(sync.isHittable, "your server, at the end of settings")
        sync.tap()
        let synced = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: sync)
        wait(for: [synced], timeout: 60)
        screenshot("7 sent")
    }

    private func screenshot(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
