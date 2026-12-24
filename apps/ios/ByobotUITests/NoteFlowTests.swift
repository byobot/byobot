// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// Writing an exercise's note on the sample's squats, driven from feature_map.json.
final class NoteFlowTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testANoteIsAddedChangedAndTakenOut() {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        driver.tapShowing("workout.skip_warm_up")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"))
        driver.shot("no note yet")

        write("Knees out", opening: "note.field")
        driver.shot("the button once there's a note")
        write(", slow down", opening: "note.text")
        driver.tapShowing("note.open")
        let note = driver.find("note.text")
        XCTAssertTrue(note.waitForExistence(timeout: 10))
        XCTAssertEqual(note.label, "Knees out, slow down")
        driver.shot("the note")

        driver.tap("note.edit")
        let field = driver.find("note.field")
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 30))
        driver.tap("note.save")
        XCTAssertTrue(driver.find("workout.undo").waitForExistence(timeout: 5), "taking a note out can be undone")
        driver.shot("note removed")
        driver.tap("workout.undo")
        driver.gone("workout.undo")
        driver.tapShowing("note.open")
        XCTAssertTrue(note.waitForExistence(timeout: 10), "it's back")
        driver.app.swipeDown(velocity: .fast)
        driver.gone("note.text")

        driver.tap("workout.overview")
        let row = driver.find("workout.exercise.demo_lower_main")
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        XCTAssertTrue(row.label.contains("Has a note"), row.label)
        driver.shot("the overview")
    }

    /// Open the note, which shows `opening`, type `text` at its end and save it.
    private func write(_ text: String, opening: String) {
        driver.tapShowing("note.open")
        XCTAssertTrue(driver.find(opening).waitForExistence(timeout: 10))
        if opening == "note.text" { driver.tap("note.edit") }
        let field = driver.find("note.field")
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.typeText(text)
        driver.shot("writing a note")
        driver.tap("note.save")
        driver.gone("note.field")
    }
}
