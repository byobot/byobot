import Foundation
import XCTest
@testable import ByobotKit

/// What the finish page says about a workout.
final class RecapTests: XCTestCase {
    private let library = [
        Activity(id: "outdoor_run", payload: ActivityPayload(name: "Outdoor Run", tags: ["cardio"])),
        Activity(id: "barbell_back_squat", payload: ActivityPayload(name: "Barbell Back Squat")),
        Activity(id: "side_plank", payload: ActivityPayload(name: "Side Plank")),
        Activity(id: "pull_up", payload: ActivityPayload(name: "Pull-up")),
        Activity(id: "face_pull", payload: ActivityPayload(name: "Face Pull")),
        Activity(id: "cat_cow", payload: ActivityPayload(name: "Cat Cow")),
    ]

    private func block(_ id: String, _ activity: String, rounds: Int = 1, warmup: Bool = false, metrics: Metrics = [:]) -> Block {
        Block(id: "b_\(id)", rounds: rounds, efforts: [PlannedEffort(id: id, activityId: activity,
                                                                     warmup: warmup ? true : nil, metrics: metrics)])
    }

    private func set(_ reps: Double, _ load: Double? = nil, unit: String = "kg") -> Metrics {
        var out: Metrics = ["reps": .exact(reps)]
        if let load { out["load"] = .exact(load, unit: unit) }
        return out
    }

    private func time(_ seconds: Double, meters: Double? = nil, bpm: Double? = nil) -> Metrics {
        var out: Metrics = ["duration": .exact(seconds, unit: "s")]
        if let meters { out["distance"] = .exact(meters, unit: "m") }
        if let bpm { out["heart_rate"] = .exact(bpm, unit: "/min") }
        return out
    }

    /// `blocks` with what was logged for each planned effort, round by round, and `extras` outside the plan.
    private func recap(_ blocks: [Block], _ done: [String: [Metrics]] = [:], extras: [PerformedEffort] = [],
                       lifted: Double = 0, last: [String: LastTime] = [:]) -> Recap {
        var logged: [String: [Int: PerformedEffort]] = [:]
        for effort in blocks.flatMap(\.efforts) {
            for (i, metrics) in (done[effort.id] ?? []).enumerated() {
                var set = PerformedEffort(id: "\(effort.id)\(i)", activityId: effort.activityId,
                                          performedAt: "2026-12-22T12:00:00Z", planned: "s", part: effort.id, round: i + 1,
                                          metrics: metrics)
                set.payload.warmup = effort.warmup
                logged[effort.id, default: [:]][i + 1] = set
            }
        }
        let workout = Workout(session: .planned(blocks), logged: logged, library: library)
        return workout.recap(logged.values.flatMap(\.values) + extras, lifted: lifted, lastTimes: last)
    }

    private func squats(_ now: [Metrics], last: [Metrics], elsewhere: Bool = false) -> Recap.Item? {
        recap([block("squat", "barbell_back_squat", rounds: now.count)], ["squat": now],
              last: ["barbell_back_squat": LastTime(sets: last, elsewhere: elsewhere, date: "2026-12-17")]).items.first
    }

    /// `Dec 17`, or as this Mac's region writes it.
    private func day(_ day: Int) -> String {
        LocalDate.date("2026-12-\(day)")?.formatted(.dateTime.month(.abbreviated).day()) ?? ""
    }

    func testAnExerciseReadsBesideTheLastTime() {
        let item = squats([set(5, 140), set(5, 140), set(4, 140)], last: [set(5, 135), set(5, 135), set(5, 135)])
        XCTAssertEqual(item?.name, "Barbell Back Squat")
        XCTAssertEqual(item?.done, "140 kg × 5, 5, 4")
        XCTAssertEqual(item?.last, "\(day(17)) · 135 kg × 5, 5, 5")
        XCTAssertEqual(item?.change, .up("5 kg"), "a heavier top set, whatever its reps")
        XCTAssertNil(item?.left)
        XCTAssertEqual(squats([set(5, 100), set(8, 90), set(8, 90)], last: [])?.done, "100 kg × 5 · 90 kg × 8, 8")
        XCTAssertEqual(squats([set(8), set(7)], last: [])?.done, "8, 7 reps")
        XCTAssertEqual(squats([time(45), time(60)], last: [])?.done, "0:45, 1:00")
    }

    func testWhatChanged() {
        XCTAssertEqual(squats([set(8, 100), set(8, 100)], last: [set(8, 100), set(7, 100)])?.change, .up("1 rep"))
        XCTAssertEqual(squats([set(8, 100), set(6, 100)], last: [set(8, 100), set(8, 100)])?.change, .down("2 reps"))
        XCTAssertEqual(squats([set(8, 100)], last: [set(8, 105)])?.change, .down("5 kg"))
        XCTAssertEqual(squats([set(8, 225, unit: "[lb_av]")], last: [set(8, 100)])?.change, .up("4.5 lb"))
        XCTAssertEqual(squats([set(8, 100), set(8, 100)], last: [set(8, 100)])?.change, .up("1 set"))
        XCTAssertEqual(squats([time(50)], last: [time(45)])?.change, .up("5 s"))
        XCTAssertNil(squats([set(8, 100)], last: [set(8, 100)])?.change)
        XCTAssertEqual(squats([set(8, 100)], last: [])?.change, .new)
        let away = squats([set(8, 100)], last: [set(8, 90)], elsewhere: true)
        XCTAssertNil(away?.change, "another gym's weights don't compare")
        XCTAssertNil(away?.last)
    }

    func testSetsLeftAndDrills() {
        let out = recap([block("drill", "cat_cow", warmup: true), block("squat", "barbell_back_squat", rounds: 3),
                         block("pull", "pull_up", rounds: 2)],
                        ["drill": [set(8)], "squat": [set(5, 80), set(5, 80), set(5, 80)], "pull": [set(6)]],
                        lifted: 1200, last: ["pull_up": LastTime(sets: [set(5)])])
        XCTAssertEqual(out.unfinished.map(\.id), ["pull_up"])
        XCTAssertEqual(out.items[1].done, "6 reps")
        XCTAssertEqual(out.items[1].left, "1 set left")
        XCTAssertNil(out.items[1].change, "nothing to compare until it's done")
        XCTAssertEqual(out.asides.map(\.value), ["1 drill"])
        XCTAssertEqual(out.totals(after: 38 * 60), "1,200 kg · 4 of 5 sets · 38 min")
        XCTAssertEqual(out.comparison(turn: 1, after: 0)?.soFar, "98 corgis so far.")
    }

    func testBothSidesAreOneSetOnBothDays() {
        let plank = { (id: String, side: Side) in PlannedEffort(id: id, activityId: "side_plank", side: side) }
        let sides = Block(id: "plank", rounds: 2, efforts: [plank("left", .left), plank("right", .right)])
        let out = recap([sides], ["left": [time(30), time(30)], "right": [time(30), time(25)]],
                        last: ["side_plank": LastTime(sets: [time(30), time(30), time(30), time(30)], date: "2026-12-17")])
        XCTAssertEqual(out.items[0].done, "0:30, 0:25")
        XCTAssertEqual(out.items[0].last, "\(day(17)) · 0:30, 0:30")
        XCTAssertEqual(out.items[0].change, .down("5 s"))
        XCTAssertEqual(out.sets, 2)
    }

    func testSetsOutsideThePlanCount() {
        let pull = PerformedEffort(id: "extra", activityId: "face_pull", performedAt: "2026-12-22T12:30:00Z", metrics: set(12, 20))
        let ran = PerformedEffort(id: "ran", activityId: "outdoor_run", performedAt: "2026-12-22T12:40:00Z",
                                  metrics: time(1500, meters: 5000, bpm: 150))
        let out = recap([], extras: [pull, ran], lifted: 240)
        XCTAssertEqual(out.items.map(\.name), ["Face Pull", "Outdoor Run"])
        XCTAssertEqual(out.items[1].done, "5000 m · 25:00 · 150 bpm")
        XCTAssertEqual(out.totals(after: 3000), "240 kg · 1 set · 5,000 m · 50 min · 150 bpm")
        XCTAssertNil(out.items[0].change, "it isn't known whether it's new")
    }

    func testIntervalsAgainstTheirTargetAndTheLastTime() {
        let track = [
            block("warm", "outdoor_run", warmup: true, metrics: time(600)),
            block("rep", "outdoor_run", rounds: 3, metrics: ["distance": .exact(800, unit: "m"),
                                                             "duration": Measure(min: 224, max: 232, unit: "s")]),
        ]
        let last = ["outdoor_run": LastTime(sets: [time(232, meters: 800), time(233, meters: 800), time(90, meters: 400)],
                                            date: "2026-12-19")]
        let out = recap(track, ["warm": [time(600, bpm: 130)],
                                "rep": [time(228, meters: 800, bpm: 160), time(224, meters: 800), time(240, meters: 800)]],
                        last: last)
        XCTAssertEqual(out.items.map(\.name), ["Outdoor Run"])
        XCTAssertEqual(out.items[0].done, "3 × 800 m · 3:51 average")
        XCTAssertEqual(out.items[0].last, "\(day(19)) · 3:53 average", "without the 400")
        XCTAssertEqual(out.items[0].change, .up("2 s faster"))
        XCTAssertEqual(out.items[0].intervals.map(\.result), [.onTarget, .onTarget, .slow(8)])
        XCTAssertEqual(out.items[0].onTarget, "2 of 3 in 3:44–3:52")
        XCTAssertFalse(out.items[0].allOnTarget)
        XCTAssertEqual(out.items[0].around, "10:00 warmup")
        XCTAssertTrue(out.asides.isEmpty)
        XCTAssertEqual(out.heartRate, 138, "by each step's time, without the ones the strap was off for")
        XCTAssertEqual(out.totals(after: 1500), "2,400 m · 25 min · 138 bpm")
        XCTAssertEqual(out.comparison(turn: 0, after: 1500)?.finished, "You ran past 9 Titanics.")

        let begun = recap(track, ["warm": [time(600)]], last: last)
        XCTAssertEqual(begun.unfinished.map(\.left), ["3 intervals left"])
        XCTAssertEqual(begun.comparison(turn: 0, after: 600)?.scene, "station")
    }

    func testARunByTime() {
        let easy = [block("run", "outdoor_run", metrics: time(1800))]
        let out = recap(easy, ["run": [time(1800, bpm: 141)]],
                        last: ["outdoor_run": LastTime(sets: [time(1800, bpm: 144)], date: "2026-12-19")])
        XCTAssertEqual(out.items[0].name, "Outdoor Run")
        XCTAssertEqual(out.items[0].done, "30:00 · 141 bpm")
        XCTAssertEqual(out.items[0].last, "\(day(19)) · 30:00 · 144 bpm")
        XCTAssertNil(out.items[0].change)
        XCTAssertEqual(out.comparison(turn: 0, after: 1800)?.finished.prefix(30), "You ran while the space statio")
        XCTAssertEqual(recap(easy).items[0].left, "30:00 left")
    }

    func testNothingLoggedSaysNothing() {
        let out = recap([block("squat", "barbell_back_squat", rounds: 3)])
        XCTAssertFalse(out.begun)
        XCTAssertNil(out.comparison(turn: 0, after: 600))
        XCTAssertEqual(out.totals(after: 60), "0 of 3 sets · 1 min")
        XCTAssertNil(out.items[0].done)
    }
}
