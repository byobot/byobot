// Finds screens by the identifiers in AccessibilityId and the feature map, and keeps a screenshot of each step.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// `feature_map.json`, for the launch arguments the debug app accepts.
struct FeatureMap: Decodable {
    var launch: [String: String]

    static func load() throws -> FeatureMap {
        let bundle = Bundle(for: AppDriver.self)
        let url = try XCTUnwrap(bundle.url(forResource: "feature_map", withExtension: "json"),
                                "feature_map.json is not in the test bundle")
        return try JSONDecoder().decode(FeatureMap.self, from: Data(contentsOf: url))
    }
}

/// Drives the app the way the feature map describes it.
final class AppDriver: NSObject {
    let app = XCUIApplication()
    let test: XCTestCase
    let map: FeatureMap

    init(_ test: XCTestCase) throws {
        self.test = test
        map = try FeatureMap.load()
    }

    /// `name` is a key of the map's `launch` object: fresh, sample or conflict.
    func launch(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
        let argument = map.launch[name]
        XCTAssertNotNil(argument, name, file: file, line: line)
        app.launchArguments = [argument ?? ""]
        app.launch()
    }

    /// The first match, so two controls with one identifier (both Finish buttons) still resolve.
    func find(_ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@", id)).firstMatch
    }

    /// The tab bar button. Its identifier is the tab's name, not the symbol's.
    func tab(_ id: String) -> XCUIElement {
        app.tabBars.buttons[id]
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

    func openTab(_ id: String, timeout: TimeInterval = 30, file: StaticString = #filePath, line: UInt = #line) {
        let element = tab(id)
        XCTAssertTrue(element.waitForExistence(timeout: timeout), id, file: file, line: line)
        element.tap()
    }

    func shot(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        test.add(shot)
    }

    func gone(_ id: String, timeout: TimeInterval = 15) {
        let exp = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: find(id))
        test.wait(for: [exp], timeout: timeout)
    }

}
