import Foundation
import XCTest
@testable import ByobotKit

final class MuscleTests: XCTestCase {
    func testASetCountsFullyForItsMainMusclesAndHalfForTheOnesThatHelp() throws {
        var warmup = PerformedEffort(id: "w", activityId: "barbell_back_squat", performedAt: "2026-12-14T08:00:00Z")
        warmup.payload.warmup = true
        var skipped = PerformedEffort(id: "k", activityId: "pull_up", performedAt: "2026-12-14T08:05:00Z")
        skipped.payload.status = .skipped
        let book = try Fixtures.book(efforts: [
            PerformedEffort(id: "old", activityId: "pull_up", performedAt: "2026-11-01T08:00:00Z"),
            warmup, skipped,
            PerformedEffort(id: "a", activityId: "barbell_back_squat", performedAt: "2026-12-14T08:10:00Z"),
            PerformedEffort(id: "b", activityId: "barbell_back_squat", performedAt: "2026-12-14T08:15:00Z"),
            PerformedEffort(id: "c", activityId: "pull_up", performedAt: "2026-12-15T08:00:00Z"),
        ])
        let sets = book.setsPerMuscle(since: try XCTUnwrap(Timestamp.date("2026-12-01T00:00:00Z")))
        XCTAssertEqual(sets, ["quads": 2, "glutes": 2, "adductors": 1, "erector_spinae": 1,
                              "lats": 1, "biceps": 0.5, "traps": 0.5, "forearms": 0.5])
    }
}
