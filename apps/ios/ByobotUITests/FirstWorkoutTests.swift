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
        driver.enrollFace()
        driver.launch("fresh")

        try driver.signIn(as: "example", key: "BYOBOT_KEY")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 60), "today's workout, from the server's plan")
        let calves = driver.app.descendants(matching: .any)
            .matching(identifier: "today.plan_line.machine_standing_calf_raise")
        XCTAssertEqual(calves.count, 1, "one line for sets planned apart")
        XCTAssertTrue(calves.firstMatch.label.contains("10, 8, 6"), calves.firstMatch.label)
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
        let syncing = Date().addingTimeInterval(12)
        while Date() < syncing {
            driver.app.swipeUp(velocity: .slow)
            driver.app.swipeDown(velocity: .slow)
        }
        let pages = driver.first("workout.pages").identifier
        XCTAssertTrue(pages.hasSuffix(".0"), "pages drawn again while they moved, with a sync every 5 seconds: \(pages)")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Front Squat"))
        driver.tapShowing("workout.log_set")
        driver.tapShowing("workout.effort.solid")
        driver.shot("5 set logged")
        if driver.find("workout.rest_skip").waitForExistence(timeout: 10) { driver.tap("workout.rest_skip") }
        driver.page(to: "workout.finish")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        XCTAssertTrue(driver.find("save_changes.question").waitForExistence(timeout: 10), "the agent changed the workout")
        driver.saveChangesSheetFits()
        driver.shot("6 keep the changes?")
        driver.tap("save_changes.once")
        XCTAssertTrue(driver.find("settings.open").waitForExistence(timeout: 10), "back on Today")
        driver.shot("7 finished")

        try planWithTheAgent()

        driver.openSettings()
        XCTAssertTrue(driver.waitFor("settings.ai", label: "Example coach"), driver.find("settings.ai").label)
        driver.shot("8 settings")
        driver.tap("settings.health")
        let goes = driver.scroll(to: "health.goes")
        XCTAssertTrue(goes.label.contains("go to your server"), goes.label)
        driver.shot("8 where Health data goes")
        driver.back(from: "Apple Health")
        driver.tap("settings.account")
        let sync = driver.find("account.sync")
        driver.tap("account.sync")
        let synced = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: sync)
        wait(for: [synced], timeout: 60)
        XCTAssertTrue(driver.waitFor("account.username", label: "example"))
        noAddress()
        driver.shot("9 sent")

        driver.back(from: "Account")
        driver.tap("settings.whoop", timeout: 30)
        driver.tap("whoop.disconnect", timeout: 30)
        XCTAssertTrue(driver.find("whoop.disconnect_confirm").waitForExistence(timeout: 15))
        driver.shot("10 disconnect WHOOP")
        driver.tap("whoop.disconnect_confirm")
        XCTAssertTrue(driver.find("alert.ok").waitForExistence(timeout: 60), "this WHOOP can't be reached")
        XCTAssertTrue(driver.message().contains("may still list byobot"), driver.message())
        driver.shot("11 WHOOP disconnected")
        driver.tap("alert.ok")

        driver.tap("whoop.connect", timeout: 30)
        let browsers = [driver.app, XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")]
        let shown = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            browsers.contains { $0.buttons["Continue to WHOOP"].exists }
        }, object: nil)
        wait(for: [shown], timeout: 60)
        driver.shot("12 whoop")
        let close = try XCTUnwrap(browsers.first { $0.buttons["Close"].exists }, "the browser's Close button")
        close.buttons["Close"].tap()
        driver.back(from: "WHOOP")

        driver.tap("settings.account", timeout: 30)
        try inviteSomeone()

        driver.tap("account.rename_server", timeout: 30)
        let name = driver.app.alerts.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 15))
        name.tap()
        name.typeText("Example home")
        driver.shot("13 rename the server")
        driver.tap("account.rename_server_confirm")
        XCTAssertTrue(driver.waitFor("account.rename_server", label: "Example home", timeout: 30))
        driver.shot("13 server renamed")

        driver.showAnotherFace(after: startOver)
        RunLoop.current.run(until: Date().addingTimeInterval(3))
        driver.showFace(after: startOver)
        let refilled = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: driver.find("account.start_over"))
        wait(for: [refilled], timeout: 60)
        driver.shot("15 sent again")

        driver.back(from: "Account")
        XCTAssertTrue(driver.waitFor("settings.account", label: "example"), "the username")
        noAddress()
        driver.shot("16 settings with your username")
        driver.tap("settings.apps")
        XCTAssertTrue(driver.find("apps.this").waitForExistence(timeout: 30), "this iPhone, among the account's apps")
        noAddress()
        driver.shot("16 phones and apps")
        driver.tap("apps.remove.example_coach")
        XCTAssertTrue(driver.find("apps.remove_confirm").waitForExistence(timeout: 15))
        driver.shot("17 remove an app")
        driver.tap("apps.remove_confirm")
        driver.gone("apps.remove.example_coach", timeout: 30)
        driver.back(from: "Phones and apps")

        driver.tap("settings.account")
        driver.showFace { driver.tap("account.new_key") }
        let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        XCTAssertTrue(safari.buttons["I saved it"].waitForExistence(timeout: 90), "the server's page with a new sign-in key")
        driver.shot("18 new sign-in key")
    }

    /// The message goes to the agent, and the plan it writes shows up by itself.
    private func planWithTheAgent() throws {
        driver.openTab("plan")
        driver.tap("plan.plans")
        driver.tap("plans.new")
        XCTAssertTrue(driver.waitFor("make.question", label: "with Example coach"), driver.find("make.question").label)
        driver.shot("7 make a plan with your AI")
        driver.tap("make.myself")
        XCTAssertTrue(driver.waitFor("make.with_ai", label: "Make it with Example coach instead"))
        driver.tap("make.with_ai")
        XCTAssertTrue(driver.waitFor("make.question", label: "Paste it in Example coach"))
        driver.shot("7 waiting for the plan")
        try driver.set(.agentPlans)
        XCTAssertTrue(driver.waitFor("plan.name", label: "Coached plan", timeout: 60))
        XCTAssertTrue(driver.find("plan.start").exists)
        driver.shot("7 the plan arrives")
        driver.tap("make.back")
        XCTAssertTrue(driver.find("plans.plan.coached_plan").waitForExistence(timeout: 15), "it stays in your plans")
        driver.app.navigationBars.buttons.firstMatch.tap()
        driver.openTab("today")
    }

    /// CI made two invites already. One that's copied waits with them until it's cancelled, and one that's never sent
    /// doesn't wait at all.
    private func inviteSomeone() throws {
        driver.tap("account.invite", timeout: 30)
        waiting(2)
        try inviteCard()
        driver.launch(dark: true)
        driver.openSettings(timeout: 60)
        driver.tap("settings.account")
        driver.tap("account.invite", timeout: 30)
        waiting(2)
        try inviteCard(dark: true)
        driver.tap("invite.copy")
        waiting(3)
        driver.shot("13 invite copied")
        driver.tap("invite.cancel")
        waiting(2)
        driver.tap("invite.send")
        let sheet = driver.app.otherElements["ActivityListView"]
        XCTAssertTrue(sheet.waitForExistence(timeout: 30), "the share sheet")
        driver.shot("13 send invite")
        let top = driver.app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08))
        for _ in 0..<3 where sheet.exists {
            top.tap()
            RunLoop.current.run(until: Date().addingTimeInterval(2))
        }
        XCTAssertFalse(sheet.exists, "closed without sending")
        waiting(2)
        driver.back(from: "Invite someone")
    }

    /// The card's picture is the turtle and its invite in the mascot's colors on ink, with nothing behind them, and an
    /// outline holds the card together.
    private func inviteCard(dark: Bool = false) throws {
        RunLoop.current.run(until: Date().addingTimeInterval(3))
        let title = driver.find("invite.copy").frame.midY
        let card = CGRect(x: 20, y: title - 232, width: driver.app.frame.width - 40, height: 264)
        let picture = try Pixels(CGRect(x: card.minX + 24, y: card.minY + 2, width: card.width - 48, height: 196))
        let ink = picture.share(of: 0x18191E)
        let mascot = picture.share(of: 0x18191E, 0xEE2784, 0xEE5AA8, 0xCFD5E1, 0xBAC1CE, 0xFFFFFF)
        let edge = CGRect(x: card.minX, y: card.minY + 60, width: 1, height: 100)
        let outline = try Pixels(edge), page = try Pixels(edge.offsetBy(dx: -10, dy: 0))
        driver.shot("13 invite someone, \(dark ? "dark" : "light"): \(Int(100 * ink))% ink, \(Int(100 * mascot))% the "
            + "mascot's colors, outline \(outline.color) on \(page.color)")
        XCTAssertGreaterThan(ink, 0.8, "the picture is mostly ink")
        XCTAssertGreaterThan(mascot, 0.99, "nothing is behind the turtle")
        XCTAssertGreaterThan(outline.share(of: dark ? 0x2E3038 : 0xE3E5EA), 0.99, "the card has an outline")
    }

    private func waiting(_ count: Int, file: StaticString = #filePath, line: UInt = #line) {
        let invites = driver.app.buttons.matching(identifier: "invite.cancel")
        let there = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in invites.count == count }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [there], timeout: 30), .completed, "\(invites.count) wait, not \(count)", file: file, line: line)
    }

    private var address: XCUIElementQuery {
        driver.app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'localhost'"))
    }

    private func noAddress(file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertFalse(address.firstMatch.exists, "the server's address", file: file, line: line)
    }

    private func startOver() {
        driver.tap("account.start_over")
        XCTAssertTrue(driver.find("account.start_over_confirm").waitForExistence(timeout: 15))
        driver.shot("14 start the server's copy again?")
        driver.tap("account.start_over_confirm")
    }
}
