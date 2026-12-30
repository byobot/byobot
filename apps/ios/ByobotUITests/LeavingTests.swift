// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// Someone whose server loses its copy of their logbook, whose other phone then erases a gym twice, and who last deletes
/// their account. CI breaks the copy, plays the other phone and checks the server has nothing of theirs left.
final class LeavingTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testAPhoneRestoresTheServerAnEraseWaitsForAYesAndDeletingTheAccountLeavesNothing() throws {
        driver.enrollFace()
        driver.launch("fresh")
        try driver.signIn(as: "leaver", key: "BYOBOT_LEAVER_KEY")
        driver.openSettings(timeout: 60)
        driver.tap("settings.account")

        sync(until: "account.restore", "the server's copy broke")
        driver.shot("48 the server's copy broke")
        driver.showAnotherFace(after: restore)
        RunLoop.current.run(until: Date().addingTimeInterval(3))
        driver.showFace(after: restore)
        driver.gone("account.restore", timeout: 60)
        driver.shot("49 restored from this phone")

        sync(until: "erase.later", "the app asks before it erases the gym")
        driver.shot("50 the server erased a gym")
        driver.tap("erase.later")
        driver.back(from: "Account")
        driver.closeSettings()
        driver.openSettings()
        XCTAssertTrue(driver.find("settings.erasing").waitForExistence(timeout: 15), "the first thing in Settings")
        driver.shot("51 the erase waits")
        driver.showFace {
            driver.tap("settings.erasing")
            driver.tap("erase.restore")
        }
        XCTAssertTrue(driver.find("restore.leaving").waitForExistence(timeout: 30), "the erase would go")
        driver.shot("51 restore without the erase")
        driver.showFace { driver.tap("restore.leaving") }
        driver.gone("settings.erasing", timeout: 30)

        driver.tap("settings.account")
        sync(until: "erase.confirm", "the gym was back on the server, and is erased again")
        driver.tap("erase.confirm")
        driver.gone("erase.confirm", timeout: 30)

        driver.tap("account.delete")
        let typed = driver.find("delete.name")
        XCTAssertTrue(typed.waitForExistence(timeout: 10))
        XCTAssertFalse(driver.find("delete.confirm").isEnabled, "not before the username is typed")
        typed.tap()
        typed.typeText("leaver")
        driver.shot("52 delete account")
        driver.showFace { driver.tap("delete.confirm") }
        XCTAssertTrue(driver.find("welcome.sign_in").waitForExistence(timeout: 60), "signed out, with nothing left here")
        driver.shot("53 account deleted")
    }

    private func sync(until id: String, _ what: String) {
        for _ in 0..<18 where !driver.find(id).waitForExistence(timeout: 5) { driver.tap("account.sync") }
        XCTAssertTrue(driver.find(id).exists, what)
    }

    private func restore() {
        driver.tap("account.restore")
        XCTAssertTrue(driver.find("account.restore_confirm").waitForExistence(timeout: 15))
        driver.shot("48 restore from this phone?")
        driver.tap("account.restore_confirm")
    }
}
