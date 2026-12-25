// Copyright The byobot Authors. Licensed under Apache-2.0.

import notify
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

    /// Each name is a key of the map's `launch` object: fresh, sample, conflict or strap. `dark` opens it in dark mode.
    func launch(_ names: String..., dark: Bool = false, file: StaticString = #filePath, line: UInt = #line) {
        let arguments = names.compactMap { map.launch[$0] }
        XCTAssertEqual(arguments.count, names.count, "\(names)", file: file, line: line)
        app.launchArguments = arguments + (dark ? ["-appearance", "dark"] : [])
        app.launch()
    }

    func find(_ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@", id)).firstMatch
    }


    func tap(_ id: String, timeout: TimeInterval = 15, file: StaticString = #filePath, line: UInt = #line) {
        let element = find(id)
        if !element.waitForExistence(timeout: 2) {
            for _ in 0..<6 where !element.exists { app.swipeUp() }
        }
        XCTAssertTrue(element.waitForExistence(timeout: timeout), id, file: file, line: line)
        for _ in 0..<6 where !element.isHittable { app.swipeUp() }
        element.tap()
    }

    /// Give the simulator a face to know, before the app launches.
    func enrollFace() {
        let name = "com.apple.BiometricKit.enrollmentChanged"
        var token = NOTIFY_TOKEN_INVALID
        notify_register_check(name, &token)
        notify_set_state(token, 1)
        notify_post(name)
    }

    /// Show Face ID that face once it asks, and see that the app did what it was for.
    func showFace(file: StaticString = #filePath, line: UInt = #line) {
        face("match", file: file, line: line)
        RunLoop.current.run(until: Date().addingTimeInterval(5))
        XCTAssertFalse(find("alert.ok").exists, message(), file: file, line: line)
    }

    /// Show Face ID another face, and cancel when iOS offers another try.
    func showAnotherFace(file: StaticString = #filePath, line: UInt = #line) {
        face("nomatch", file: file, line: line)
        let cancel = Self.system.buttons["com.apple.localauthentication.ax.authentication.button.cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 15), "iOS says it's another face", file: file, line: line)
        cancel.tap()
    }

    private static let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// The simulator's Face ID breaks when it's shown a face while it still starts, so this waits until it asks.
    private func face(_ which: String, file: StaticString, line: UInt) {
        XCTAssertTrue(Self.system.staticTexts["Face ID"].firstMatch.waitForExistence(timeout: 30), "Face ID asks", file: file, line: line)
        RunLoop.current.run(until: Date().addingTimeInterval(1))
        notify_post("com.apple.BiometricKit_Sim.pearl.\(which)")
    }

    /// What the app's alert says. SwiftUI drops an identifier on an alert's text, so only its button has one.
    func message() -> String {
        app.alerts.staticTexts.allElementsBoundByIndex.map(\.label).joined(separator: ": ")
    }

    /// `name` is a key of the map's `tabs` object: today, week or progress.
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
        app.navigationBars["Settings"].buttons.firstMatch.tap()
    }

    func shot(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        test.add(shot)
    }

    /// The element with `id` on screen. A workout's pages each hold their own, and only one page shows at a time.
    func showing(_ id: String, label: String? = nil, timeout: TimeInterval = 15) -> XCUIElement? {
        let query = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@", id))
        let deadline = Date().addingTimeInterval(timeout)
        repeat {
            let hit = query.allElementsBoundByIndex.first { element in
                element.exists && element.isHittable && (label.map { element.label == $0 } ?? true)
            }
            if let hit { return hit }
            RunLoop.current.run(until: Date().addingTimeInterval(0.5))
        } while Date() < deadline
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

}
