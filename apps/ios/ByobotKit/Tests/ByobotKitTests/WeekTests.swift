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
        let ids = { (workout: Workout) in workout.groups.map { $0.map { $0.map(\.id) } } }
        XCTAssertEqual(ids(upper).map { $0.map(\.first) }, [["e_pullup:1", "e_dip:1"]])
        let lower = try Fixtures.book().workout(plan.session("sess_lower_a"))
        XCTAssertEqual(ids(lower), [[["e_warm:1", "e_squat:1", "e_squat:2", "e_squat:3", "e_amrap:1"]]],
                       "an exercise across blocks is one")
        XCTAssertEqual(lower.groups[0][0].amount, "1 × 5, 3 × 3–5, 1 × ≥ 8")
    }

    private func sets(_ targets: [Metrics], rounds: Int = 1) -> [Slot] {
        let efforts = targets.enumerated().map { PlannedEffort(id: "e\($0)", activityId: "barbell_back_squat", metrics: $1) }
        return Workout(session: .planned([Block(id: "b", rounds: rounds, efforts: efforts)])).groups[0][0]
    }

    func testSetsWithDifferentRepsReadInOrderAndARangeInEverySetAsARange() {
        let ladder = sets([["reps": .exact(10), "load": .exact(60, unit: "kg")], ["reps": .exact(8), "load": .exact(70, unit: "kg")],
                           ["reps": .exact(6), "load": .exact(80, unit: "kg")]])
        XCTAssertEqual([ladder.reps, ladder.amount, ladder.load], ["10, 8, 6", "10, 8, 6", "60–80 kg"])
        let range = sets([["reps": Measure(min: 5, max: 8), "load": .exact(80, unit: "kg")]], rounds: 3)
        XCTAssertEqual([range.reps, range.amount, range.load], ["5–8", "3 × 5–8", "80 kg"])
        let both = sets([["reps": Measure(min: 5, max: 8)], ["reps": Measure(min: 8, max: 12)]])
        XCTAssertEqual(both.reps, "5–8, 8–12")
    }

    func testAnExerciseReadsAsSetsTimesRepsAndItsLoad() throws {
        let warmup = PlannedEffort(id: "w", activityId: "barbell_back_squat", warmup: true, metrics: ["reps": .exact(5)])
        let working = PlannedEffort(id: "e", activityId: "barbell_back_squat", metrics: ["reps": .exact(3)])
        let warmed = Workout(session: .planned([Block(id: "b", efforts: [warmup, working])]))
        XCTAssertEqual(warmed.groups.map { $0.map(\.amount) }, [["1 × 3"]], "without its warmup sets")
        XCTAssertEqual(sets([[:]]).amount, "1 set")
        XCTAssertNil(sets([[:]]).load)
        let hips = try Fixtures.book().workout(Fixtures.plan().session("sess_mobility"))
        XCTAssertEqual(hips.groups.first?.first?.amount, "2 × 60 s", "a left and a right side are one set")
    }
}
