// Copyright The byobot Authors. Licensed under Apache-2.0.

import notify
import UIKit
import XCTest

/// `feature_map.json`, for the launch arguments the debug app accepts and each tab's title.
struct FeatureMap: Decodable {
    var launch: [String: String]
    var tabs: [String: String]

    static func load() throws -> FeatureMap {
        let bundle = Bundle(for: AppDriver.self)
        let url = try XCTUnwrap(bundle.url(forResource: "feature_map", withExtension: "json"),
                                "feature_map.json is not in the test bundle")
        return try JSONDecoder().decode(FeatureMap.self, from: Data(contentsOf: url))
    }
}

/// Drives the app the way the feature map describes it: finds screens by the identifiers in AccessibilityId and
/// keeps a screenshot of each step.
final class AppDriver: NSObject {
    let app = XCUIApplication()
    let test: XCTestCase
    let map: FeatureMap

    init(_ test: XCTestCase) throws {
        self.test = test
        map = try FeatureMap.load()
    }

    /// Each name is a key of the map's `launch` object: fresh, sample, unplanned, started, conflict or strap. `dark` opens it in dark mode, and `clipboard` is
    /// what was copied before.
    func launch(_ names: String..., dark: Bool = false, clipboard: String? = nil, file: StaticString = #filePath,
                line: UInt = #line) {
        UIPasteboard.general.items = []
        if let clipboard { UIPasteboard.general.string = clipboard }
        let arguments = names.compactMap { map.launch[$0] }
        XCTAssertEqual(arguments.count, names.count, "\(names)", file: file, line: line)
        app.launchArguments = arguments + (dark ? ["-appearance", "dark"] : [])
        app.launch()
    }

    /// Sign in to the server in `BYOBOT_SERVER` with the sign-in key in the environment as `key`.
    func signIn(as account: String, key: String) throws {
        let env = ProcessInfo.processInfo.environment
        let server = try XCTUnwrap(env["BYOBOT_SERVER"], "the server's address")
        let key = try XCTUnwrap(env[key], "\(account)'s sign-in key")
        tap("welcome.sign_in", timeout: 30)
        write(server, in: "sign_in.address")
        write(account, in: "sign_in.username")
        write(key, in: "sign_in.key")
        shot("1 sign in")
        tap("sign_in.button")
    }

    /// Type `text` into the field with `id`, in place of what's there.
    func write(_ text: String, in id: String, file: StaticString = #filePath, line: UInt = #line) {
        let field = find(id)
        XCTAssertTrue(field.waitForExistence(timeout: 15), id, file: file, line: line)
        field.tap()
        if let there = field.value as? String, there != field.placeholderValue {
            field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: there.count))
        }
        field.typeText(text)
    }

    /// What a person sets on their iPhone or has their agent do, and a test can't. iOS 27's simulator never asks whether
    /// an app may paste, so the answer is one of them.
    enum Setting: String {
        case reduceMotion = "reduce_motion", allowMotion = "allow_motion"
        case allowPaste = "allow_paste", refusePaste = "refuse_paste"
        /// The agent writes a plan, as when you asked it to.
        case agentPlans = "agent_plans"
    }

    /// Have CI set it, for what's launched after: it does what the file asks and answers there.
    func set(_ setting: Setting, file: StaticString = #filePath, line: UInt = #line) throws {
        let asked = try XCTUnwrap(ProcessInfo.processInfo.environment["BYOBOT_SETTING"], "where to ask")
        try setting.rawValue.write(toFile: asked, atomically: true, encoding: .utf8)
        let deadline = Date().addingTimeInterval(60)
        while Date() < deadline, (try? String(contentsOfFile: asked, encoding: .utf8)) != "done\n" {
            RunLoop.current.run(until: Date().addingTimeInterval(0.5))
        }
        XCTAssertEqual(try String(contentsOfFile: asked, encoding: .utf8), "done\n", setting.rawValue, file: file, line: line)
    }

    func find(_ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@", id)).firstMatch
    }

    /// Whether the element with `id` comes to have `text` in its label.
    func waitFor(_ id: String, label text: String, timeout: TimeInterval = 15) -> Bool {
        let says = NSPredicate(format: "label CONTAINS[c] %@", text)
        return XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: says, object: find(id))], timeout: timeout) == .completed
    }

    func tap(_ id: String, timeout: TimeInterval = 15, file: StaticString = #filePath, line: UInt = #line) {
        scroll(to: id, timeout: timeout, file: file, line: line).tap()
    }

    /// Swipe the row that holds `element` to its actions, across the screen however narrow the element is.
    func swipeRowLeft(at element: XCUIElement) {
        let start = app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: app.frame.width * 0.75, dy: element.frame.midY))
        start.press(forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: -app.frame.width / 2, dy: 0)))
    }

    /// The first element whose identifier starts with `prefix`, as when the rest is a weekday.
    func first(_ prefix: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH %@", prefix)).firstMatch
    }

    /// The element with `id`, after scrolling to it: down the page, then back up.
    @discardableResult
    func scroll(to id: String, timeout: TimeInterval = 15, file: StaticString = #filePath,
                line: UInt = #line) -> XCUIElement {
        let element = find(id)
        if !element.waitForExistence(timeout: 2) {
            for _ in 0..<6 where !element.exists { app.swipeUp() }
        }
        XCTAssertTrue(element.waitForExistence(timeout: timeout), id, file: file, line: line)
        for _ in 0..<6 where !element.isHittable { app.swipeUp() }
        for _ in 0..<12 where !element.isHittable { app.swipeDown() }
        return element
    }

    /// Give the simulator a face to know, before the app launches.
    func enrollFace() {
        let name = "com.apple.BiometricKit.enrollmentChanged"
        var token = NOTIFY_TOKEN_INVALID
        notify_register_check(name, &token)
        notify_set_state(token, 1)
        notify_post(name)
    }

    /// Show Face ID that face once `press` makes it ask, and see that the app did what it was for.
    func showFace(file: StaticString = #filePath, line: UInt = #line, after press: () -> Void) {
        face("match", file: file, line: line, after: press)
        RunLoop.current.run(until: Date().addingTimeInterval(5))
        XCTAssertFalse(find("alert.ok").exists, message(), file: file, line: line)
    }

    /// Show Face ID another face once `press` makes it ask, and cancel when iOS offers another try.
    func showAnotherFace(file: StaticString = #filePath, line: UInt = #line, after press: () -> Void) {
        face("nomatch", file: file, line: line, after: press)
        let cancel = Self.system.buttons["com.apple.localauthentication.ax.authentication.button.cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 15), "iOS says it's another face", file: file, line: line)
        cancel.tap()
    }

    private static let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// iOS gives up on Face ID when its prompt takes more than 5 seconds to appear, as the first one can on a busy
    /// simulator. The app must then say that nothing changed, and `press` works the next time.
    private func face(_ which: String, file: StaticString, line: UInt, after press: () -> Void) {
        let asks = Self.system.staticTexts["Face ID"].firstMatch
        let gaveUp = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "nothing changed")).firstMatch
        press()
        let deadline = Date().addingTimeInterval(30)
        while !asks.exists, !gaveUp.exists, Date() < deadline { RunLoop.current.run(until: Date().addingTimeInterval(0.5)) }
        if !asks.exists, gaveUp.exists {
            shot("Face ID never asked")
            if find("alert.ok").exists { tap("alert.ok") }
            press()
        }
        XCTAssertTrue(asks.waitForExistence(timeout: 30), "Face ID asks", file: file, line: line)
        RunLoop.current.run(until: Date().addingTimeInterval(1))
        notify_post("com.apple.BiometricKit_Sim.pearl.\(which)")
    }

    /// What the app's alert says. SwiftUI drops an identifier on an alert's text, so only its button has one.
    func message() -> String {
        app.alerts.staticTexts.allElementsBoundByIndex.map(\.label).joined(separator: ": ")
    }

    /// `name` is a key of the map's `tabs` object: today, week, plan or progress.
    func openTab(_ name: String, timeout: TimeInterval = 30, file: StaticString = #filePath, line: UInt = #line) {
        let title = map.tabs[name] ?? name
        let element = app.tabBars.buttons[title]
        XCTAssertTrue(element.waitForExistence(timeout: timeout), title, file: file, line: line)
        element.tap()
    }

    /// The gear at the top right of the tab that's showing.
    func openSettings(timeout: TimeInterval = 30, file: StaticString = #filePath, line: UInt = #line) {
        tap("settings.open", timeout: timeout, file: file, line: line)
    }

    /// Settings' back button, to the tab it opened from.
    func closeSettings() {
        back(from: "Settings")
    }

    /// The back button of the page with this title.
    func back(from title: String, file: StaticString = #filePath, line: UInt = #line) {
        let button = app.navigationBars[title].buttons.firstMatch
        XCTAssertTrue(button.waitForExistence(timeout: 15), title, file: file, line: line)
        button.tap()
    }

    func shot(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        test.add(shot)
    }

    /// The keyboard is up, and the question, the field and the button sit above it.
    /// A secure field leaves the keyboard out of screenshots, so `secure` skips the key pixels.
    func shotAboveKeyboard(_ name: String, field: String, button: String, secure: Bool = false,
                           file: StaticString = #filePath, line: UInt = #line) {
        let answer = find(field)
        XCTAssertTrue(answer.waitForExistence(timeout: 5), field, file: file, line: line)
        let keyboard = app.keyboards.element
        if !keyboardDrawn(keyboard) { answer.tap() }
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5), "keyboard", file: file, line: line)
        let deadline = Date().addingTimeInterval(5)
        while !keyboardDrawn(keyboard), Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.1))
        }
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        if !keyboardDrawn(keyboard) { answer.tap() }
        XCTAssertTrue(keyboardDrawn(keyboard), "keyboard drawn", file: file, line: line)
        let question = find("join.question")
        let go = find(button)
        XCTAssertTrue(question.waitForExistence(timeout: 5), "join.question", file: file, line: line)
        XCTAssertTrue(answer.waitForExistence(timeout: 5), field, file: file, line: line)
        XCTAssertTrue(go.waitForExistence(timeout: 5), button, file: file, line: line)
        XCTAssertTrue(go.isHittable, "\(button) is hittable", file: file, line: line)
        XCTAssertGreaterThan(question.frame.minY, 44, "\(name) question under the status bar", file: file, line: line)
        let sheet = find("email.later").exists
        let behind: CGRect
        if sheet {
            let bar = find("email.later")
            let skyX = min(bar.frame.maxX + 24, app.frame.width - 80)
            behind = CGRect(x: skyX, y: bar.frame.midY - 8, width: 48, height: 16)
        } else {
            behind = CGRect(x: 120, y: 24, width: 48, height: 16)
        }
        XCTAssertFalse((try? Pixels(behind).isPlain) ?? true, "sky under the status bar", file: file, line: line)
        let floor = questionFloor(sheet: sheet)
        XCTAssertGreaterThanOrEqual(question.frame.minY, floor, "question under the trail", file: file, line: line)
        XCTAssertLessThanOrEqual(go.frame.maxY, keyboard.frame.minY + 1, "\(button) under the keyboard", file: file,
                                 line: line)
        XCTAssertLessThanOrEqual(answer.frame.maxY, keyboard.frame.minY + 1, "\(field) under the keyboard", file: file,
                                 line: line)
        if sheet {
            for id in ["email.again", "email.change"] where find(id).exists {
                XCTAssertLessThanOrEqual(find(id).frame.maxY, keyboard.frame.minY + 1, "\(id) under the keyboard",
                                         file: file, line: line)
            }
        }
        if !secure {
            let keys = CGRect(x: 24, y: keyboard.frame.minY + 24, width: app.frame.width - 48, height: 72)
            let drawn = Date().addingTimeInterval(5)
            while (try? Pixels(keys).isPlain) ?? true, Date() < drawn {
                answer.tap()
                RunLoop.current.run(until: Date().addingTimeInterval(0.2))
            }
            XCTAssertFalse((try? Pixels(keys).isPlain) ?? true, "keyboard keys", file: file, line: line)
        }
        shot(name)
    }

    private func keyboardDrawn(_ keyboard: XCUIElement) -> Bool {
        keyboard.exists && keyboard.frame.height > 200 && keyboard.frame.minY < app.frame.maxY - 1
    }

    private func questionFloor(sheet: Bool) -> CGFloat {
        let width = app.frame.width
        let height = app.frame.height
        let small = height < 700
        let inset: CGFloat = small ? 20 : 59
        let preferred: CGFloat = small ? 4 : 6
        let room = height - (small ? 260 : 336) - (small ? 236 : 260)
        let columns: CGFloat = 102
        let rows: CGFloat = 40
        func sky(_ cell: CGFloat) -> CGFloat {
            ((inset + cell) / cell).rounded(.up) * cell
        }
        func visible(_ cell: CGFloat) -> CGFloat {
            let cropped = (columns - 8) * cell
            let skip: CGFloat = columns * cell > width && cropped >= width ? 8 : 0
            return (columns - skip) * cell
        }
        var cell = preferred
        while cell > 3, sky(cell) + rows * cell > room { cell -= 1 }
        while visible(cell) < width { cell += 1 }
        let band = sky(cell) + rows * cell
        if sheet {
            let later = find("email.later")
            return later.frame.maxY + rows * cell
        }
        return band
    }

    /// What's on screen, for CI to print when the run fails.
    private func hierarchy() {
        let tree = XCTAttachment(string: app.debugDescription)
        tree.name = "App UI hierarchy"
        tree.lifetime = .keepAlways
        test.add(tree)
    }

    /// The element with `id` on screen, once its middle is and it holds still, since a page still coming in has nowhere to
    /// tap. A workout's pages each hold their own, and only one page shows at a time.
    func showing(_ id: String, label: String? = nil, timeout: TimeInterval = 15) -> XCUIElement? {
        let query = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@", id))
        let deadline = Date().addingTimeInterval(timeout)
        repeat {
            let hit = query.allElementsBoundByIndex.first { element in
                guard element.exists else { return false }
                let frame = element.frame
                guard app.frame.contains(CGPoint(x: frame.midX, y: frame.midY)) else { return false }
                RunLoop.current.run(until: Date().addingTimeInterval(0.1))
                return element.exists && element.frame == frame && element.isHittable
                    && (label.map { element.label == $0 } ?? true)
            }
            if let hit { return hit }
            RunLoop.current.run(until: Date().addingTimeInterval(0.5))
        } while Date() < deadline
        if timeout > 5 { hierarchy() }
        return nil
    }

    func tapShowing(_ id: String, timeout: TimeInterval = 15, file: StaticString = #filePath, line: UInt = #line) {
        let element = showing(id, timeout: timeout)
        XCTAssertNotNil(element, id, file: file, line: line)
        element?.tap()
    }

    /// The page `title` fills the pager: its title sits fully below the overview button, and `next` is not peeking in.
    func assertPageFilled(_ title: String, then next: String, id: String = "workout.page_title",
                          file: StaticString = #filePath, line: UInt = #line) {
        let heading = showing("workout.page_title", label: title)
        XCTAssertNotNil(heading, title, file: file, line: line)
        let bar = find("workout.overview")
        XCTAssertTrue(bar.waitForExistence(timeout: 5), "workout.overview", file: file, line: line)
        if let heading {
            XCTAssertGreaterThanOrEqual(heading.frame.minY, bar.frame.maxY - 1,
                                        "\(title) clipped under the top bar: \(heading.frame), \(bar.frame)",
                                        file: file, line: line)
            XCTAssertTrue(app.frame.contains(heading.frame), "\(title) title off screen: \(heading.frame)",
                          file: file, line: line)
        }
        let nextButton = find("workout.next")
        let pagerBottom = nextButton.exists ? nextButton.frame.minY : app.frame.maxY
        let viewport = CGRect(x: app.frame.minX, y: bar.frame.maxY, width: app.frame.width,
                              height: max(0, pagerBottom - bar.frame.maxY))
        let others = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@", id))
        for other in others.allElementsBoundByIndex where other.exists && (id != "workout.page_title" || other.label == next) {
            XCTAssertFalse(other.frame.intersects(viewport),
                           "\(next) peeking into \(title): \(other.frame) in \(viewport)", file: file, line: line)
        }
    }

    /// Where the top of the element with `id` comes to rest on screen, or NaN, which equals nothing, when it isn't on it.
    func restingTop(_ id: String, label: String? = nil) -> CGFloat {
        var last = CGFloat.nan
        for _ in 0..<10 {
            guard let top = showing(id, label: label, timeout: 5)?.frame.minY else { return .nan }
            if top == last { return top }
            last = top
            RunLoop.current.run(until: Date().addingTimeInterval(0.5))
        }
        return last
    }

    /// Swipe the workout's pages up until `id` is on screen.
    func page(to id: String, file: StaticString = #filePath, line: UInt = #line) {
        for _ in 0..<8 where showing(id, timeout: 1) == nil { app.swipeUp() }
        XCTAssertNotNil(showing(id, timeout: 5), id, file: file, line: line)
    }

    func gone(_ id: String, timeout: TimeInterval = 15) {
        let exp = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: find(id))
        test.wait(for: [exp], timeout: timeout)
    }

    /// The sheet hugs its words and buttons, with matching space above its title and below its buttons.
    func assertSheetFits(_ id: String, title: String, text: String, button: String, file: StaticString = #filePath,
                         line: UInt = #line) {
        let ids = [id, title, text, button]
        for id in ids {
            XCTAssertTrue(find(id).waitForExistence(timeout: 10), id, file: file, line: line)
        }
        let frames = ids.map { find($0).frame }
        XCTAssertLessThan(frames[3].minY - frames[2].maxY, 40, "\(text) sits close to its buttons", file: file, line: line)
        let top = frames[1].minY - frames[0].minY
        let bottom = frames[0].maxY - frames[3].maxY
        XCTAssertGreaterThan(top, 8, "\(id) cuts off what it holds", file: file, line: line)
        XCTAssertEqual(top, bottom, accuracy: 8, "\(id)'s top and bottom margins: \(top), \(bottom)", file: file,
                       line: line)
    }

    /// The keypad's sheet is one color from above its title to below its last row of keys, not the page behind it.
    func assertKeypadIsWhole(file: StaticString = #filePath, line: UInt = #line) throws {
        XCTAssertFalse(restingTop("keypad.key.0").isNaN, "the keypad shows", file: file, line: line)
        let (one, zero, cancel) = (find("keypad.key.1").frame, find("keypad.key.0").frame, find("keypad.cancel").frame)
        let strip = { (y: CGFloat) in CGRect(x: one.minX + 24, y: y, width: one.width - 48, height: 4) }
        let between = try Pixels(strip(one.maxY + 2))
        XCTAssertTrue(between.isPlain, "between two rows", file: file, line: line)
        XCTAssertEqual(try Pixels(strip(cancel.midY - 48)), between, "above the title", file: file, line: line)
        XCTAssertEqual(try Pixels(strip(zero.maxY + 6)), between, "under the last row", file: file, line: line)
    }

    func saveChangesSheetFits(file: StaticString = #filePath, line: UInt = #line) {
        let items = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH %@", "save_changes.item."))
        XCTAssertTrue(items.firstMatch.waitForExistence(timeout: 10), "what changed", file: file, line: line)
        let last = items.allElementsBoundByIndex.max { $0.frame.maxY < $1.frame.maxY }?.identifier ?? ""
        assertSheetFits("save_changes.sheet", title: "save_changes.question", text: last,
                        button: "save_changes.once", file: file, line: line)
    }

    /// Confirm ending a workout that still has sets or cardio to do.
    func finishAnywayIfAsked() {
        let anyway = find("finish.anyway")
        if anyway.waitForExistence(timeout: 3) { anyway.tap() }
    }

}
