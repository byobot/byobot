// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// Reading, writing and picking exercises' notes on the sample data, driven from feature_map.json.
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
        driver.shot("60 no note yet")

        write("Knees out", opening: "note.field")
        driver.shot("62 a note on it")
        write(", slow down", opening: "note.body")
        driver.tapShowing("note.open")
        let note = driver.find("note.body")
        XCTAssertTrue(note.waitForExistence(timeout: 10))
        XCTAssertEqual(note.label, "Knees out, slow down")
        driver.shot("63 the note")

        driver.tap("note.edit")
        let field = driver.find("note.field")
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 30))
        driver.tap("note.save")
        let undo = driver.find("workout.undo")
        XCTAssertTrue(undo.waitForExistence(timeout: 5), "taking a note out can be undone")
        undo.tap()
        XCTAssertNotNil(driver.showing("note.open", label: "Note"), "it's back")

        driver.tapShowing("workout.next")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Romanian Deadlift"))
        driver.shot("65 a note in a superset")
        driver.tapShowing("note.open")
        XCTAssertTrue(note.waitForExistence(timeout: 10))
        XCTAssertTrue(note.label.contains("Soft knees"), note.label)
        driver.app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.15)).tap()
        driver.gone("note.body")

        driver.tap("workout.overview")
        let row = driver.find("workout.exercise.demo_lower_main")
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        XCTAssertTrue(row.label.contains("Has a note"), row.label)
        driver.shot("66 notes in the overview")
    }

    func testYouPickBetweenTwoNotesWrittenAtOnce() {
        driver.launch("conflict", dark: true)
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.squat_day")
        driver.tap("workout.exercise.squats")
        let line = driver.scroll(to: "note.line.squat")
        XCTAssertTrue(line.label.contains("Two notes"), line.label)
        driver.shot("67 two notes before the start")
        line.tap()
        XCTAssertTrue(driver.find("note.keep").waitForExistence(timeout: 10), "both, before the start")
        driver.app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.15)).tap()
        driver.gone("note.keep")
        driver.tap("workout.start")
        driver.tap("workout.continue")
        XCTAssertNotNil(driver.showing("note.open", label: "Two notes"))
        driver.shot("67 two notes")
        driver.tapShowing("note.open")
        XCTAssertTrue(driver.find("note.keep").waitForExistence(timeout: 10))
        driver.shot("68 the notes to pick from")
        driver.tap("note.keep")
        XCTAssertNotNil(driver.showing("note.open", label: "Note"))
        driver.tapShowing("note.open")
        let note = driver.find("note.body")
        XCTAssertTrue(note.waitForExistence(timeout: 10))
        XCTAssertTrue(["Knees out", "Take three seconds on the way down"].contains(note.label), note.label)
        driver.shot("69 the note kept")
    }

    func testALeftAndARightSideAreOneSet() {
        driver.launch("sample", dark: true)
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.upper_body")
        let planks = driver.find("workout.exercise.demo_upper_core")
        XCTAssertTrue(planks.waitForExistence(timeout: 15))
        XCTAssertTrue(planks.label.contains("2 sets · 30 s each side"), planks.label)
        planks.tap()
        driver.scroll(to: "note.line.demo_upper_plank_left")
        driver.shot("70 sides and a note to write before the start")
        driver.tap("workout.start")
        driver.tap("workout.continue")
        driver.tapShowing("workout.next")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Side Plank"))
        XCTAssertEqual(driver.showing("workout.set_label")?.label.lowercased(), "set 1 of 2")
        driver.shot("71 the left side")
        driver.tapShowing("workout.clock")
        let phase = driver.find("workout.clock_phase")
        XCTAssertTrue(phase.waitForExistence(timeout: 10))
        XCTAssertEqual(phase.label.lowercased(), "left side")
        driver.shot("72 the left side's clock")
    }

    /// Open the note, which shows `opening`, type `text` at its end and save it.
    private func write(_ text: String, opening: String) {
        driver.tapShowing("note.open")
        XCTAssertTrue(driver.find(opening).waitForExistence(timeout: 10))
        if opening == "note.body" { driver.tap("note.edit") }
        let field = driver.find("note.field")
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.typeText(text)
        driver.shot("61 writing a note")
        driver.tap("note.save")
        driver.gone("note.field")
        XCTAssertNotNil(driver.showing("note.open", label: "Note"))
    }
}
