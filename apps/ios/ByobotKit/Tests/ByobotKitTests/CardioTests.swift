import Foundation
import XCTest
@testable import ByobotKit

final class CardioTests: XCTestCase {
    let library = [
        Activity(id: "outdoor_run", payload: ActivityPayload(name: "Outdoor Run", tags: ["cardio"])),
        Activity(id: "treadmill_run", payload: ActivityPayload(name: "Treadmill Run", tags: ["cardio"])),
        Activity(id: "barbell_back_squat", payload: ActivityPayload(name: "Barbell Back Squat")),
    ]

    /// A 10 minute warm-up at 8:51 a mile, six 800s in 3:44 to 3:52 with 90 s between, and a cool-down.
    func track(_ logged: [String: [Int: PerformedEffort]] = [:]) -> Workout {
        let warm = PlannedEffort(id: "e_warm", activityId: "outdoor_run", warmup: true,
                                 metrics: ["duration": .exact(10, unit: "min"), "pace": .exact(531, unit: "s/[mi_i]")])
        let rep = PlannedEffort(id: "e_800", activityId: "outdoor_run",
                                metrics: ["distance": .exact(800, unit: "m"), "duration": Measure(min: 224, max: 232, unit: "s")])
        let cool = PlannedEffort(id: "e_cool", activityId: "outdoor_run", warmup: true,
                                 metrics: ["duration": .exact(600, unit: "s")])
        let session = PlannedSession(id: "sess_track", payload: PlannedSessionPayload(
            time: RecordTime(start: "2026-12-22T00:00:00-05:00"), name: "Track 800s", blocks: [
                Block(id: "b_warm", efforts: [warm]),
                Block(id: "b_800", rounds: 6, metrics: ["rest": .exact(90, unit: "s")], efforts: [rep]),
                Block(id: "b_cool", efforts: [cool]),
            ]))
        return Workout(session: session, logged: logged, library: library)
    }

    /// The workout's one run.
    func plan(_ workout: Workout) throws -> CardioPlan { try XCTUnwrap(workout.cardio.first) }

    func testATrackSessionIsCardioOnly() {
        XCTAssertTrue(track().cardioOnly)
        XCTAssertEqual(track().stations.map(\.kind), [.cardio])
    }

    func testEveryStepOfATrackSessionInOrder() throws {
        let plan = try self.plan(track())
        XCTAssertEqual(plan.steps.map(\.caption),
                       ["WARM-UP"] + (1...6).map { "INTERVAL \($0) OF 6 · 800 M" } + ["COOL-DOWN"])
        XCTAssertEqual(plan.steps.map(\.rest), [nil, 90, 90, 90, 90, 90, nil, nil], "no rest after the last interval")
        XCTAssertEqual(plan.steps[0].seconds, 600)
        XCTAssertNil(plan.steps[1].seconds, "a distance ends when you tap End")
        XCTAssertEqual(plan.steps[1].meters, 800)
        XCTAssertEqual(plan.steps[1].target, 224...232)
        XCTAssertEqual(plan.steps[0].targets.map(\.value), ["8:51 / mi"])
        XCTAssertEqual(plan.parts.map(\.name), ["Warm-up", "6 × 800 m", "Cool-down"])
        XCTAssertEqual(plan.parts.map(\.meta), ["10:00 · 8:51 / mi", "Target 3:44–3:52 · 1:30 rest", "10:00"])
    }

    func testLoggedStepsMoveTheCurrentOne() throws {
        let done = PerformedEffort(id: "p0", activityId: "outdoor_run", performedAt: "2026-12-22T07:00:00-05:00",
                                   planned: "sess_track", part: "e_warm", round: 1)
        let plan = try self.plan(track(["e_warm": [1: done]]))
        XCTAssertEqual(plan.current?.caption, "INTERVAL 1 OF 6 · 800 M")
        XCTAssertEqual(plan.finished.map(\.id), ["e_warm:1"])
        XCTAssertEqual(plan.remaining.count, 7)
        XCTAssertTrue(plan.parts[0].done)
        XCTAssertFalse(plan.parts[1].started)
    }

    func testADistanceIsOnTargetFastOrSlow() throws {
        let rep = try plan(track()).steps[1]
        XCTAssertEqual(rep.result(after: 228.4), .onTarget)
        XCTAssertEqual(rep.result(after: 220), .fast(4))
        XCTAssertEqual(rep.result(after: 235), .slow(3))
        XCTAssertEqual(rep.logged(after: 228.4), ["duration": .exact(228, unit: "s"), "distance": .exact(800, unit: "m")])
    }

    func testATreadmillPaceReadsAsSpeedAndIncline() throws {
        let effort = PlannedEffort(id: "e_run", activityId: "treadmill_run", metrics: [
            "duration": .exact(180, unit: "s"), "pace": .exact(450, unit: "s/[mi_i]"), "incline": .exact(1, unit: "%"),
            "heart_rate": Measure(min: 140, max: 155, unit: "/min"),
        ])
        let session = PlannedSession(id: "sess_tread", payload: PlannedSessionPayload(
            time: RecordTime(start: "2026-12-22T00:00:00-05:00"), name: "Treadmill",
            blocks: [Block(id: "b_run", rounds: 5, metrics: ["rest": .exact(90, unit: "s")], efforts: [effort])]))
        let step = try plan(Workout(session: session, library: library)).steps[0]
        XCTAssertEqual(step.targets.map(\.value), ["8.0 mph", "1%", "140–155 bpm"])
        XCTAssertEqual(step.targets.map(\.inline), ["8.0 mph", "1% incline", "140–155 bpm"])
        XCTAssertEqual(step.caption, "INTERVAL 1 OF 5")
    }

    func testABikeShowsNoTreadmillIncline() throws {
        let bike = Activity(id: "exercise_bike", payload: ActivityPayload(name: "Exercise Bike", tags: ["cardio"],
                                                                         defaultMetrics: ["duration", "heart_rate"]))
        let effort = PlannedEffort(id: "e_ride", activityId: "exercise_bike", metrics: [
            "duration": .exact(1200, unit: "s"), "incline": .exact(1, unit: "%"), "heart_rate": Measure(min: 120, max: 140, unit: "/min"),
        ])
        let session = PlannedSession(id: "sess_ride", payload: PlannedSessionPayload(
            time: RecordTime(start: "2026-12-22T00:00:00-05:00"), name: "Ride", blocks: [Block(id: "b", efforts: [effort])]))
        let step = try plan(Workout(session: session, library: [bike])).steps[0]
        XCTAssertEqual(step.targets.map(\.label), ["HEART RATE"])
        XCTAssertEqual(step.caption, "EXERCISE BIKE")
    }

    func testTheClockLeavesOutPauses() {
        let start = Date(timeIntervalSince1970: 1000)
        var clock = CardioClock(slotId: "e_warm:1", startedAt: start)
        XCTAssertEqual(clock.elapsed(at: start.addingTimeInterval(30)), 30)
        clock = clock.pausing(at: start.addingTimeInterval(30))
        XCTAssertEqual(clock.elapsed(at: start.addingTimeInterval(90)), 30, "a pause stops the clock")
        clock = clock.resuming(at: start.addingTimeInterval(90))
        XCTAssertEqual(clock.elapsed(at: start.addingTimeInterval(100)), 40)
        XCTAssertFalse(clock.isPaused)
    }

    func testATimedStepEndsWhenItsTimeIsUpEvenIfThePhoneLooksLater() throws {
        let warm = try plan(track()).steps[0]
        let start = Date(timeIntervalSince1970: 1000)
        var clock = CardioClock(slotId: "e_warm:1", startedAt: start)
        XCTAssertNil(clock.ranOut(warm, by: start.addingTimeInterval(599)))
        clock = clock.pausing(at: start.addingTimeInterval(100)).resuming(at: start.addingTimeInterval(130))
        XCTAssertNil(clock.ranOut(warm, by: start.addingTimeInterval(620)), "a pause adds to the step")
        let end = try XCTUnwrap(clock.ranOut(warm, by: start.addingTimeInterval(900)))
        XCTAssertEqual(end, start.addingTimeInterval(630), "it ended when its time was up, not when the phone looked")
        XCTAssertEqual(warm.logged(after: clock.elapsed(at: end))["duration"], .exact(600, unit: "s"))
        XCTAssertNil(clock.pausing(at: start.addingTimeInterval(900)).ranOut(warm, by: start.addingTimeInterval(950)))
        XCTAssertNil(clock.ranOut(try plan(track()).steps[1], by: start.addingTimeInterval(9000)),
                     "a distance ends when you tap End")
    }

    func testTheNextStepStartsWhenTheRestRunsOut() throws {
        let plan = try self.plan(track())
        let end = Date(timeIntervalSince1970: 1000)
        XCTAssertEqual(plan.clock(after: plan.steps[0], at: end, rest: nil), CardioClock(slotId: "e_800:1", startedAt: end))
        let rest = Countdown(startedAt: end.addingTimeInterval(5), seconds: 90).adding(30)
        XCTAssertEqual(plan.clock(after: plan.steps[0], at: end, rest: rest)?.startedAt, end.addingTimeInterval(125))
    }

    func testTheClockPicksUpWhereTheWorkoutLeftIt() throws {
        let start = Date(timeIntervalSince1970: 1000), now = start.addingTimeInterval(5000)
        XCTAssertEqual(track().cardioUnderWay(startedAt: start, now: now), CardioClock(slotId: "e_warm:1", startedAt: start))
        func done(_ part: String, end: String, rest: Double? = nil) -> PerformedEffort {
            var effort = PerformedEffort(id: part, activityId: "outdoor_run", performedAt: "2026-12-22T12:00:00Z",
                                         planned: "sess_track", part: part, round: 1,
                                         metrics: rest.map { ["rest": .exact($0, unit: "s")] })
            effort.payload.time.end = end
            return effort
        }
        let late = try XCTUnwrap(Timestamp.date("2026-12-22T14:00:00Z"))
        let warm = done("e_warm", end: "2026-12-22T12:10:00Z")
        XCTAssertEqual(track(["e_warm": [1: warm]]).cardioUnderWay(startedAt: start, now: late),
                       CardioClock(slotId: "e_800:1", startedAt: try XCTUnwrap(Timestamp.date("2026-12-22T12:10:00Z"))))
        let planned = done("e_800", end: "2026-12-22T12:14:00Z")
        XCTAssertEqual(track(["e_warm": [1: warm], "e_800": [1: planned]]).cardioUnderWay(startedAt: start, now: late),
                       CardioClock(slotId: "e_800:2", startedAt: try XCTUnwrap(Timestamp.date("2026-12-22T12:15:30Z"))),
                       "after the rest planned")
        let taken = done("e_800", end: "2026-12-22T12:14:00Z", rest: 60)
        XCTAssertEqual(track(["e_warm": [1: warm], "e_800": [1: taken]]).cardioUnderWay(startedAt: start, now: late)?.startedAt,
                       Timestamp.date("2026-12-22T12:15:00Z"), "after the rest taken")
    }

    func testOnlyTheRestTakenCounts() {
        let start = Date(timeIntervalSince1970: 1000)
        let rest = Countdown(startedAt: start, seconds: 120).adding(30).adding(30)
        XCTAssertEqual(rest.taken(at: start.addingTimeInterval(90)), 90, "skipped at 1:30 after two +30s is 1:30")
        XCTAssertEqual(rest.taken(at: start.addingTimeInterval(400)), 180, "run out, it's the whole rest")
    }

    func testTheSummaryHasEachStepsTimeAndTheIntervalsOnTarget() throws {
        func done(_ part: String, _ round: Int, _ seconds: Double, bpm: Double? = nil) -> PerformedEffort {
            var metrics: Metrics = ["duration": .exact(seconds, unit: "s")]
            if let bpm { metrics["heart_rate"] = .exact(bpm, unit: "/min") }
            return PerformedEffort(id: "\(part)\(round)", activityId: "outdoor_run", performedAt: "2026-12-22T07:00:00-05:00",
                                   planned: "sess_track", part: part, round: round, metrics: metrics)
        }
        let plan = try self.plan(track(["e_warm": [1: done("e_warm", 1, 600, bpm: 130)],
                                   "e_800": [1: done("e_800", 1, 228, bpm: 160), 2: done("e_800", 2, 240)]]))
        XCTAssertEqual(plan.estimate, 3042, "each step, an 800 at its slowest, and the rests")
        XCTAssertEqual(plan.steps[1].plan, "800 m · target 3:44–3:52")
        let summary = CardioSummary(plan: plan)
        XCTAssertEqual(summary.rows.map(\.title), ["Warm-up", "Interval 1", "Interval 2"])
        XCTAssertEqual(summary.rows.map(\.result), [nil, .onTarget, .slow(8)])
        XCTAssertEqual(summary.intervalsDone, 2)
        XCTAssertEqual(summary.intervals, 6)
        XCTAssertEqual(summary.onTarget.hit, 1)
        XCTAssertEqual(summary.onTarget.of, 2)
        XCTAssertEqual(summary.heartRate, 138, "by each step's time, without the one the strap was off for")
    }
}
