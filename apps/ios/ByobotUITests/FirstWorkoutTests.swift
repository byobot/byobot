// The app as a person first uses it: sign in, do today's session as their agent changes it, send it, then each server
// setting. CI starts the server, plans the session, plays the agent and checks the server has it all.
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
        let key = try XCTUnwrap(env["BYOBOT_KEY"], "its sign-in key")
        driver.enrollFace()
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
        // The keyboard covers the key's field once it's up, so fill that first, then the account above it.
        secret.tap()
        secret.typeText(key)
        name.tap()
        name.typeText(account)
        driver.shot("2 sign in")
        name.typeText("\n")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 60), "today's planned session, from the server; this waits on the app, since the browser can stop answering while it closes")
        driver.shot("3 today")
        driver.tap("today.start")

        driver.tap("workout.continue")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Front Squat", timeout: 60),
                        "the agent's swap, made on the server while the workout is open")
        let lightened = [
            expectation(for: NSPredicate(format: "value == '3'"), evaluatedWith: driver.find("workout.reps")),
            expectation(for: NSPredicate(format: "label ==[c] 'Set 1 of 2'"), evaluatedWith: driver.find("workout.set_label")),
        ]
        wait(for: lightened, timeout: 60)
        driver.shot("4 workout changed by the agent")
        driver.tapShowing("workout.log_set")
        driver.tapShowing("workout.effort.solid")
        driver.shot("5 set logged")
        if driver.find("workout.rest_skip").waitForExistence(timeout: 10) { driver.tap("workout.rest_skip") }
        driver.page(to: "workout.finish")
        driver.tapShowing("workout.finish")
        XCTAssertTrue(driver.find("save_changes.question").waitForExistence(timeout: 10), "the agent changed the workout")
        driver.shot("6 keep the changes?")
        driver.tap("save_changes.once")
        XCTAssertTrue(driver.find("summary.close").waitForExistence(timeout: 10), "the session's summary")
        driver.shot("7 finished")
        driver.tap("summary.close")

        driver.openSettings()
        let goes = driver.scroll(to: "settings.health_goes")
        XCTAssertTrue(goes.label.contains("go to localhost"), goes.label)
        driver.shot("8 where Health data goes")
        let sync = driver.find("settings.sync")
        driver.tap("settings.sync")
        let synced = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: sync)
        wait(for: [synced], timeout: 60)
        driver.shot("9 sent")

        driver.tap("settings.whoop_disconnect", timeout: 30)
        XCTAssertTrue(driver.find("settings.whoop_disconnect_confirm").waitForExistence(timeout: 15))
        driver.shot("10 disconnect WHOOP")
        driver.tap("settings.whoop_disconnect_confirm")
        XCTAssertTrue(driver.find("alert.ok").waitForExistence(timeout: 60), "this WHOOP can't be reached")
        XCTAssertTrue(driver.message().contains("may still list byobot"), driver.message())
        driver.shot("11 WHOOP disconnected")
        driver.tap("alert.ok")

        driver.tap("settings.whoop", timeout: 30)
        let browsers = [driver.app, XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")]
        let shown = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            browsers.contains { $0.buttons["Continue to WHOOP"].exists }
        }, object: nil)
        wait(for: [shown], timeout: 60)
        driver.shot("12 whoop")
        let close = try XCTUnwrap(browsers.first { $0.buttons["Close"].exists }, "the browser's Close button")
        close.buttons["Close"].tap()
        driver.tap("settings.invite", timeout: 30)
        let invitee = driver.find("invite.name")
        XCTAssertTrue(invitee.waitForExistence(timeout: 10))
        invitee.tap()
        invitee.typeText("guest")
        driver.tap("invite.send")
        XCTAssertTrue(driver.find("invite.link").waitForExistence(timeout: 30), "the link that gives guest a sign-in key")
        driver.shot("13 invited")
        driver.tap("invite.done")

        driver.tap("settings.start_over")
        XCTAssertTrue(driver.find("settings.start_over_confirm").waitForExistence(timeout: 15))
        driver.shot("14 start the server's copy again?")
        driver.tap("settings.start_over_confirm")
        driver.showAnotherFace()
        RunLoop.current.run(until: Date().addingTimeInterval(3))
        driver.tap("settings.start_over")
        driver.tap("settings.start_over_confirm")
        driver.showFace()
        let refilled = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: driver.find("settings.start_over"))
        wait(for: [refilled], timeout: 60)
        driver.shot("15 sent again")

        driver.tap("settings.apps")
        XCTAssertTrue(driver.find("apps.this").waitForExistence(timeout: 30), "this iPhone, among the account's apps")
        driver.shot("16 phones and apps")
        driver.tap("apps.remove.example_coach")
        XCTAssertTrue(driver.find("apps.remove_confirm").waitForExistence(timeout: 15))
        driver.shot("17 remove an app")
        driver.tap("apps.remove_confirm")
        driver.gone("apps.remove.example_coach", timeout: 30)
        driver.app.navigationBars.buttons.firstMatch.tap()

        driver.tap("settings.delete_account")
        let typed = driver.find("delete.name")
        XCTAssertTrue(typed.waitForExistence(timeout: 10))
        XCTAssertFalse(driver.find("delete.confirm").isEnabled, "not before the username is typed")
        typed.tap()
        typed.typeText(account)
        driver.shot("18 delete account")
        driver.app.navigationBars.buttons.firstMatch.tap()

        driver.tap("settings.new_key")
        driver.showFace()
        let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        XCTAssertTrue(safari.buttons["I saved it"].waitForExistence(timeout: 90), "the server's page with a new sign-in key")
        driver.shot("19 new sign-in key")
    }
}
