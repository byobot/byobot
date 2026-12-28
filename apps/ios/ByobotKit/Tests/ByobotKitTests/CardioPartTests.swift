import Foundation
import XCTest
@testable import ByobotKit

/// The parts of a cardio: which belong together, what each can be, and what adding, turning and swapping one does.
final class CardioPartTests: XCTestCase {
    private func cardio(_ id: String, _ name: String, _ logs: [String], _ equipment: [String]? = nil) -> Activity {
        Activity(id: id, payload: ActivityPayload(name: name, tags: ["cardio"], defaultMetrics: ["duration"] + logs, equipment: equipment))
    }

    private lazy var library = [
        cardio("treadmill_run", "Treadmill Run", ["distance", "pace", "incline"], ["treadmill"]),
        cardio("treadmill_walk", "Treadmill Walk", ["distance", "pace", "incline"], ["treadmill"]),
        cardio("exercise_bike", "Exercise Bike", ["distance", "power"], ["exercise_bike"]),
        cardio("rower", "Rower", ["distance", "pace", "power"], ["rower"]),
        cardio("stair_climber", "Stair Climber", [], ["stair_climber"]),
        Activity(id: "ab_wheel", payload: ActivityPayload(name: "Ab Wheel Rollout", defaultMetrics: ["reps"])),
        Activity(id: "cat_cow", payload: ActivityPayload(name: "Cat Cow", defaultMetrics: ["reps"])),
    ]

    private func block(_ id: String, _ activity: String, _ seconds: Double = 1200, rounds: Int? = nil, warmup: Bool = false) -> Block {
        Block(id: id, rounds: rounds, metrics: rounds == nil ? nil : ["rest": .exact(60, unit: "s")], efforts: [
            PlannedEffort(id: "e_" + id, activityId: activity, warmup: warmup ? true : nil,
                          metrics: ["duration": .exact(seconds, unit: "s")]),
        ])
    }

    private lazy var walk = block("walk", "treadmill_walk", 300, warmup: true)
    private lazy var intervals = block("intervals", "treadmill_run", 240, rounds: 4)
    private lazy var cool = block("cool", "treadmill_walk", 300, warmup: true)
    private lazy var bike = block("bike", "exercise_bike")
    private lazy var wheel = Block(id: "wheel", rounds: 3, efforts: [PlannedEffort(id: "e_wheel", activityId: "ab_wheel",
                                                                                  metrics: ["reps": .exact(10)])])

    private func workout(_ blocks: [Block], done: [String: [Int]] = [:], as activity: String? = nil) -> Workout {
        Workout(session: .planned(blocks), logged: Fixtures.logged(done, in: blocks, as: activity), library: library)
    }

    private func grouped(_ blocks: [Block]) -> [[String]] { workout(blocks).stations.map { $0.blocks.map(\.id) } }

    private func part(_ id: String, in workout: Workout) throws -> CardioPart {
        try XCTUnwrap(workout.cardio.flatMap(\.parts).first { $0.id == id })
    }

    /// `blocks` with the part `id` turned into `kind`.
    private func turned(_ id: String, into kind: CardioPart.Kind, in blocks: [Block], last: [Metrics] = []) throws -> Workout {
        let before = workout(blocks)
        let edit = before.turn(try part(id, in: before), into: kind, last: last)
        var out = blocks
        for change in edit.changes {
            for b in out.indices {
                if out[b].id == change.id {
                    if let rounds = change.rounds { out[b].rounds = rounds }
                    out[b].metrics = (out[b].metrics ?? [:]).merging(change.targets.compactMapValues { $0 }) { $1 }
                        .filter { change.targets[$0.key] != .some(nil) }
                }
                for e in out[b].efforts.indices where out[b].efforts[e].id == change.id {
                    if let warmup = change.warmup { out[b].efforts[e].warmup = warmup ? true : nil }
                    out[b].efforts[e].metrics = (out[b].efforts[e].metrics ?? [:]).merging(change.targets.compactMapValues { $0 }) { $1 }
                        .filter { change.targets[$0.key] != .some(nil) }
                }
            }
        }
        for move in edit.moves {
            out.insert(out.remove(at: try XCTUnwrap(out.firstIndex { $0.id == move.id })), at: move.position - 1)
        }
        return workout(out)
    }

    func testACardioIsItsWarmupItsWorkAndItsCooldown() {
        XCTAssertEqual(grouped([walk, intervals, cool, wheel]), [["walk", "intervals", "cool"], ["wheel"]])
        XCTAssertEqual(grouped([walk, intervals, wheel, bike]), [["walk", "intervals"], ["wheel"], ["bike"]])
        XCTAssertEqual(grouped([intervals, bike]), [["intervals"], ["bike"]], "another activity is another exercise")
        let steady = block("steady", "treadmill_run")
        XCTAssertEqual(grouped([walk, steady, intervals, cool]), [["walk", "steady", "intervals", "cool"]])
        XCTAssertEqual(grouped([walk]), [["walk"]])
    }

    func testBetweenTwoCardiosOneCoolsDownAndTheNextWarmsUp() {
        let spin = block("spin", "exercise_bike", 300, warmup: true)
        XCTAssertEqual(grouped([intervals, cool, bike]), [["intervals", "cool"], ["bike"]])
        XCTAssertEqual(grouped([intervals, cool, spin, bike]), [["intervals", "cool"], ["spin", "bike"]])
        XCTAssertEqual(grouped([intervals, spin, bike]), [["intervals"], ["spin", "bike"]], "an easy ride is the bike's")
    }

    func testACardioIsNamedForItsWork() throws {
        let run = workout([walk, intervals, cool, wheel])
        let plan = try XCTUnwrap(run.cardio.first)
        XCTAssertEqual(plan.name, "Treadmill Run")
        XCTAssertEqual(plan.amount, "4 × 4:00")
        XCTAssertEqual(plan.progress, "29 min")
        XCTAssertEqual(plan.parts.map(\.other), ["Treadmill Walk", nil, "Treadmill Walk"])
        XCTAssertEqual(plan.steps.first?.caption, "WARMUP · TREADMILL WALK")
        XCTAssertEqual(plan.steps[1].caption, "INTERVAL 1 OF 4")
        XCTAssertEqual(plan.steps.last?.plan, "Treadmill Walk · 5:00")
        XCTAssertEqual(run.size, "29 min cardio · 3 sets")
        XCTAssertEqual(workout([walk, intervals], done: ["e_walk": [1], "e_intervals": [1]]).cardio[0].progress, "1 of 4 intervals")
        XCTAssertEqual(workout([walk]).cardio[0].parts[0].summary, "Warmup · 5:00")
    }

    func testCardioAfterLiftsStillWarmsUp() throws {
        XCTAssertEqual(workout([wheel, walk, intervals, cool]).cardio[0].parts.map(\.kind), [.warmup, .intervals, .cooldown])
        XCTAssertEqual(workout([wheel, cool]).cardio[0].parts.map(\.kind), [.cooldown])
    }

    func testAStepOnAnotherMachineWaitsForYou() throws {
        let end = Date(timeIntervalSince1970: 1000)
        let same = try XCTUnwrap(workout([walk, intervals]).cardio.first)
        XCTAssertEqual(same.clock(after: same.steps[0], at: end, rest: nil)?.slotId, "e_intervals:1")
        let other = try XCTUnwrap(workout([block("spin", "exercise_bike", 300, warmup: true), intervals]).cardio.first)
        XCTAssertNil(other.clock(after: other.steps[0], at: end, rest: nil))
    }

    func testAnyCardioIsSteadyOrIntervals() throws {
        for activity in library.filter(\.isCardio) {
            let steady = block("b", activity.id)
            let after = try turned("b", into: .intervals, in: [steady])
            XCTAssertEqual(try part("b", in: after).kind, .intervals, activity.name)
            XCTAssertEqual(try part("b", in: after).meta, "4 × 2:00 · 1:00 rest", activity.name)
            XCTAssertEqual(try part("b", in: turned("b", into: .steady, in: after.session.blocks)).meta, "20:00", activity.name)
        }
    }

    func testIntervalsStartFromTheLastOnesDone() throws {
        let set = { (seconds: Double, rest: Double) -> Metrics in ["duration": .exact(seconds, unit: "s"), "rest": .exact(rest, unit: "s")] }
        let last = [set(240, 238), set(240, 241), set(240, 0), set(170, 0)]
        XCTAssertEqual(try part("run", in: turned("run", into: .intervals, in: [block("run", "treadmill_run")], last: last)).meta,
                       "3 × 4:00 · 4:00 rest")
        let far: Metrics = ["distance": .exact(800, unit: "m"), "duration": .exact(228, unit: "s"), "rest": .exact(90, unit: "s")]
        XCTAssertEqual(try part("run", in: turned("run", into: .intervals, in: [block("run", "treadmill_run")], last: [far, far])).meta,
                       "2 × 800 m · 1:30 rest")
    }

    func testAPartKeepsALengthYouSet() throws {
        XCTAssertEqual(try part("b", in: turned("b", into: .warmup, in: [block("b", "treadmill_walk", 600)])).amount, "10:00")
        XCTAssertEqual(try part("b", in: turned("b", into: .warmup, in: [block("b", "treadmill_walk")])).amount, "5:00")
        let run = workout([block("b", "treadmill_run")])
        let shape = try part("b", in: run).shape
        let back = run.turn(try part("intervals", in: workout([intervals])), into: .steady, shape: shape)
        XCTAssertEqual(back.changes, [TargetChange(id: "e_intervals", targets: ["duration": .exact(1200, unit: "s")]),
                                      TargetChange(id: "intervals", targets: ["rest": Measure?.none], rounds: 1)])
    }

    func testAWalkBecomesTheRunsWarmup() throws {
        let easy = block("easy", "treadmill_walk"), run = block("run", "treadmill_run")
        let ids = { (workout: Workout) in workout.stations.map { $0.blocks.map(\.id) } }
        XCTAssertEqual(grouped([easy, run, wheel]), [["easy"], ["run"], ["wheel"]])
        for blocks in [[easy, run, wheel], [run, easy, wheel], [run, wheel, easy]] {
            let after = try turned("easy", into: .warmup, in: blocks)
            XCTAssertEqual(ids(after), [["easy", "run"], ["wheel"]])
            XCTAssertEqual(after.cardio[0].parts.map(\.kind), [.warmup, .steady])
        }
        for blocks in [[easy, run, wheel], [run, easy, wheel]] {
            let after = try turned("easy", into: .cooldown, in: blocks)
            XCTAssertEqual(ids(after), [["run", "easy"], ["wheel"]])
            XCTAssertEqual(after.cardio[0].parts.map(\.kind), [.steady, .cooldown])
        }
        XCTAssertEqual(ids(try turned("easy", into: .cooldown, in: [easy, wheel])), [["wheel"], ["easy"]], "the end of the workout")
        let drill = Block(id: "drill", efforts: [PlannedEffort(id: "e_drill", activityId: "cat_cow", warmup: true)])
        XCTAssertEqual(ids(try turned("easy", into: .warmup, in: [drill, wheel, easy])), [["drill"], ["easy"], ["wheel"]])
        XCTAssertEqual(ids(try turned("walk", into: .cooldown, in: [walk, intervals, cool])), [["intervals", "cool", "walk"]])
        XCTAssertEqual(ids(try turned("cool", into: .steady, in: [walk, intervals, cool])), [["walk", "intervals"], ["cool"]])
    }

    func testNothingWarmsUpForWhatHasBegun() throws {
        let under = workout([walk, intervals, cool], done: ["e_walk": [1]])
        XCTAssertTrue(under.canTurn(try part("cool", in: under), into: .warmup, timing: nil))
        XCTAssertFalse(under.canTurn(try part("cool", in: under), into: .warmup, timing: "e_intervals:1"))
        XCTAssertTrue(under.canTurn(try part("cool", in: under), into: .steady, timing: "e_intervals:1"))
    }

    func testAPartIsAddedWhereItBelongs() throws {
        var run = intervals
        run.efforts[0].metrics?["pace"] = .exact(480, unit: "s/[mi_i]")
        let all = workout([wheel, walk, run, cool])
        let plan = try XCTUnwrap(all.cardio.first)
        XCTAssertEqual(all.newPart(.warmup, of: "treadmill_walk", in: plan),
                       NewCardioPart(position: 3, targets: ["duration": .exact(300, unit: "s")], warmup: true, rounds: 1))
        XCTAssertEqual(all.newPart(.cooldown, of: "treadmill_run", in: plan),
                       NewCardioPart(position: 5, targets: ["duration": .exact(300, unit: "s")], warmup: true, rounds: 1))
        XCTAssertEqual(all.newPart(.steady, of: "treadmill_run", in: plan), NewCardioPart(position: 4, targets: [
            "duration": .exact(1200, unit: "s"), "pace": .exact(480, unit: "s/[mi_i]"),
        ], warmup: false, rounds: 1), "at the speed of the run, before its cooldown")
        XCTAssertEqual(all.newPart(.intervals, of: "rower", in: plan), NewCardioPart(position: 5, targets: [
            "duration": .exact(120, unit: "s"), "rest": .exact(60, unit: "s"),
        ], warmup: false, rounds: 4), "after it, as an exercise of its own")
    }

    func testEachMachineShowsWhatYouSetOnIt() throws {
        let labels = { (activity: String) -> [String] in
            let one = self.workout([self.block("b", activity)])
            return one.targets(of: one.rows()[0])[0].fields.map(\.label)
        }
        XCTAssertEqual(labels("treadmill_run"), ["Time", "Speed", "Incline"])
        XCTAssertEqual(labels("rower"), ["Time", "Pace"])
        XCTAssertEqual(labels("exercise_bike"), ["Time", "Power"])
        XCTAssertEqual(labels("stair_climber"), ["Time"])
        let run = workout([intervals])
        let fields = run.targets(of: run.rows()[0])[0].fields
        XCTAssertEqual(fields.map(\.label), ["Intervals", "Time", "Rest", "Speed", "Incline"])
        XCTAssertEqual(fields.map(\.value), ["4", "4:00", "1:00", "–", "–"])
        XCTAssertEqual(fields.map(\.unit), [nil, nil, nil, "km/h", "%"])
        XCTAssertEqual(run.changes(fields[3], to: 12), [TargetChange(id: "e_intervals", targets: ["pace": .exact(300, unit: "s/km")])])
        XCTAssertEqual(run.changes(fields[4], to: 10), [TargetChange(id: "e_intervals", targets: ["incline": .exact(10, unit: "%")])])
        let bike = workout([self.bike])
        XCTAssertEqual(bike.changes(bike.targets(of: bike.rows()[0])[0].fields[1], to: 150),
                       [TargetChange(id: "e_bike", targets: ["power": .exact(150, unit: "W")])])
    }

    func testATimeBecomesADistanceAndBack() throws {
        let run = workout([intervals])
        let time = run.targets(of: run.rows()[0])[0].fields[1]
        XCTAssertEqual(time.lengths, [.time, .meters, .kilometers])
        XCTAssertEqual(run.changes(time, to: 800, in: .meters), [TargetChange(id: "e_intervals", targets: [
            "distance": .exact(800, unit: "m"), "duration": Measure?.none,
        ])])
        XCTAssertEqual(run.changes(time, to: 180, in: .time), [TargetChange(id: "e_intervals", targets: ["duration": .exact(180, unit: "s")])])
        XCTAssertEqual(run.changes(time, to: 0, in: .miles), [])
        var far = intervals
        far.efforts[0].metrics = ["distance": .exact(0.5, unit: "[mi_i]"), "duration": .exact(240, unit: "s")]
        let mile = workout([far])
        let distance = mile.targets(of: mile.rows()[0])[0].fields[1]
        XCTAssertEqual(distance.lengths, [.time, .meters, .miles])
        XCTAssertEqual(distance.length, .miles)
        XCTAssertEqual(mile.changes(distance, to: 240, in: .time), [TargetChange(id: "e_intervals", targets: [
            "duration": .exact(240, unit: "s"), "distance": Measure?.none,
        ])])
        let climb = workout([block("b", "stair_climber")])
        XCTAssertEqual(climb.targets(of: climb.rows()[0])[0].fields[0].lengths, [])
    }

    func testIntervalsSwappedMidwayStayAsTheyWereDone() throws {
        let swapped = workout([intervals], done: ["e_intervals": [1]], as: "treadmill_walk")
        let plan = try XCTUnwrap(swapped.cardio.first)
        XCTAssertEqual(plan.name, "Treadmill Run")
        XCTAssertEqual(plan.steps.map(\.name), ["Treadmill Walk", "Treadmill Run", "Treadmill Run", "Treadmill Run"])
        XCTAssertNil(plan.parts[0].other)
        let recap = swapped.recap([], lifted: 0, lastTimes: [:])
        XCTAssertEqual(recap.items.map(\.name), ["Treadmill Walk", "Treadmill Run"])
        XCTAssertEqual(recap.items.map(\.left), [nil, "3 intervals left"])
    }

    func testTheFinishSaysWhatWentAroundTheRun() throws {
        let blocks = [walk, intervals, cool]
        var logged = Fixtures.logged(["e_walk": [1], "e_intervals": [1, 2, 3, 4], "e_cool": [1]], in: blocks)
        for (effort, rounds) in logged {
            for round in rounds.keys {
                logged[effort]?[round]?.payload.metrics = ["duration": .exact(effort == "e_intervals" ? 240 : 300, unit: "s")]
                if effort != "e_intervals" { logged[effort]?[round]?.payload.warmup = true }
            }
        }
        let done = Workout(session: .planned(blocks), logged: logged, library: library)
        let recap = done.recap(logged.values.flatMap(\.values), lifted: 0, lastTimes: [:])
        XCTAssertEqual(recap.items.map(\.done), ["4 × 4:00"])
        XCTAssertEqual(recap.items[0].around, "Treadmill Walk · 5:00 warmup, 5:00 cooldown")
        XCTAssertEqual(recap.cardio, "treadmill_run")
        XCTAssertTrue(recap.asides.isEmpty)
    }
}
