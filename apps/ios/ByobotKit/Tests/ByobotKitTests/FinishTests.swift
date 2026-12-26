import Foundation
import XCTest
@testable import ByobotKit

final class FinishTests: XCTestCase {
    private func effort(_ id: String, _ activity: String, reps: Double? = nil, warmup: Bool = false,
                        duration: Double? = nil) -> PlannedEffort {
        var metrics: Metrics = [:]
        if let reps { metrics["reps"] = .exact(reps) }
        if let duration { metrics["duration"] = .exact(duration, unit: "min") }
        return PlannedEffort(id: id, activityId: activity, warmup: warmup ? true : nil, metrics: metrics)
    }

    private func workout(_ blocks: [Block], library: [Activity] = [], done: [String: [Int]] = [:]) -> Workout {
        let logged = done.reduce(into: [String: [Int: PerformedEffort]]()) { out, item in
            for round in item.value {
                out[item.key, default: [:]][round] = PerformedEffort(
                    id: "\(item.key)\(round)", activityId: "x", performedAt: "2026-12-22T12:00:00Z", planned: "s",
                    part: item.key, round: round)
            }
        }
        let payload = PlannedSessionPayload(time: RecordTime(start: "2026-12-21T00:00:00-05:00"), name: "Session",
                                            blocks: blocks)
        return Workout(session: PlannedSession(id: "s", payload: payload), logged: logged, library: library)
    }

    private let library = [
        Activity(id: "treadmill_run", payload: ActivityPayload(name: "Treadmill Run", tags: ["cardio"])),
        Activity(id: "barbell_back_squat", payload: ActivityPayload(name: "Barbell Back Squat")),
        Activity(id: "cat_cow", payload: ActivityPayload(name: "Cat Cow")),
    ]

    private var lifts: Workout {
        workout([
            Block(id: "warm", efforts: [effort("drill", "cat_cow", reps: 8, warmup: true)]),
            Block(id: "squat_warm", efforts: [effort("w1", "barbell_back_squat", reps: 8, warmup: true)]),
            Block(id: "squat", rounds: 3, efforts: [effort("work", "barbell_back_squat", reps: 5)]),
        ], library: library)
    }

    func testUnfinishedWorkingSetsAskBeforeTheEnd() {
        XCTAssertEqual(lifts.remainingWorkingSets, 3)
        XCTAssertTrue(lifts.unfinished)
        XCTAssertTrue(lifts.unfinishedCardio.isEmpty)
    }

    func testWarmUpsAloneDoNotKeepTheWorkoutUnfinished() {
        let warmOnly = workout(lifts.session.payload.blocks, library: library, done: ["work": [1, 2, 3]])
        XCTAssertEqual(warmOnly.remainingWorkingSets, 0)
        XCTAssertFalse(warmOnly.unfinished, "drills and warm-up sets left undone")
        XCTAssertFalse(warmOnly.stations[0].done)
        XCTAssertNil(warmOnly.stations[1].slots[0].logged)
    }

    func testALoggedWorkingSetLowersWhatIsLeft() {
        let one = workout(lifts.session.payload.blocks, library: library, done: ["work": [1]])
        XCTAssertEqual(one.remainingWorkingSets, 2)
        XCTAssertTrue(one.unfinished)
    }

    func testBothSidesOfASetAreOneSetLeft() {
        let plank = { (id: String, side: Side) in
            PlannedEffort(id: id, activityId: "side_plank", side: side, metrics: ["duration": .exact(30, unit: "s")])
        }
        let block = Block(id: "plank", rounds: 2, efforts: [plank("left", .left), plank("right", .right)])
        XCTAssertEqual(workout([block]).remainingWorkingSets, 2)
        XCTAssertEqual(workout([block], done: ["left": [1]]).remainingWorkingSets, 2, "the right side is still to do")
        XCTAssertEqual(workout([block], done: ["left": [1], "right": [1]]).remainingWorkingSets, 1)
    }

    func testUnfinishedCardioAsksBeforeTheEnd() {
        let run = workout([
            Block(id: "easy", efforts: [effort("e_easy", "treadmill_run", warmup: true, duration: 5)]),
            Block(id: "run", rounds: 2, efforts: [effort("e_run", "treadmill_run", duration: 2)]),
        ], library: library, done: ["e_easy": [1], "e_run": [1]])
        XCTAssertEqual(run.remainingWorkingSets, 0)
        XCTAssertEqual(run.unfinishedCardio.map(\.name), ["Treadmill Run"])
        XCTAssertTrue(run.unfinished)
    }

    func testACardioWarmUpLeftUndoneStillCounts() {
        let run = workout([
            Block(id: "easy", efforts: [effort("e_easy", "treadmill_run", warmup: true, duration: 5)]),
            Block(id: "run", efforts: [effort("e_run", "treadmill_run", duration: 10)]),
        ], library: library, done: ["e_run": [1]])
        XCTAssertTrue(run.unfinished)
        XCTAssertEqual(run.unfinishedCardio.map(\.name), ["Treadmill Run"])
    }

    func testFinishedSetsAndCardioSkipTheWarning() {
        let mixed = workout([
            Block(id: "run", efforts: [effort("e_run", "treadmill_run", duration: 10)]),
            Block(id: "squat", rounds: 2, efforts: [effort("work", "barbell_back_squat", reps: 5)]),
        ], library: library, done: ["e_run": [1], "work": [1, 2]])
        XCTAssertEqual(mixed.remainingWorkingSets, 0)
        XCTAssertTrue(mixed.unfinishedCardio.isEmpty)
        XCTAssertFalse(mixed.unfinished)
    }

    func testAMixedWorkoutNamesBothWhatIsLeft() {
        let mixed = workout([
            Block(id: "run", efforts: [effort("e_run", "treadmill_run", duration: 10)]),
            Block(id: "squat", rounds: 2, efforts: [effort("work", "barbell_back_squat", reps: 5)]),
        ], library: library, done: ["work": [1]])
        XCTAssertEqual(mixed.remainingWorkingSets, 1)
        XCTAssertEqual(mixed.unfinishedCardio.map(\.name), ["Treadmill Run"])
        XCTAssertTrue(mixed.unfinished)
    }
}
