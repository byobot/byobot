import Foundation
import XCTest
@testable import ByobotKit

final class WorkoutTests: XCTestCase {
    func session(_ id: String) throws -> PlannedSession {
        try Fixtures.plan().session(id)
    }

    /// Sets logged against `planned` in session `s`, one for each slot, a minute apart.
    func logged(_ slots: [Slot], in planned: PlannedSession, metrics: Metrics = ["reps": .exact(8)]) -> [PerformedEffort] {
        slots.enumerated().map { n, slot in
            PerformedEffort(id: "p\(n)", activityId: slot.activityId, performedAt: "2026-11-26T08:0\(n):00Z", session: "s",
                            planned: planned.id, part: slot.effort.id, round: slot.round, metrics: metrics)
        }
    }

    // MARK: Order and swaps

    func testSlotsFollowThePlan() throws {
        let lower = try session("sess_lower_a")
        let workout = try Fixtures.book().workout(lower)
        XCTAssertEqual(workout.slots.map(\.id), ["e_warm:1", "e_squat:1", "e_squat:2", "e_squat:3", "e_amrap:1"])
        XCTAssertEqual(workout.next?.id, "e_warm:1")
        XCTAssertEqual(workout.slots.first { $0.id == "e_squat:1" }?.restSeconds, 180)

        // A superset alternates within each round, and its rest comes after the round's last effort.
        let upper = try Fixtures.book().workout(session("sess_upper"))
        XCTAssertEqual(upper.slots.prefix(4).map(\.id), ["e_pullup:1", "e_dip:1", "e_pullup:2", "e_dip:2"])
        XCTAssertNil(upper.slots[0].restSeconds)
        XCTAssertEqual(upper.slots[1].restSeconds, 90)
    }

    func testADragBecomesWorkoutMoves() throws {
        var plan = try session("sess_lower_a")
        plan.payload.blocks[2].efforts[0].activityId = "romanian_deadlift"
        let lower = Workout(session: plan)
        let stations = lower.stations
        XCTAssertEqual(stations.map { $0.blocks.map(\.id) }, [["b_warmup", "b_main"], ["b_amrap"]])
        var order = lower.session.blocks.map(\.id)
        for move in lower.moves(row: 0, to: 2) {
            order.insert(order.remove(at: try XCTUnwrap(order.firstIndex(of: move.id))), at: move.position - 1)
        }
        XCTAssertEqual(order, ["b_amrap", "b_warmup", "b_main"], "a squat's warmup sets move with it")
        XCTAssertTrue(lower.moves(row: 0, to: 0).isEmpty)

        let blocks = lower.session.blocks.map { [$0.id] }
        XCTAssertEqual(lower.moves(blocks, from: 2, to: 0).map(\.position), [1])
        XCTAssertEqual(lower.moves(blocks, from: 0, to: 2).map(\.position), [3])
        XCTAssertTrue(lower.moves(Array(blocks.prefix(2)), from: 0, to: 1).isEmpty, "every block must be there")
    }

    func testAnExerciseWithoutALoadTakesTheLastRounds() throws {
        var upper = try session("sess_upper")
        upper.payload.blocks[0].efforts[0].activityId = "lat_pulldown"
        upper.payload.blocks[0].efforts[0].metrics?["load"] = nil
        let workout = Workout(session: upper, swappedFrom: ["e_pullup": "pull_up"])
        let slot = try XCTUnwrap(workout.next)
        XCTAssertEqual(slot.activityId, "lat_pulldown")
        XCTAssertEqual(slot.plannedActivityId, "pull_up")
        XCTAssertEqual(workout.exercises.first?.plannedActivityId, "pull_up")
        XCTAssertEqual(Prefill.asPlanned(slot, previous: nil, lastTime: nil), ["reps": .exact(6)])
        let first = PerformedEffort(id: "p", activityId: "lat_pulldown", performedAt: "2026-11-23T07:40:00Z",
                                    metrics: ["reps": .exact(6), "load": .exact(50, unit: "kg")])
        XCTAssertEqual(Prefill.asPlanned(slot, previous: first, lastTime: nil),
                       ["reps": .exact(6), "load": .exact(50, unit: "kg")])
    }

    func testSwapLeavesOutExercisesAlreadyInTheWorkout() {
        let workout = Workout(session: .planned([
            Block(id: "warm", efforts: [PlannedEffort(id: "e_goblet", activityId: "goblet_squat", warmup: true,
                                                      metrics: ["reps": .exact(10)])]),
            Block(id: "squat", rounds: 3, efforts: [PlannedEffort(id: "e_squat", activityId: "barbell_back_squat",
                                                                  metrics: ["reps": .exact(5)])]),
            Block(id: "lunge", rounds: 3, efforts: [PlannedEffort(id: "e_lunge", activityId: "walking_lunge",
                                                                  metrics: ["reps": .exact(10)])]),
        ]))
        let ranked = ["barbell_back_squat", "goblet_squat", "bulgarian_split_squat", "walking_lunge",
                      "barbell_front_squat"].map {
            Alternative(id: $0, name: $0, targets: nil, missingEquipment: [])
        }
        XCTAssertEqual(workout.replacements(ranked, swapping: "walking_lunge").map(\.id),
                       ["bulgarian_split_squat", "barbell_front_squat"])
        XCTAssertEqual(workout.replacements(ranked, swapping: "walking_lunge", limit: 1).map(\.id),
                       ["bulgarian_split_squat"])

        let swapped = Workout(session: .planned([
            Block(id: "squat", efforts: [PlannedEffort(id: "e_squat", activityId: "barbell_front_squat")]),
            Block(id: "lunge", efforts: [PlannedEffort(id: "e_lunge", activityId: "walking_lunge")]),
        ]), swappedFrom: ["e_squat": "barbell_back_squat"])
        XCTAssertEqual(swapped.replacements(ranked, swapping: "barbell_front_squat",
                                            plannedActivityId: "barbell_back_squat").map(\.id),
                       ["goblet_squat", "bulgarian_split_squat"])
    }

    // MARK: Logged sets

    func testLoggedSetsFillTheirSlots() throws {
        let upper = try session("sess_upper")
        let slots = try Fixtures.book().workout(upper).slots
        let extra = PerformedEffort(id: "extra", activityId: "face_pull", performedAt: "2026-11-26T08:30:00Z", session: "s")
        let elsewhere = PerformedEffort(id: "other", activityId: "dip", performedAt: "2026-11-26T08:31:00Z", session: "s",
                                        planned: upper.id, part: "e_gone", round: 1)
        let performed = PerformedSession(id: "s", startedAt: "2026-11-26T08:00:00Z", endedAt: "2026-11-26T08:45:00Z",
                                         planned: upper.id)
        let book = try Fixtures.book(sessions: [performed],
                                     efforts: [extra, elsewhere] + logged(Array(slots.prefix(3)), in: upper))
        let workout = book.workout(upper)
        XCTAssertEqual(workout.exercises.map(\.done), [2, 1])
        XCTAssertEqual(workout.next?.id, "e_dip:2")
        XCTAssertEqual(workout.slots[0].logged?.id, "p0")

        XCTAssertEqual(book.efforts(inSession: "s").map(\.id), ["p0", "p1", "p2", "extra", "other"], "in the order done")
    }

    func testUpNextSkipsWhatYouFinished() throws {
        var book = try Fixtures.book()
        XCTAssertEqual(book.upNext(today: "2026-11-23")?.id, "sess_lower_a")
        XCTAssertEqual(book.upNext(today: "2026-11-24")?.id, "sess_mobility")
        let done = PerformedSession(id: "s", startedAt: "2026-11-23T08:00:00Z", endedAt: "2026-11-23T09:00:00Z",
                                    planned: "sess_lower_a")
        book = try Fixtures.book(sessions: [done])
        XCTAssertEqual(book.upNext(today: "2026-11-23")?.id, "sess_mobility")
        XCTAssertNil(book.upNext(today: "2027-03-01"))
    }

    func testDoneAsPlanned() throws {
        let lower = try session("sess_lower_a")
        let workout = try Fixtures.book().workout(lower)
        let squat = workout.slots[1]
        XCTAssertEqual(Prefill.asPlanned(squat, previous: nil, lastTime: nil),
                       ["reps": .exact(3), "load": .exact(100, unit: "kg"), "rpe": .exact(8), "tempo": .text("3010")])
        let lastRound = PerformedEffort(id: "p", activityId: "barbell_back_squat", performedAt: "2026-11-23T07:40:00Z",
                                        metrics: ["reps": .exact(5), "load": .exact(100, unit: "kg")])
        XCTAssertEqual(Prefill.asPlanned(squat, previous: lastRound, lastTime: nil)["reps"], .exact(5),
                       "5 is inside 3–5, so it carries over")
        let tooMany = PerformedEffort(id: "p", activityId: "barbell_back_squat", performedAt: "2026-11-23T07:40:00Z",
                                      metrics: ["reps": .exact(7)])
        XCTAssertEqual(Prefill.asPlanned(squat, previous: tooMany, lastTime: nil)["reps"], .exact(3))
        XCTAssertNil(Prefill.asPlanned(workout.slots[0], previous: nil, lastTime: nil)["rest"])

        let book = try Fixtures.book(efforts: logged([squat], in: lower,
                                                     metrics: ["reps": .exact(4), "load": .exact(100, unit: "kg")]))
        let now = book.workout(lower)
        let second = try XCTUnwrap(now.slots.first { $0.id == "e_squat:2" })
        XCTAssertEqual(now.previous(second)?.round, 1)
        XCTAssertEqual(book.asPlanned(second, in: now)["reps"], .exact(4))
    }

    func testDoneAsPlannedAtAnotherGymStartsFromYourLoadsThere() throws {
        let squat = try Fixtures.book().workout(session("sess_lower_a")).slots[1]
        let here: Metrics = ["reps": .exact(5), "load": .exact(90, unit: "kg")]
        XCTAssertEqual(Prefill.asPlanned(squat, previous: nil, lastTime: here)["load"], .exact(100, unit: "kg"))
        XCTAssertEqual(Prefill.asPlanned(squat, previous: nil, lastTime: here, atAnotherGym: true)["load"],
                       .exact(90, unit: "kg"))
        XCTAssertEqual(Prefill.asPlanned(squat, previous: nil, lastTime: nil, atAnotherGym: true)["load"],
                       .exact(100, unit: "kg"), "with no history there, the plan is all there is")

        // Planned for home, at the hotel: the hotel's last loads, unless they were from somewhere else again.
        var lower = try session("sess_lower_a")
        lower.payload.locationId = "home"
        let hotel = PerformedSession(id: "s", startedAt: "2026-11-23T08:00:00Z", planned: lower.id, locationId: "hotel")
        func book(_ last: LastTime) -> Book {
            Book(plannedSessions: [lower], sessions: [hotel], lastTimes: ["barbell_back_squat": last])
        }
        let sets: [Metrics] = [["reps": .exact(5), "load": .exact(80, unit: "kg")]]
        let there = book(LastTime(sets: sets, locationId: "hotel"))
        XCTAssertEqual(there.asPlanned(squat, in: there.workout(lower))["load"], .exact(80, unit: "kg"))
        let another = book(LastTime(sets: sets, locationId: "new_gym", elsewhere: true))
        XCTAssertEqual(another.asPlanned(squat, in: another.workout(lower))["load"], .exact(100, unit: "kg"))
    }

    func testASetAsksForItsOwnRepsAndWeightFromLastTime() throws {
        let effort = PlannedEffort(id: "e", activityId: "barbell_back_squat",
                                   metrics: ["reps": Measure(min: 5, max: 8), "load": .exact(185, unit: "[lb_av]")])
        let sets: [Metrics] = [8, 7].map { ["reps": .exact($0), "load": .exact(185, unit: "[lb_av]")] }
        let next = NextWeight(why: "more_reps", sets: sets, last: LastTime(sets: sets, date: "2026-11-23"))
        let workout = Workout(session: .planned([Block(id: "b", rounds: 3, efforts: [effort])]), weights: ["e": next])
        let reps = workout.slots.map { Prefill.asPlanned($0, next: next, previous: nil, lastTime: nil)["reps"] }
        XCTAssertEqual(reps, [.exact(8), .exact(7), .exact(7)], "a set more than last time takes the last one's")
        XCTAssertFalse(workout.slots.raised(workout.weights))
        XCTAssertEqual(workout.slots.lastTime(workout.weights), "Nov 23 · 185 lb × 8, 7")
    }

    func testNudges() {
        var metrics: Metrics = ["reps": .exact(5), "load": .exact(100, unit: "kg"), "rpe": .exact(9.5), "tempo": .text("3010")]
        metrics = Nudge.apply(metrics, "reps", -1)
        metrics = Nudge.apply(metrics, "load", 1)
        metrics = Nudge.apply(metrics, "rpe", 1)
        metrics = Nudge.apply(metrics, "rpe", 1)
        metrics = Nudge.apply(metrics, "tempo", 1)
        XCTAssertEqual(metrics, ["reps": .exact(4), "load": .exact(102.5, unit: "kg"), "rpe": .exact(10), "tempo": .text("3010")])
        XCTAssertEqual(Nudge.apply(["load": .exact(225, unit: "[lb_av]")], "load", 1), ["load": .exact(230, unit: "[lb_av]")])
        XCTAssertEqual(Nudge.apply(["reps": .exact(0)], "reps", -1), ["reps": .exact(0)])
        XCTAssertEqual(Nudge.apply(["duration": .exact(60, unit: "s")], "duration", 1), ["duration": .exact(65, unit: "s")])
        XCTAssertEqual(Nudge.apply(["load": Measure(unit: "[lb_av]")], "load", 1), ["load": .exact(5, unit: "[lb_av]")], "a first weight")
    }

    // MARK: Where you train

    func testWhereYouAre() throws {
        let home = Location(id: "home", payload: LocationPayload(name: "Home"))
        let hotel = Location(id: "hotel", payload: LocationPayload(name: "Hotel"))
        func settings(_ picked: JSONValue) -> [String: JSONValue] { ["current_location": picked] }
        var book = try Fixtures.book(locations: [home, hotel], settings: settings("gone"))
        XCTAssertNil(book.pickedLocationId, "a place you no longer have")

        book = try Fixtures.book(locations: [home, hotel], settings: settings("home"))
        XCTAssertEqual(book.currentLocationId, "home")

        let atHotel = PerformedSession(id: "s", startedAt: "2026-11-23T08:00:00Z", locationId: "hotel")
        book = try Fixtures.book(sessions: [atHotel], locations: [home, hotel], settings: settings("home"))
        XCTAssertEqual(book.currentLocationId, "hotel", "the session you're in")
        var lower = try session("sess_lower_a")
        XCTAssertFalse(book.plannedElsewhere(lower))
        lower.payload.locationId = "home"
        XCTAssertTrue(book.plannedElsewhere(lower))

        book = try Fixtures.book(locations: [Location(id: "home", payload: LocationPayload(name: "Home", equipment: []))],
                                 settings: settings("home"))
        XCTAssertEqual(book.missing(for: try XCTUnwrap(book.activity("pull_up"))), ["pull_up_bar"], "your own body you always have")
    }

    // MARK: Clocks

    func testRestCountdown() {
        let start = Date(timeIntervalSince1970: 0)
        let rest = Countdown(startedAt: start, seconds: 90)
        XCTAssertEqual(rest.remaining(at: start.addingTimeInterval(30)), 60)
        XCTAssertFalse(rest.isDone(at: start.addingTimeInterval(89)))
        XCTAssertTrue(rest.isDone(at: start.addingTimeInterval(90)))
        XCTAssertEqual(rest.adding(30).remaining(at: start.addingTimeInterval(90)), 30)
        XCTAssertEqual(rest.elapsed(at: start.addingTimeInterval(-1)), 0)
        XCTAssertEqual(rest.elapsed(at: start.addingTimeInterval(30)), 30)
        XCTAssertEqual(rest.elapsed(at: start.addingTimeInterval(120)), 90)
    }

    func testANorwegianFourByFourRunsOnTheIntervalClock() throws {
        let block = Block(id: "b_4x4", rounds: 4, metrics: ["rest": .exact(3, unit: "min")], efforts: [
            PlannedEffort(id: "e_4x4", activityId: "run", metrics: ["duration": .exact(4, unit: "min"),
                                                                    "heart_rate": Measure(min: 170, max: 180, unit: "/min")]),
        ])
        let workout = Workout(session: .planned([block]))
        XCTAssertTrue(workout.isIntervalBlock(block))
        let clock = try XCTUnwrap(IntervalClock(slots: workout.slots))
        XCTAssertEqual(clock.phases.map(\.kind), [.work, .rest, .work, .rest, .work, .rest, .work])
        XCTAssertEqual(clock.total, 4 * 240 + 3 * 180)
        XCTAssertEqual(clock.position(elapsed: 0)?.index, 0)
        XCTAssertEqual(clock.position(elapsed: 250)?.index, 1)
        XCTAssertEqual(clock.position(elapsed: 250)?.remaining, 170)
        XCTAssertNil(clock.position(elapsed: clock.total))
        XCTAssertEqual(clock.finishedSlots(elapsed: 239).count, 0)
        XCTAssertEqual(clock.finishedSlots(elapsed: 240).map(\.round), [1])
        XCTAssertEqual(clock.finishedSlots(elapsed: clock.total).map(\.round), [1, 2, 3, 4])
        XCTAssertEqual(Prefill.asPlanned(workout.slots[0], previous: nil, lastTime: nil), ["duration": .exact(4, unit: "min")],
                       "your heart rate is read, not made up")
    }

    func testAnEMOMAndHoldsOnEachSide() throws {
        let book = try Fixtures.book()
        let emom = book.workout(try session("sess_emom"))
        XCTAssertTrue(emom.isIntervalBlock(emom.session.blocks[0]))
        let clock = try XCTUnwrap(IntervalClock(slots: emom.slots))
        XCTAssertEqual(clock.phases.count, 10)
        XCTAssertEqual(clock.total, 600)
        XCTAssertEqual(emom.clock(["gone"] + emom.slots.map(\.id)), clock, "a slot no longer there is left out")
        XCTAssertEqual(emom.clock(emom.slots.reversed().map(\.id)), IntervalClock(slots: Array(emom.slots.reversed())))

        // The plan names each side of the couch stretch, so each is its own hold.
        let hips = book.workout(try session("sess_mobility"))
        XCTAssertFalse(hips.slots[0].perSide)
        // A unilateral hold with no side runs left then right, and logs once.
        let pigeon = Block(id: "b", efforts: [PlannedEffort(id: "e", activityId: "pigeon_stretch",
                                                            metrics: ["duration": .exact(45, unit: "s")])])
        let slots = Workout(session: .planned([pigeon]), library: book.activities).slots
        XCTAssertTrue(slots[0].perSide)
        let hold = try XCTUnwrap(IntervalClock(slots: slots))
        XCTAssertEqual(hold.phases.map(\.side), [.left, .right])
        XCTAssertEqual(hold.finishedSlots(elapsed: 45).count, 0)
        XCTAssertEqual(hold.finishedSlots(elapsed: 90).count, 1)
        XCTAssertNil(IntervalClock(slots: book.workout(try session("sess_upper")).slots), "reps aren't on a clock")

        XCTAssertEqual(emom.clockSlots(from: emom.slots[0])?.count, 10)
        XCTAssertEqual(hips.clockSlots(from: hips.slots[0])?.map(\.id),
                       ["e_couch_l:1", "e_couch_r:1", "e_couch_l:2", "e_couch_r:2"])
        let upper = book.workout(try session("sess_upper"))
        XCTAssertNil(upper.clockSlots(from: upper.slots[0]))
    }

    func testASessionLastsFromStartToEnd() {
        var session = PerformedSession(id: "s", startedAt: "2026-11-26T08:00:00-05:00")
        XCTAssertNil(session.duration)
        session.payload.time.end = "2026-11-26T14:10:00Z"
        XCTAssertEqual(session.duration, 4200)
    }
}

extension Record where Payload == PlannedSessionPayload {
    static func planned(_ blocks: [Block]) -> PlannedSession {
        PlannedSession(id: "s", payload: PlannedSessionPayload(time: RecordTime(start: "2026-11-28T00:00:00-05:00"), name: "Example", blocks: blocks))
    }
}
