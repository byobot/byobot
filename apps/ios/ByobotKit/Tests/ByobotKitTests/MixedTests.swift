import Foundation
import XCTest
@testable import ByobotKit

/// Cardio and lifts in one workout: its pages, its list, how it moves and how it's counted.
final class MixedTests: XCTestCase {
    let library = [
        Activity(id: "treadmill_run", payload: ActivityPayload(name: "Treadmill Run", tags: ["cardio"])),
        Activity(id: "barbell_back_squat", payload: ActivityPayload(name: "Barbell Back Squat",
                                                                    defaultMetrics: ["reps", "load"])),
        Activity(id: "dumbbell_row", payload: ActivityPayload(name: "Dumbbell Row", defaultMetrics: ["reps", "load"])),
        Activity(id: "push_up", payload: ActivityPayload(name: "Push-up", defaultMetrics: ["reps"])),
    ]
    let easy = Block(id: "b_easy", efforts: [PlannedEffort(id: "e_easy", activityId: "treadmill_run", warmup: true, metrics: [
        "duration": .exact(5, unit: "min"),
    ])])
    let run = Block(id: "b_run", rounds: 4, metrics: ["rest": .exact(60, unit: "s")], efforts: [
        PlannedEffort(id: "e_run", activityId: "treadmill_run", metrics: [
            "duration": .exact(120, unit: "s"), "pace": .exact(480, unit: "s/[mi_i]"),
        ]),
    ])
    let squat = Block(id: "b_squat", rounds: 3, efforts: [PlannedEffort(id: "e_squat", activityId: "barbell_back_squat", metrics: [
        "reps": .exact(5), "load": .exact(80, unit: "kg"),
    ])])
    let pair = Block(id: "b_pair", rounds: 2, efforts: [
        PlannedEffort(id: "e_row", activityId: "dumbbell_row", metrics: ["reps": Measure(min: 8, max: 10)]),
        PlannedEffort(id: "e_push", activityId: "push_up", metrics: ["reps": .exact(12)]),
    ])

    func workout(_ blocks: [Block], done: [String: [Int]] = [:]) -> Workout {
        return Workout(session: .planned(blocks), logged: Fixtures.logged(done, in: blocks), library: library)
    }

    func testARunIsOnePageAmongTheLifts() {
        let first = workout([easy, run, squat, pair])
        XCTAssertFalse(first.onlyCardio)
        XCTAssertEqual(first.stations.map(\.kind), [.cardio, .exercise, .superset])
        XCTAssertEqual(first.stations[0].blocks.map(\.id), ["b_easy", "b_run"])
        XCTAssertEqual(first.rows().map(\.id), ["title/b_easy", "part/b_easy", "part/b_run", "add/b_easy", "b_squat", "b_pair"])
        XCTAssertEqual(first.rows().map(\.number), [1, nil, nil, nil, 2, 3])
        XCTAssertEqual(first.rows().map { $0.part?.kind }, [nil, .warmup, .intervals, nil, nil, nil])
        XCTAssertEqual(first.stations[2].activities.map(\.number), [3, 4])
        XCTAssertEqual(workout([squat, run]).stations.map(\.kind), [.exercise, .cardio])
    }

    /// The blocks after dragging the row at `from` to `to`.
    private func dragged(_ workout: Workout, _ from: Int, _ to: Int, timing: String? = nil) throws -> [String] {
        var order = workout.session.blocks.map(\.id)
        for move in workout.moves(row: from, to: to, timing: timing) {
            order.insert(order.remove(at: try XCTUnwrap(order.firstIndex(of: move.id))), at: move.position - 1)
        }
        return order
    }

    func testTheRunMovesWholeAmongTheLiftsUntilItBegins() throws {
        let fresh = workout([easy, run, squat, pair])
        let planned = fresh.session.blocks.map(\.id)
        XCTAssertEqual(try dragged(fresh, 0, 5), ["b_squat", "b_easy", "b_run", "b_pair"], "by its title")
        XCTAssertEqual(try dragged(fresh, 0, 6), ["b_squat", "b_pair", "b_easy", "b_run"])
        XCTAssertEqual(try dragged(fresh, 5, 0), ["b_pair", "b_easy", "b_run", "b_squat"])
        XCTAssertEqual(try dragged(fresh, 5, 2), ["b_easy", "b_run", "b_pair", "b_squat"], "dropped in the cardio, it goes after")
        for to in 1...4 { XCTAssertEqual(try dragged(fresh, 0, to), planned, "dropped in itself, it stays") }
        XCTAssertEqual(try dragged(fresh, 0, 5, timing: "e_easy:1"), planned)
        XCTAssertEqual(try dragged(workout([easy, run, squat, pair], done: ["e_easy": [1]]), 0, 5), planned)
    }

    func testOnItsOwnARunsPartsMoveButNotAboveOneBegun() throws {
        let cool = Block(id: "b_cool", efforts: [PlannedEffort(id: "e_cool", activityId: "treadmill_run", warmup: true)])
        let fresh = workout([easy, run, cool])
        XCTAssertEqual(try dragged(fresh, 3, 2), ["b_easy", "b_cool", "b_run"])
        XCTAssertEqual(try dragged(fresh, 1, 4), ["b_run", "b_cool", "b_easy"])
        XCTAssertEqual(try dragged(workout([easy, run, squat]), 1, 5), ["b_run", "b_easy", "b_squat"], "never out of its cardio")
        let begun = workout([easy, run, cool], done: ["e_easy": [1]])
        XCTAssertEqual(try dragged(begun, 3, 1), ["b_easy", "b_run", "b_cool"])
        XCTAssertEqual(try dragged(begun, 1, 4), ["b_easy", "b_run", "b_cool"])
        XCTAssertEqual(try dragged(begun, 3, 2), ["b_easy", "b_cool", "b_run"])
    }

    func testSetsDoneBeforeASwapMoveWithTheOnesAfterIt() throws {
        let lunges = Workout(session: .planned([squat, pair]), logged: Fixtures.logged(["e_squat": [1]], in: [squat], as: "walking_lunge"))
        XCTAssertEqual(lunges.rows().map(\.id), ["b_squat/walking_lunge", "b_squat", "b_pair"])
        XCTAssertEqual(try dragged(lunges, 1, 3), ["b_pair", "b_squat"])
        XCTAssertEqual(try dragged(lunges, 0, 2), ["b_squat", "b_pair"], "dropped between the two, it stays")
        XCTAssertEqual(try dragged(lunges, 2, 0), ["b_pair", "b_squat"])
        XCTAssertEqual(lunges.size, "3 exercises · 7 sets")
    }

    func testThePageIsCountedByTheOverviewsNumbers() {
        let counts = { (workout: Workout) in workout.stations.map(workout.count) }
        XCTAssertEqual(counts(workout([easy, run, squat, pair])), ["1/4", "2/4", "3–4/4"])
        XCTAssertEqual(counts(workout([easy, run, squat])), ["1/2", "2/2"])
        XCTAssertEqual(counts(workout([easy, run])), [nil], "only cardio")
        let drills = Block(id: "b_drills", efforts: [PlannedEffort(id: "e_drill", activityId: "push_up", warmup: true)])
        XCTAssertEqual(counts(workout([drills, squat, pair])), ["0/3", "1/3", "2–3/3"])
    }

    func testAButtonNamesTheStepItStarts() throws {
        let cool = Block(id: "b_cool", efforts: [PlannedEffort(id: "e_cool", activityId: "treadmill_run", warmup: true)])
        let steady = Block(id: "b_steady", efforts: [PlannedEffort(id: "e_steady", activityId: "treadmill_run")])
        let steps = try XCTUnwrap(workout([easy, run, steady, cool]).cardio.first).steps
        XCTAssertEqual(steps.map(\.buttonName), ["warmup", "interval 1", "interval 2", "interval 3", "interval 4",
                                                 "Treadmill Run", "cooldown"])
        XCTAssertEqual([steps[0], steps[2], steps[5], steps[6]].map(\.endLabel),
                       ["Skip warmup", "End interval 2", "End run", "Skip cooldown"])
    }

    func testAWorkoutIsCountedByWhatIsInIt() {
        let lifts = workout([squat, pair])
        XCTAssertEqual(lifts.size, "3 exercises · 7 sets")
        XCTAssertEqual(lifts.progress, "0 of 7 sets done")
        XCTAssertEqual(lifts.nextName, "Barbell Back Squat")

        let intervals = workout([easy, run], done: ["e_easy": [1], "e_run": [1, 2]])
        XCTAssertEqual(intervals.size, "4 intervals · about 16 min")
        XCTAssertEqual(intervals.progress, "2 of 4 intervals done")
        XCTAssertEqual(intervals.nextName, "Interval 3")
        XCTAssertEqual(intervals.sets.total, 0)

        let steady = workout([Block(id: "b", efforts: [PlannedEffort(id: "e", activityId: "treadmill_run",
                                                                    metrics: ["duration": .exact(20, unit: "min")])])])
        XCTAssertEqual(steady.size, "About 20 min")
        XCTAssertEqual(steady.progress, "About 20 min")

        let mixed = workout([easy, run, squat], done: ["e_easy": [1], "e_run": [1, 2, 3, 4], "e_squat": [1]])
        XCTAssertEqual(mixed.size, "16 min cardio · 3 sets")
        XCTAssertEqual(mixed.progress, "4 of 4 intervals · 1 of 3 sets done")
    }

    func testTheClockStopsForALift() {
        let start = Date(timeIntervalSince1970: 1000)
        XCTAssertNil(workout([squat, run]).cardioUnderWay(startedAt: start, now: start), "the lifts come first")
        XCTAssertNil(workout([run, squat], done: ["e_squat": [1]]).cardioUnderWay(startedAt: start, now: start))
    }

    func testAMixedWorkoutLeavesTheRunUntilItStarts() {
        let start = Date(timeIntervalSince1970: 1000)
        let mixed = workout([run, squat])
        XCTAssertFalse(mixed.onlyCardio)
        XCTAssertNil(mixed.cardioUnderWay(startedAt: start, now: start), "lifts follow, so the run waits")
        XCTAssertNil(mixed.workBegan(clock: nil), "warmup until the run or a set starts")
        let clock = CardioClock(slotId: "e_run:1", startedAt: start.addingTimeInterval(90))
        XCTAssertEqual(mixed.workBegan(clock: clock), clock.startedAt)
        XCTAssertNil(workout([easy, run, squat]).workBegan(clock: CardioClock(slotId: "e_easy:1", startedAt: start)),
                     "the cardio's own warmup is still warmup")
        XCTAssertTrue(workout([easy, run]).onlyCardio)
        XCTAssertEqual(workout([easy, run]).cardioUnderWay(startedAt: start, now: start),
                       CardioClock(slotId: "e_easy:1", startedAt: start), "only cardio starts its clock at once")
    }
}
