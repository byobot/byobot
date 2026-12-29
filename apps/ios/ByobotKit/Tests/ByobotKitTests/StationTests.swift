import Foundation
import XCTest
@testable import ByobotKit

final class StationTests: XCTestCase {
    private func effort(_ id: String, _ activity: String, reps: Double, load: Double? = nil, warmup: Bool = false)
        -> PlannedEffort {
        var metrics: Metrics = ["reps": .exact(reps)]
        if let load { metrics["load"] = .exact(load, unit: "[lb_av]") }
        return PlannedEffort(id: id, activityId: activity, warmup: warmup ? true : nil, metrics: metrics)
    }

    private func workout(_ blocks: [Block]) -> Workout {
        let payload = PlannedSessionPayload(time: RecordTime(start: "2026-12-21T00:00:00-05:00"), name: "Upper A",
                                            blocks: blocks)
        return Workout(session: PlannedSession(id: "upper", payload: payload))
    }

    /// Drills, then bench with warmup sets, a top set and back-offs, then a superset.
    private var upper: Workout {
        workout([
            Block(id: "warm", efforts: [effort("cat", "cat_cow", reps: 8, warmup: true),
                                        effort("swing", "leg_swing", reps: 10, warmup: true)]),
            Block(id: "bench_warm", efforts: [effort("w1", "barbell_bench_press", reps: 10, load: 45, warmup: true),
                                              effort("w2", "barbell_bench_press", reps: 5, load: 95, warmup: true)]),
            Block(id: "bench_top", efforts: [effort("top", "barbell_bench_press", reps: 5, load: 205)]),
            Block(id: "bench_back", rounds: 3, efforts: [effort("back", "barbell_bench_press", reps: 8, load: 175)]),
            Block(id: "pair", rounds: 2, efforts: [effort("row", "barbell_bent_over_row", reps: 8),
                                                   effort("press", "dumbbell_shoulder_press", reps: 10)]),
        ])
    }

    func testALeftAndARightSideAreOneSet() throws {
        func side(_ side: Side, _ id: String) -> PlannedEffort {
            PlannedEffort(id: id, activityId: "side_plank", side: side, metrics: ["duration": .exact(30, unit: "s")])
        }
        let block = Block(id: "b", rounds: 2, efforts: [side(.left, "l"), side(.right, "r")])
        let left = PerformedEffort(id: "p", activityId: "side_plank", performedAt: "2026-11-28T08:00:00Z", planned: "s",
                                   part: "l", round: 1)
        let workout = Workout(session: .planned([block]), logged: ["l": [1: left]])
        XCTAssertEqual(workout.slots.sets.map { $0.map(\.id) }, [["l:1", "r:1"], ["l:2", "r:2"]])
        XCTAssertEqual(workout.sets.total, 2)
        XCTAssertEqual(workout.sets.done, 0, "a set is done once both sides are")
        XCTAssertEqual(workout.targets(of: workout.rows()[0]).map(\.label), ["L", "R"])
        let glance = workout.glance(rest: nil, clock: nil, heartRate: nil).now
        XCTAssertEqual([glance.caption, glance.detail], ["Set 1 of 2", "30 s · right side"])

        let one = Workout(session: .planned([Block(id: "b", rounds: 3, efforts: [side(.both, "e")])]))
        XCTAssertEqual(one.slots.sets.count, 3)
    }

    func testTheWorkoutIsTheWarmupThenAPageForEachExerciseOrSuperset() {
        let stations = upper.stations
        XCTAssertEqual(stations.map(\.kind), [.warmup, .exercise, .superset])
        XCTAssertEqual(stations[0].activities.map(\.number), [0, 0])
        XCTAssertEqual(stations[1].blocks.map(\.id), ["bench_warm", "bench_top", "bench_back"])
        XCTAssertEqual(stations[1].slots.map(\.id), ["w1:1", "w2:1", "top:1", "back:1", "back:2", "back:3"])
        XCTAssertEqual(stations[1].warmups.count, 2)
        XCTAssertEqual(stations[1].activities.map(\.number), [1])
        XCTAssertEqual(stations[2].activities.map(\.number), [2, 3])
        XCTAssertEqual(stations[2].rounds.map { $0.map(\.id) }, [["row:1", "press:1"], ["row:2", "press:2"]])
    }

    func testAFirstBlockOfTheNextExercisesWarmupSetsIsNoWarmupPage() {
        let bench = workout([
            Block(id: "bench_warm", efforts: [effort("w1", "barbell_bench_press", reps: 10, load: 45, warmup: true)]),
            Block(id: "bench", rounds: 3, efforts: [effort("work", "barbell_bench_press", reps: 5, load: 185)]),
        ])
        XCTAssertEqual(bench.stations.map(\.kind), [.exercise])
        XCTAssertEqual(bench.stations[0].slots.count, 4)
    }

    /// `blocks` with `done` logged as `activity`, and the efforts in `from` swapped from what they were planned as.
    private func swapped(_ blocks: [Block], _ done: [String: [Int]], as activity: String, from: [String: String]) -> Workout {
        Workout(session: .planned(blocks), swappedFrom: from, logged: Fixtures.logged(done, in: blocks, as: activity))
    }

    func testASetDoneBeforeASwapStaysTheExerciseItWasDoneAs() {
        let squat = Block(id: "legs", rounds: 3, efforts: [effort("e", "barbell_back_squat", reps: 10)])
        let workout = swapped([squat], ["e": [1]], as: "walking_lunge", from: ["e": "walking_lunge"])
        let (lunge, now) = (workout.stations[0], workout.stations[1])
        XCTAssertEqual(workout.stations.count, 2)
        XCTAssertEqual(lunge.activities.map(\.id), ["walking_lunge"])
        XCTAssertEqual(lunge.slots.map(\.id), ["e:1"])
        XCTAssertTrue(lunge.done && lunge.beforeSwap)
        XCTAssertNil(lunge.slots[0].plannedActivityId, "it's what was planned")
        XCTAssertEqual(now.id, "legs", "the page you're on becomes the new exercise")
        XCTAssertEqual(now.activities.map(\.id), ["barbell_back_squat"])
        XCTAssertEqual(now.slots.map(\.id), ["e:2", "e:3"])
        XCTAssertEqual(now.slots.map(\.plannedActivityId), ["walking_lunge", "walking_lunge"])
        XCTAssertFalse(now.beforeSwap)
        XCTAssertEqual(workout.stations.map { $0.activities.map(\.number) }, [[1], [2]])
        XCTAssertEqual(workout.next?.id, "e:2")
        XCTAssertEqual(workout.roundsDone(in: "legs"), 1)
        XCTAssertEqual(workout.glance(rest: nil, clock: nil, heartRate: nil).now.caption, "Set 1 of 2")

        let exercises = workout.exercises
        XCTAssertEqual(exercises.map(\.total), [1, 2])
        XCTAssertEqual(exercises.map(\.plannedActivityId), [nil, "walking_lunge"])
        XCTAssertEqual(Set(exercises.map(\.id)).count, 2)
        let recap = workout.recap(workout.logged.values.flatMap(\.values), lifted: 0, lastTimes: [:])
        XCTAssertEqual(recap.items.map(\.id), ["walking_lunge", "barbell_back_squat"])
        XCTAssertEqual(recap.items.map(\.left), [nil, "2 sets left"])
        XCTAssertEqual(recap.setsDone, 1)
    }

    func testSwappingBackPutsTheSetsTogetherAgain() {
        let lunge = Block(id: "legs", rounds: 3, efforts: [effort("e", "walking_lunge", reps: 10)])
        let back = swapped([lunge], ["e": [1]], as: "walking_lunge", from: [:])
        XCTAssertEqual(back.stations.map { $0.slots.map(\.id) }, [["e:1", "e:2", "e:3"]])
    }

    func testASquatDoneBetweenTwoLungesIsAnExerciseOfItsOwn() {
        let lunge = Block(id: "legs", rounds: 3, efforts: [effort("e", "walking_lunge", reps: 10)])
        var logged = Fixtures.logged(["e": [1]], in: [lunge])
        logged["e"]?[2] = Fixtures.logged(["e": [2]], in: [lunge], as: "barbell_back_squat")["e"]?[2]
        let between = Workout(session: .planned([lunge]), logged: logged)
        XCTAssertEqual(between.stations.map { $0.slots.map(\.id) }, [["e:2"], ["e:1", "e:3"]])
    }

    func testAWarmupAddedAfterASwapStaysWithTheNewExercise() {
        let warmup = Block(id: "warm", efforts: [effort("w", "barbell_back_squat", reps: 5, warmup: true)])
        let squat = Block(id: "legs", rounds: 3, efforts: [effort("e", "barbell_back_squat", reps: 10)])
        let press = Block(id: "press", efforts: [effort("p", "dumbbell_shoulder_press", reps: 10)])
        let added = swapped([press, warmup, squat], ["e": [1]], as: "walking_lunge", from: ["e": "walking_lunge"])
        XCTAssertEqual(added.stations.map { $0.slots.map(\.id) }, [["p:1"], ["e:1"], ["w:1", "e:2", "e:3"]])
    }

    func testWarmupAndWorkingSetsDoneBeforeASwapAreOneExercise() {
        let press = Block(id: "press", efforts: [effort("p", "dumbbell_shoulder_press", reps: 10)])
        let squat = Block(id: "legs", rounds: 3, efforts: [effort("e", "barbell_back_squat", reps: 10)])
        let before = [press, Block(id: "warm", efforts: [effort("w", "walking_lunge", reps: 5, warmup: true)]), squat]
        let done = swapped(before, ["w": [1], "e": [1]], as: "walking_lunge", from: ["e": "walking_lunge"])
        XCTAssertEqual(done.stations.map { $0.slots.map(\.id) }, [["p:1"], ["w:1", "e:1"], ["e:2", "e:3"]])
    }

    func testASupersetsRoundsBeforeASwapAreASupersetOfTheirOwn() {
        let pair = Block(id: "pair", rounds: 3, efforts: [effort("a", "dumbbell_row", reps: 8), effort("b", "push_up", reps: 10)])
        var logged = Fixtures.logged(["b": [1]], in: [pair])
        logged.merge(Fixtures.logged(["a": [1]], in: [pair], as: "barbell_bent_over_row")) { $1 }
        let workout = Workout(session: .planned([pair]), swappedFrom: ["a": "barbell_bent_over_row"], logged: logged)
        XCTAssertEqual(workout.stations.map(\.kind), [.superset, .superset])
        XCTAssertEqual(workout.stations.map { $0.activities.map(\.id) },
                       [["barbell_bent_over_row", "push_up"], ["dumbbell_row", "push_up"]])
        XCTAssertEqual(workout.stations[1].rounds.map { $0.map(\.id) }, [["a:2", "b:2"], ["a:3", "b:3"]])
        XCTAssertTrue(workout.stations[0].done)
    }

    func testANumberTypedForOneExerciseIsNotTheNextOnes() {
        let lunge = Block(id: "legs", rounds: 2, efforts: [effort("e", "walking_lunge", reps: 10, load: 12)])
        let page = workout([lunge]).stations[0]
        let drafts = Carry.apply("load", .exact(14, unit: "kg"), to: page.slots[0], in: page, drafts: [:]) { $0.effort.metrics ?? [:] }
        let squat = Block(id: "legs", rounds: 2, efforts: [effort("e", "barbell_back_squat", reps: 10)])
        let now = swapped([squat], ["e": [1]], as: "walking_lunge", from: ["e": "walking_lunge"])
        XCTAssertNotNil(drafts[page.slots[1].draftId])
        XCTAssertNil(drafts[now.stations[1].slots[0].draftId])
    }

    func testAnEditCarriesOnlyToSetsPlannedTheSame() {
        let workout = upper
        let bench = workout.stations[1]
        let planned = { (slot: Slot) in slot.effort.metrics ?? [:] }
        let top = bench.slots[2]
        let heavier = Carry.apply("load", .exact(210, unit: "[lb_av]"), to: top, in: bench, drafts: [:], planned: planned)
        XCTAssertEqual(Set(heavier.keys), ["top:1:barbell_bench_press"], "a top set's change leaves the back-offs alone")

        let backOff = bench.slots[3]
        let lighter = Carry.apply("load", .exact(170, unit: "[lb_av]"), to: backOff, in: bench, drafts: [:],
                                  planned: planned)
        XCTAssertEqual(Set(lighter.keys), Set((1...3).map { "back:\($0):barbell_bench_press" }))
        XCTAssertEqual(lighter["back:3:barbell_bench_press"]?["reps"], .exact(8), "the rest of each set stays as planned")

        let fewer = Carry.apply("reps", .exact(3), to: bench.slots[0], in: bench, drafts: [:], planned: planned)
        XCTAssertEqual(Set(fewer.keys), ["w1:1:barbell_bench_press"], "warmups keep their own")
    }

    func testEachWayOfPickingEffortSavesRepsInReserve() {
        XCTAssertEqual(EffortScale.feel.choices.map(\.rir), [3, 1, 0])
        XCTAssertEqual(EffortScale.rpe.choices.first { $0.title == "8" }?.rir, 2)
        XCTAssertEqual(EffortScale.feel.choice(for: 2)?.title, "Solid")
        XCTAssertEqual(EffortScale.rir.choice(for: 7)?.title, "5+")
    }
}
