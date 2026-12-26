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

    /// Drills, then bench with warm-up sets, a top set and back-offs, then a superset.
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
        XCTAssertEqual(workout.targets(of: workout.rows[0]).map(\.label), ["L", "R"])
        let glance = workout.glance(rest: nil, clock: nil, heartRate: nil).now
        XCTAssertEqual([glance.caption, glance.detail], ["Set 1 of 2", "30 s · right side"])

        let one = Workout(session: .planned([Block(id: "b", rounds: 3, efforts: [side(.both, "e")])]))
        XCTAssertEqual(one.slots.sets.count, 3)
    }

    func testTheWorkoutIsTheWarmUpThenAPageForEachExerciseOrSuperset() {
        let stations = upper.stations
        XCTAssertEqual(stations.map(\.kind), [.warmUp, .exercise, .superset])
        XCTAssertEqual(stations[0].activities.map(\.number), [0, 0])
        XCTAssertEqual(stations[1].blocks.map(\.id), ["bench_warm", "bench_top", "bench_back"])
        XCTAssertEqual(stations[1].slots.map(\.id), ["w1:1", "w2:1", "top:1", "back:1", "back:2", "back:3"])
        XCTAssertEqual(stations[1].warmUps.count, 2)
        XCTAssertEqual(stations[1].activities.map(\.number), [1])
        XCTAssertEqual(stations[2].activities.map(\.number), [2, 3])
        XCTAssertEqual(stations[2].rounds.map { $0.map(\.id) }, [["row:1", "press:1"], ["row:2", "press:2"]])
    }

    func testAFirstBlockOfTheNextExercisesWarmUpSetsIsNoWarmUpPage() {
        let bench = workout([
            Block(id: "bench_warm", efforts: [effort("w1", "barbell_bench_press", reps: 10, load: 45, warmup: true)]),
            Block(id: "bench", rounds: 3, efforts: [effort("work", "barbell_bench_press", reps: 5, load: 185)]),
        ])
        XCTAssertEqual(bench.stations.map(\.kind), [.exercise])
        XCTAssertEqual(bench.stations[0].slots.count, 4)
    }

    func testAnEditCarriesOnlyToSetsPlannedTheSame() {
        let workout = upper
        let bench = workout.stations[1]
        let planned = { (slot: Slot) in slot.effort.metrics ?? [:] }
        let top = bench.slots[2]
        let heavier = Carry.apply("load", .exact(210, unit: "[lb_av]"), to: top, in: bench, drafts: [:], planned: planned)
        XCTAssertEqual(Set(heavier.keys), ["top:1"], "a top set's change leaves the back-offs alone")

        let backOff = bench.slots[3]
        let lighter = Carry.apply("load", .exact(170, unit: "[lb_av]"), to: backOff, in: bench, drafts: [:],
                                  planned: planned)
        XCTAssertEqual(Set(lighter.keys), ["back:1", "back:2", "back:3"])
        XCTAssertEqual(lighter["back:3"]?["reps"], .exact(8), "the rest of each set stays as planned")

        let fewer = Carry.apply("reps", .exact(3), to: bench.slots[0], in: bench, drafts: [:], planned: planned)
        XCTAssertEqual(Set(fewer.keys), ["w1:1"], "warm-ups keep their own")
    }

    func testEachWayOfPickingEffortSavesRepsInReserve() {
        XCTAssertEqual(EffortScale.feel.choices.map(\.rir), [3, 1, 0])
        XCTAssertEqual(EffortScale.rpe.choices.first { $0.title == "8" }?.rir, 2)
        XCTAssertEqual(EffortScale.feel.choice(for: 2)?.title, "Solid")
        XCTAssertEqual(EffortScale.rir.choice(for: 7)?.title, "5+")
    }
}
