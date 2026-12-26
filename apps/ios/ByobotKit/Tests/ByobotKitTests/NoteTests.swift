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

    func testAConflictOverNotesAloneIsPickedOnTheExercise() throws {
        func version(_ id: String, notes: String?, reps: Double) -> Conflict.Version {
            var effort: [String: JSONValue] = ["id": "squat", "metrics": .object(["reps": .number(reps)])]
            if let notes { effort["notes"] = .string(notes) }
            let block = JSONValue.object(["id": "b", "efforts": .array([.object(effort)])])
            return Conflict.Version(id: id, payload: .object(["name": "Legs", "blocks": .array([block])]),
                                    actor: Actor(kind: .human, id: "me"), ts: "2026-11-26T08:00:00Z")
        }
        let deep = version("1", notes: "Deep", reps: 5)
        func conflict(_ other: Conflict.Version) -> Conflict {
            Conflict(kind: "planned_session", recordId: "s", versions: [deep, other])
        }
        XCTAssertTrue(conflict(version("2", notes: "Slow", reps: 5)).onlyNotesDiffer)
        XCTAssertFalse(conflict(version("2", notes: "Slow", reps: 6)).onlyNotesDiffer)
        XCTAssertFalse(conflict(Conflict.Version(id: "2", payload: nil, actor: deep.actor, ts: deep.ts)).onlyNotesDiffer)
    }
}
