import Foundation
import XCTest
@testable import ByobotKit

/// The numbers of a plan to type over, and what typing one changes.
final class TargetTests: XCTestCase {
    let library = [
        Activity(id: "outdoor_run", payload: ActivityPayload(name: "Outdoor Run", tags: ["cardio"])),
        Activity(id: "treadmill_run", payload: ActivityPayload(name: "Treadmill Run", tags: ["cardio"])),
        Activity(id: "barbell_bench_press", payload: ActivityPayload(name: "Bench Press", defaultMetrics: ["reps", "load"])),
    ]

    func workout(_ blocks: [Block]) -> Workout { Workout(session: .planned(blocks), library: library) }

    func run(_ metrics: Metrics, _ activity: String = "outdoor_run", rounds: Int? = nil) -> Workout {
        workout([Block(id: "b", rounds: rounds, metrics: rounds == nil ? nil : ["rest": .exact(90, unit: "s")],
                       efforts: [PlannedEffort(id: "e", activityId: activity, metrics: metrics)])])
    }

    func fields(_ workout: Workout, row: Int = 0) -> [TargetField] {
        workout.targets(of: workout.rows()[row]).flatMap(\.fields)
    }

    func field(_ workout: Workout, _ kind: TargetField.Kind) throws -> TargetField {
        try XCTUnwrap(fields(workout).first { $0.kind == kind })
    }

    func testIntervalsShowTheirNumbers() {
        let track = run(["distance": .exact(800, unit: "m"), "duration": Measure(min: 224, max: 232, unit: "s"),
                         "pace": .exact(450, unit: "s/[mi_i]")], rounds: 6)
        XCTAssertEqual(fields(track).map(\.label), ["Intervals", "Distance", "Target", "Rest", "Pace"])
        XCTAssertEqual(fields(track).map(\.value), ["6", "800", "3:44–3:52", "1:30", "7:30"])
        XCTAssertEqual(fields(track).map(\.unit), [nil, "m", nil, nil, "/ mi"])
        let tread = run(["duration": .exact(15, unit: "min"), "pace": .exact(600, unit: "s/[mi_i]"),
                         "incline": .exact(1, unit: "%")], "treadmill_run")
        XCTAssertEqual(fields(tread).map(\.label), ["Time", "Speed", "Incline"])
        XCTAssertEqual(fields(tread).map(\.value), ["15:00", "6.0", "1"])
    }

    func testTypingAnIntervalsNumbers() throws {
        let track = run(["distance": .exact(800, unit: "m"), "duration": Measure(min: 224, max: 232, unit: "s")], rounds: 6)
        XCTAssertEqual(track.changes(try field(track, .intervals), to: 8), [TargetChange(id: "b", rounds: 8)])
        XCTAssertEqual(track.changes(try field(track, .intervals), to: 0), [])
        XCTAssertEqual(track.changes(try field(track, .target), to: 220),
                       [TargetChange(id: "e", targets: ["duration": Measure(min: 216, max: 224, unit: "s")])], "as wide as before")
        XCTAssertEqual(track.changes(try field(track, .distance), to: 400), [TargetChange(id: "e", targets: [
            "distance": .exact(400, unit: "m"), "duration": Measure(min: 112, max: 116, unit: "s"),
        ])], "the same pace")
        XCTAssertEqual(track.changes(try field(track, .rest), to: 60), [TargetChange(id: "b", targets: ["rest": .exact(60, unit: "s")])])
        XCTAssertEqual(track.changes(try field(track, .rest), to: 0), [TargetChange(id: "b", targets: ["rest": Measure?.none])])
        XCTAssertEqual(track.changes(try field(track, .rest), to: 90), [], "nothing new")
    }

    func testATreadmillsSpeedIsSavedAsItsPace() throws {
        let tread = run(["duration": .exact(900, unit: "s"), "pace": .exact(600, unit: "s/[mi_i]")], "treadmill_run")
        XCTAssertEqual(tread.changes(try field(tread, .speed), to: 8),
                       [TargetChange(id: "e", targets: ["pace": .exact(450, unit: "s/[mi_i]")])])
        XCTAssertEqual(tread.changes(try field(tread, .speed), to: 0), [TargetChange(id: "e", targets: ["pace": Measure?.none])])
    }

    func testAnExercisesSetsAreTypedByRunOfTheSame() throws {
        func bench(_ id: String, _ reps: Double, _ load: Double, rounds: Int? = nil, warmup: Bool? = nil) -> Block {
            Block(id: "b_" + id, rounds: rounds, efforts: [PlannedEffort(
                id: id, activityId: "barbell_bench_press", warmup: warmup,
                metrics: ["reps": .exact(reps), "load": .exact(load, unit: "[lb_av]")])])
        }
        let lift = workout([bench("warm", 5, 95, warmup: true), bench("top", 5, 205), bench("back", 8, 175, rounds: 3),
                            bench("last", 8, 175)])
        let rows = lift.targets(of: lift.rows()[0])
        XCTAssertEqual(rows.map(\.label), ["W", "1", "2–4", "5"])
        let warmup: [TargetField.Kind] = [.sets, .reps, .load]
        XCTAssertEqual(rows.map { $0.fields.map(\.kind) }, [warmup] + Array(repeating: warmup + [.rest], count: 3))
        let load = Measure.exact(180, unit: "[lb_av]")
        XCTAssertEqual(lift.changes(rows[2].fields[2], to: 180), [TargetChange(id: "back", targets: ["load": load]),
                                                                TargetChange(id: "last", targets: ["load": load])])
        XCTAssertEqual(lift.changes(rows[1].fields[2], to: 210).map(\.id), ["top"], "the back-off sets keep theirs")
        XCTAssertEqual(lift.changes(rows[0].fields[1], to: 3).map(\.id), ["warm"])
        XCTAssertEqual(lift.changes(rows[2].fields[0], to: 4), [TargetChange(id: "b_back", rounds: 4)])
    }

    func testALiftWithNoWeightYetTakesOneInTheWorkoutsUnit() throws {
        let press = Block(id: "b", rounds: 3, efforts: [PlannedEffort(id: "e", activityId: "barbell_bench_press",
                                                                     metrics: ["reps": Measure(min: 8, max: 10)])])
        let other = Block(id: "c", efforts: [PlannedEffort(id: "f", activityId: "dip", metrics: [
            "reps": .exact(5), "load": .exact(25, unit: "[lb_av]"),
        ])])
        let lift = workout([press, other])
        XCTAssertEqual(fields(lift).map(\.value), ["3", "8–10", "–", "0:00"])
        XCTAssertEqual(lift.changes(try field(lift, .load), to: 135),
                       [TargetChange(id: "e", targets: ["load": .exact(135, unit: "[lb_av]")])])
        XCTAssertEqual(lift.changes(try field(lift, .reps), to: 9), [TargetChange(id: "e", targets: ["reps": .exact(9)])])
    }
}
