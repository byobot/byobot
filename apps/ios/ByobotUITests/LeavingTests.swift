// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// Someone whose other phone erases a gym, and who then deletes their account. CI plays the other phone and checks the
/// server has nothing of theirs left.
final class LeavingTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testAnEraseWaitsForAYesAndDeletingTheAccountLeavesNothing() throws {
        driver.enrollFace()
        driver.launch("fresh")
        try driver.signIn(as: "leaver", key: "BYOBOT_LEAVER_KEY")
        driver.openSettings(timeout: 60)
        driver.tap("settings.account")

        for _ in 0..<12 where !driver.find("erase.later").waitForExistence(timeout: 5) { driver.tap("account.sync") }
        XCTAssertTrue(driver.find("erase.later").exists, "the app asks before it erases the gym")
        driver.shot("50 the server erased a gym")
        driver.tap("erase.later")
        driver.back(from: "Account")
        driver.scroll(to: "settings.erasing")
        driver.shot("51 the erase waits")
        driver.tap("settings.erasing")
        driver.tap("erase.confirm")
        driver.gone("settings.erasing", timeout: 30)

        driver.tap("settings.account")
        driver.tap("account.delete")
        let typed = driver.find("delete.name")
        XCTAssertTrue(typed.waitForExistence(timeout: 10))
        XCTAssertFalse(driver.find("delete.confirm").isEnabled, "not before the username is typed")
        typed.tap()
        typed.typeText("leaver")
        driver.shot("52 delete account")
        driver.showFace { driver.tap("delete.confirm") }
        XCTAssertTrue(driver.find("sign_in.address").waitForExistence(timeout: 60), "signed out, with nothing left here")
        driver.shot("53 account deleted")
    }
}
