// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation
import XCTest
@testable import ByobotKit

/// An exercise's note.
final class NoteTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDown() { try? FileManager.default.removeItem(at: directory) }

    func testANoteIsWrittenChangedAndTakenOutAndIsNoChangeToKeep() async throws {
        let core = try Core(directory: directory, origin: Origin(app: "byobot_ios"))
        let today = LocalDate.today()
        try await core.run("log", ["kind": "batch", "payload": Demo.records(today: today)])
        var book = try await core.book(today: today)
        let planned = try XCTUnwrap(book.upNext(today: today))
        func workout() throws -> Workout { book.workout(try XCTUnwrap(book.plannedSession(planned.id))) }
        func note() throws -> String? {
            try workout().slots.filter { $0.activityId == "barbell_back_squat" }.noted?.notes
        }

        _ = try await core.note("Knees out", on: "demo_lower_squat", in: workout())
        book = try await core.book(today: today)
        XCTAssertEqual(try note(), "Knees out")
        XCTAssertFalse(book.changed(planned), "before the start")

        try await core.start(planned, in: book)
        book = try await core.book(today: today)
        let changed = try await core.note("Knees out, slow down", on: "demo_lower_squat", in: workout())
        book = try await core.book(today: today)
        XCTAssertEqual(try note(), "Knees out, slow down")
        XCTAssertFalse(book.changed(planned), "during it")
        XCTAssertFalse(book.changedSinceStart)
        XCTAssertTrue(book.differingNotes.isEmpty)

        try await core.undo(event: try XCTUnwrap(changed))
        book = try await core.book(today: today)
        XCTAssertEqual(try note(), "Knees out")
        _ = try await core.note("", on: "demo_lower_squat", in: workout())
        book = try await core.book(today: today)
        XCTAssertNil(try note())
    }
}
