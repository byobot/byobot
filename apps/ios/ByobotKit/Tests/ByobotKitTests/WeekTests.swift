// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation
import XCTest
@testable import ByobotKit

final class WeekTests: XCTestCase {
    private func day(_ text: String) throws -> Date {
        try XCTUnwrap(LocalDate.date(text))
    }

    func testAWeekRunsMondayToSundayWhateverTheDay() throws {
        let week = ["2026-11-23", "2026-11-24", "2026-11-25", "2026-11-26", "2026-11-27", "2026-11-28", "2026-11-29"]
        XCTAssertEqual(LocalDate.week(containing: try day("2026-11-23")), week, "a Monday starts its own week")
        XCTAssertEqual(LocalDate.week(containing: try day("2026-11-26")), week)
        XCTAssertEqual(LocalDate.week(containing: try day("2026-11-29")), week, "a Sunday ends the week before Monday")
        XCTAssertEqual(LocalDate.week(containing: try day("2027-01-01")),
                       ["2026-12-28", "2026-12-29", "2026-12-30", "2026-12-31", "2027-01-01", "2027-01-02", "2027-01-03"])
    }

    func testProgressCountsOnlyTheWeeksDays() throws {
        let upper = try Fixtures.plan().session("sess_upper")
        let finished = PerformedSession(id: "s", startedAt: "2026-11-26T08:00:00Z", endedAt: "2026-11-26T08:45:00Z",
                                        planned: upper.id)
        let sets = try Fixtures.book().workout(upper).slots.prefix(3).enumerated().map { n, slot in
            PerformedEffort(id: "p\(n)", activityId: slot.activityId, performedAt: "2026-11-26T08:0\(n):00Z", session: "s",
                            planned: upper.id, part: slot.effort.id, round: slot.round, metrics: ["reps": .exact(8)])
        }
        let book = try Fixtures.book(sessions: [finished], efforts: sets)

        let week = WeekProgress(book, days: LocalDate.week(containing: try day("2026-11-26")))
        XCTAssertEqual([week.sessionsPlanned, week.sessionsDone, week.setsPlanned, week.setsDone], [4, 1, 25, 3],
                       "a left and a right hold are one set")

        let next = WeekProgress(book, days: LocalDate.week(containing: try day("2026-11-30")))
        XCTAssertEqual([next.sessionsPlanned, next.sessionsDone, next.setsPlanned, next.setsDone], [0, 0, 0, 0],
                       "sessions in the book from another week don't count")
        XCTAssertEqual(book.plannedSessions(on: ["2026-11-24"]).map(\.id), ["sess_mobility"])
    }

    func testASupersetIsOneGroupAndStraightSetsStandAlone() throws {
        let plan = try Fixtures.plan()
        let upper = try Fixtures.book().workout(plan.session("sess_upper"))
        XCTAssertEqual(upper.groups.map { $0.map(\.id) }, [["e_pullup", "e_dip"]])
        let lower = try Fixtures.book().workout(plan.session("sess_lower_a"))
        XCTAssertEqual(lower.groups.map { $0.map(\.id) }, [["e_warm"], ["e_squat"], ["e_amrap"]])
    }

    func testAnExerciseReadsAsSetsTimesRepsAndItsLoad() throws {
        let plan = try Fixtures.plan()
        let lower = try Fixtures.book().workout(plan.session("sess_lower_a")).exercises
        XCTAssertEqual(lower.map(\.sets), ["1 × 5", "3 × 3–5", "1 × ≥ 8"])
        XCTAssertEqual(lower.map(\.load), ["60 kg", "100 kg", nil])
        let hips = try Fixtures.book().workout(plan.session("sess_mobility")).exercises
        XCTAssertEqual(hips.first?.sets, "2 × 60 s")
    }
}
