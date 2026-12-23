import ByobotGlance
import Foundation
import XCTest
@testable import ByobotKit

/// What the Lock Screen says of a workout as it runs.
final class GlanceTests: XCTestCase {
    let library = [
        Activity(id: "treadmill_run", payload: ActivityPayload(name: "Treadmill Run", tags: ["cardio"])),
        Activity(id: "barbell_back_squat", payload: ActivityPayload(name: "Barbell Back Squat")),
    ]
    let start = Date(timeIntervalSince1970: 1000)

    func workout(done: [String: [Int]] = [:]) -> Workout {
        let run = Block(id: "b_run", rounds: 3, metrics: ["rest": .exact(60, unit: "s")], efforts: [
            PlannedEffort(id: "e_run", activityId: "treadmill_run", metrics: ["duration": .exact(120, unit: "s")]),
        ])
        let far = Block(id: "b_far", efforts: [PlannedEffort(id: "e_far", activityId: "treadmill_run", metrics: [
            "distance": .exact(1, unit: "km"), "duration": Measure(min: 280, max: 300, unit: "s"),
        ])])
        let squat = Block(id: "b_squat", rounds: 2, efforts: [PlannedEffort(id: "e_squat", activityId: "barbell_back_squat", metrics: [
            "reps": .exact(5), "load": .exact(80, unit: "kg"),
        ])])
        let logged = done.reduce(into: [String: [Int: PerformedEffort]]()) { out, item in
            for round in item.value {
                out[item.key, default: [:]][round] = PerformedEffort(id: "\(item.key)\(round)", activityId: "x",
                                                                     performedAt: "2026-12-22T12:00:00Z")
            }
        }
        return Workout(session: .planned([run, far, squat]), logged: logged, library: library)
    }

    func testATimedIntervalThenTheRestAfterIt() {
        let glance = workout().glance(rest: nil, clock: CardioClock(slotId: "e_run:1", startedAt: start), heartRate: 151)
        XCTAssertEqual(glance.now.caption, "INTERVAL 1 OF 3")
        XCTAssertEqual(glance.now.clock, .down(from: start, to: start.addingTimeInterval(120)))
        XCTAssertEqual(glance.now.controls.map(\.title), ["End interval 1", "Pause"])
        XCTAssertEqual(glance.heartRate, 151)
        XCTAssertEqual(glance.next?.caption, "Rest")
        XCTAssertEqual(glance.next?.clock, .down(from: start.addingTimeInterval(120), to: start.addingTimeInterval(180)))
        XCTAssertEqual(glance.next?.detail, "Next: Interval 2")
    }

    func testARestThenTheIntervalAfterIt() {
        let rest = Countdown(startedAt: start, seconds: 60, after: "e_run:1")
        let glance = workout(done: ["e_run": [1]])
            .glance(rest: rest, clock: CardioClock(slotId: "e_run:2", startedAt: rest.endsAt), heartRate: nil)
        XCTAssertEqual(glance.now.caption, "Rest")
        XCTAssertEqual(glance.now.controls.map(\.action), [.addRest, .skipRest])
        XCTAssertEqual(glance.next?.clock, .down(from: rest.endsAt, to: rest.endsAt.addingTimeInterval(120)))
        XCTAssertEqual(glance.next?.controls.first, .init(.end, "End interval 2"), "so a late press on interval 1's does nothing")
    }

    func testADistanceCountsUpAndAPauseStandsStill() {
        let done = workout(done: ["e_run": [1, 2, 3]])
        var clock = CardioClock(slotId: "e_far:1", startedAt: start)
        clock = clock.pausing(at: start.addingTimeInterval(65))
        let paused = done.glance(rest: nil, clock: clock, heartRate: nil)
        XCTAssertEqual(paused.now.caption, "Paused")
        XCTAssertEqual(paused.now.clock, .stopped("1:05"))
        XCTAssertEqual(paused.now.controls.map(\.action), [.end, .resume])
        let going = done.glance(rest: nil, clock: clock.resuming(at: start.addingTimeInterval(75)), heartRate: nil)
        XCTAssertEqual(going.now.clock, .up(from: start.addingTimeInterval(10)), "ten seconds paused")
        XCTAssertEqual(going.now.detail, "Target 4:40–5:00")
        XCTAssertNil(going.next, "it ends when you say")
    }

    func testASetShowsItsRepsAndWeight() {
        let lifting = workout(done: ["e_run": [1, 2, 3], "e_far": [1], "e_squat": [1]])
        let set = lifting.glance(rest: nil, clock: nil, heartRate: nil)
        XCTAssertEqual(set.now, Glance.Phase(caption: "Set 2 of 2", clock: .name("Barbell Back Squat"), detail: "5 reps · 80 kg"))
        let resting = lifting.glance(rest: Countdown(startedAt: start, seconds: 90), clock: nil, heartRate: nil)
        XCTAssertEqual(resting.now.detail, "Next: Barbell Back Squat")
        XCTAssertEqual(resting.next, set.now)
        let over = workout(done: ["e_run": [1, 2, 3], "e_far": [1], "e_squat": [1, 2]])
        XCTAssertEqual(over.glance(rest: nil, clock: nil, heartRate: nil).now.caption, "All done")
    }
}
