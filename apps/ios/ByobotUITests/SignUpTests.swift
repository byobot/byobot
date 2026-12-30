// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// Someone new, from the invite they were sent to Today. CI makes the invites, and keeps the mail the server sends.
final class SignUpTests: XCTestCase {
    private var driver: AppDriver!
    private var reduced = false

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    override func tearDownWithError() throws {
        if reduced { try driver.set(.allowMotion) }
    }

    func testAnInviteOnTheClipboardLeadsToToday() throws {
        let invite = try given("BYOBOT_INVITE_GUEST")
        try driver.set(.allowPaste)
        driver.launch("fresh", clipboard: invite)
        driver.shot("60 invited")
        driver.tap("welcome.accept", timeout: 30)
        driver.shot("61 accepted")

        XCTAssertTrue(driver.find("join.username").waitForExistence(timeout: 30), "the turtle left with the invite")
        XCTAssertTrue(driver.waitFor("join.question", label: "username"), "the username page")
        driver.shot("62 pick a username")
        driver.shotAboveKeyboard("62 pick a username, keyboard", field: "join.username", button: "join.continue")
        let username = driver.find("join.username")
        username.tap()
        for letter in "Example" { username.typeText(String(letter)) }
        XCTAssertTrue(driver.find("join.taken").waitForExistence(timeout: 15), "who runs the server has that one")
        XCTAssertFalse(driver.find("join.continue").isEnabled)
        driver.shot("63 taken")
        driver.tap("join.use_like")
        XCTAssertTrue(driver.find("join.free").waitForExistence(timeout: 15), "the one like it")
        driver.write("sam", in: "join.username")
        XCTAssertTrue(driver.find("join.free").waitForExistence(timeout: 15))
        driver.shot("64 free")
        driver.tap("join.continue")

        XCTAssertTrue(driver.find("join.skip").waitForExistence(timeout: 15), "a name is up to you")
        driver.shot("65 what should we call you")
        driver.shotAboveKeyboard("65 what should we call you, keyboard", field: "join.name", button: "join.skip")
        driver.write("Sam", in: "join.name")
        driver.shotAboveKeyboard("65 name filled, keyboard", field: "join.name", button: "join.continue")
        driver.tap("join.continue")

        XCTAssertTrue(driver.waitFor("join.question", label: "Sam"))
        driver.shot("66 email")
        driver.shotAboveKeyboard("66 email, keyboard", field: "join.email", button: "join.continue")
        driver.write("sam@example.com", in: "join.email")
        driver.shot("67 email filled")
        driver.shotAboveKeyboard("67 email filled, keyboard", field: "join.email", button: "join.continue")
        driver.tap("join.continue")

        let shown = driver.find("join.key")
        XCTAssertTrue(shown.waitForExistence(timeout: 15))
        let key = shown.label
        driver.shot("68 key")
        driver.tap("join.save")
        driver.shot("69 key copied")
        driver.tap("join.continue")
        driver.write("not the key", in: "join.fill")
        driver.tap("join.join")
        XCTAssertTrue(driver.find("join.problem").waitForExistence(timeout: 15))
        driver.write(key, in: "join.fill")
        driver.find("join.fill").tap()
        driver.shot("70 fill it in")
        driver.shotAboveKeyboard("70 fill it in, keyboard", field: "join.fill", button: "join.join", secure: true)
        driver.tap("join.join")

        XCTAssertTrue(driver.find("joined.plan").waitForExistence(timeout: 60), "in, with the logbook")
        driver.shot("71 you're in")
        driver.tap("joined.email")
        let code = try mailed(to: "sam@example.com")
        let boxes = driver.find("email.code")
        XCTAssertTrue(boxes.waitForExistence(timeout: 15))
        XCTAssertEqual(boxes.label, "Code")
        XCTAssertNotEqual(boxes.placeholderValue, "Code")
        driver.shot("72 check your email")
        driver.shotAboveKeyboard("72 check your email, keyboard", field: "email.code", button: "email.later")
        boxes.tap()
        boxes.typeText(code)
        driver.gone("email.code", timeout: 30)
        driver.gone("joined.email", timeout: 30)
        driver.tap("joined.ai")
        XCTAssertTrue(driver.find("connect_ai.app.claude").waitForExistence(timeout: 15))
        driver.shot("73 which AI do you use")
        driver.tap("connect_ai.app.claude")
        XCTAssertTrue(driver.find("connect_ai.copy").waitForExistence(timeout: 15))
        XCTAssertTrue(driver.find("connect_ai.open").exists)
        driver.shot("73 connect Claude")
        driver.tap("connect_ai.done")
        driver.tap("joined.plan")
        XCTAssertTrue(driver.waitFor("make.question", label: "Which days"), "straight to the days with no AI")
        XCTAssertTrue(driver.find("make.connect").exists, "still a tap away")
        driver.shot("73 which days do you train")
        driver.tap("make.back")

        XCTAssertTrue(driver.waitFor("today.start", label: "Full body"), "a workout to start on")
        XCTAssertTrue(driver.find("today.make_plan").exists)
        XCTAssertTrue(driver.find("today.sample").exists)
        driver.shot("74 first day")

        driver.openSettings()
        driver.tap("settings.account")
        XCTAssertTrue(driver.waitFor("account.called", label: "Sam"))
        XCTAssertTrue(driver.waitFor("account.email", label: "sam@example.com"))
        driver.shot("75 account")

        driver.launch("fresh", clipboard: invite)
        driver.tap("welcome.accept", timeout: 30)
        XCTAssertTrue(driver.find("alert.ok").waitForExistence(timeout: 30), "it was used")
        XCTAssertTrue(driver.message().contains("used"), driver.message())
        driver.tap("alert.ok")
        XCTAssertTrue(driver.find("welcome.sign_in").isEnabled)
    }

    func testWithoutAYesToPasteTheInviteIsPastedOnItsPage() throws {
        let invite = try given("BYOBOT_INVITE_LATER")
        try driver.set(.refusePaste)
        driver.launch("fresh", dark: true, clipboard: invite)
        driver.tap("welcome.accept", timeout: 30)
        XCTAssertTrue(driver.find("open_invite.own_server").waitForExistence(timeout: 15))
        driver.shot("80 open your invite")
        driver.tap("open_invite.paste")
        XCTAssertTrue(driver.find("join.username").waitForExistence(timeout: 30), "a tap on Paste is a yes")
        driver.write("riley", in: "join.username")
        XCTAssertTrue(driver.find("join.free").waitForExistence(timeout: 15))
        driver.shot("81 free, dark")
        driver.shotAboveKeyboard("81 free, dark, keyboard", field: "join.username", button: "join.continue")
        driver.tap("join.continue")
        driver.tap("join.skip")
        XCTAssertTrue(driver.find("join.email").waitForExistence(timeout: 15), "with no name")
        driver.shot("82 email with no name")
        driver.shotAboveKeyboard("82 email with no name, keyboard", field: "join.email", button: "join.continue")
        for _ in 0..<3 { driver.tap("join.back") }
        XCTAssertTrue(driver.find("welcome.sign_in").waitForExistence(timeout: 15), "nobody joined")
    }

    func testALinkToSomewhereElseIsNoInvite() throws {
        try driver.set(.allowPaste)
        driver.launch("fresh", clipboard: "https://example.com/")
        driver.tap("welcome.accept", timeout: 30)
        XCTAssertTrue(driver.find("open_invite.own_server").waitForExistence(timeout: 15))
        driver.tap("open_invite.paste")
        XCTAssertTrue(driver.find("open_invite.problem").waitForExistence(timeout: 15))
        driver.tap("open_invite.own_server")
        XCTAssertTrue(driver.find("sign_in.address").waitForExistence(timeout: 15))
        driver.shot("83 your own server")
    }

    func testUnderReduceMotionTheTurtleStandsStill() throws {
        let invite = try given("BYOBOT_INVITE_LATER")
        driver.launch("fresh")
        XCTAssertTrue(driver.find("welcome.invite").waitForExistence(timeout: 30))
        XCTAssertFalse(try standsStill(story()), "a day goes by")

        reduced = true
        try driver.set(.reduceMotion)
        try driver.set(.allowPaste)
        driver.launch("fresh", clipboard: invite)
        XCTAssertTrue(driver.find("welcome.accept").waitForExistence(timeout: 30))
        XCTAssertTrue(try standsStill(story()))
        driver.shot("85 first screen, standing still")
        driver.tap("welcome.accept")
        XCTAssertTrue(driver.find("join.username").waitForExistence(timeout: 30), "it leaves at once")
        XCTAssertTrue(driver.waitFor("join.question", label: "username"), "the username page")
        XCTAssertTrue(try standsStill(CGRect(x: 0, y: 80, width: driver.app.frame.width, height: 240)))
        driver.shot("86 pick a username, standing still")
        driver.shotAboveKeyboard("86 pick a username, standing still, keyboard", field: "join.username",
                                 button: "join.continue")
        driver.tap("join.back")
        XCTAssertTrue(driver.find("welcome.sign_in").waitForExistence(timeout: 15))
    }

    /// The first screen's story, under the clock and above byobot's name.
    private func story() -> CGRect {
        let name = driver.app.descendants(matching: .any).matching(NSPredicate(format: "label == 'byobot'")).firstMatch
        return CGRect(x: 0, y: 100, width: driver.app.frame.width, height: name.frame.minY - 100)
    }

    /// Whether the turtle's picture in `place` is the same three seconds after it's drawn.
    private func standsStill(_ place: CGRect) throws -> Bool {
        let deadline = Date().addingTimeInterval(30)
        while try Pixels(place).isPlain, Date() < deadline { RunLoop.current.run(until: Date().addingTimeInterval(0.5)) }
        XCTAssertFalse(try Pixels(place).isPlain, "it's drawn")
        RunLoop.current.run(until: Date().addingTimeInterval(1))
        let first = try Pixels(place)
        RunLoop.current.run(until: Date().addingTimeInterval(3))
        return try Pixels(place) == first
    }

    private func given(_ name: String) throws -> String {
        try XCTUnwrap(ProcessInfo.processInfo.environment[name], name)
    }

    /// The code in the newest mail to `address`.
    private func mailed(to address: String) throws -> String {
        let file = try given("BYOBOT_MAIL")
        let deadline = Date().addingTimeInterval(30)
        while Date() < deadline {
            let mails = ((try? String(contentsOfFile: file, encoding: .utf8)) ?? "").components(separatedBy: "\u{c}")
            if let mail = mails.last(where: { $0.contains("To: \(address)") }),
               let code = mail.range(of: "(?<=Subject: )[0-9]{6}(?= )", options: .regularExpression) {
                return String(mail[code])
            }
            RunLoop.current.run(until: Date().addingTimeInterval(1))
        }
        XCTFail("no mail to \(address)")
        return ""
    }
}
