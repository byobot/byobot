import Foundation
import XCTest
@testable import ByobotKit

/// How Progress reads, over the demo's three months and over nothing.
final class ProgressTests: XCTestCase {
    var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: dir)
    }

    func demo() async throws -> Core {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        try await core.run("log", ["kind": "batch", "payload": Demo.records(today: LocalDate.today())])
        return core
    }

    func testTheDemosLiftsReadAsTheirBestSetsAndWhatChanged() async throws {
        let progress = try await demo().strength(over: .quarter)
        let read = progress.exercises.map { "\($0.id): \($0.text.line), \($0.trend?.text ?? "")" }
        XCTAssertEqual(read.prefix(9), [
            "barbell_back_squat: 77.5 kg × 5, 15 kg up", "barbell_romanian_deadlift: 57.5 kg × 8, 15 kg up",
            "dumbbell_bench_press: 22 kg × 8, 4 kg up", "dumbbell_curl: 14 kg × 6, Same",
            "pull_up_overhand_grip: 8 reps, 2 reps up", "walking_lunge: 12 kg × 10, Same",
            "barbell_bent_over_row: 60 kg × 8, 10 kg up", "barbell_curl: 30 kg × 10, Same",
            "dumbbell_lateral_raise: 8 kg × 12, Same",
        ])
        let left = try XCTUnwrap(read.last)
        XCTAssertTrue(left.hasPrefix("barbell_standing_overhead_press: 40 kg × 6, Last done"), left)
        XCTAssertEqual(progress.exercises.map(\.current), Array(repeating: true, count: 9) + [false])
        XCTAssertEqual(progress.workouts.count, 24)
        XCTAssertEqual(progress.workouts.first?.duration, 50 * 60)
    }

    func testAnExercisesChartFollowsTheBestSet() async throws {
        let history = try await demo().strength(of: "barbell_back_squat", over: .month)
        let chart = try XCTUnwrap(history.chart)
        XCTAssertEqual(chart.points.map(\.value), [72.5, 75, 75, 77.5])
        XCTAssertEqual(chart.points.map(\.best), [75, 75, 77.5, 77.5], "of the days around each")
        XCTAssertEqual(chart.top, chart.points.last)
        XCTAssertEqual(chart.axis.marks, [70, 75, 80])
        XCTAssertEqual(chart.label(77.5), "77.5")
        XCTAssertEqual(history.times.last?.text, SetText(["load": .exact(77.5, unit: "kg"), "reps": .exact(5)]))
    }

    func testTheDemosCardioReadsAsPacesAndIntervals() async throws {
        let core = try await demo()
        let progress = try await core.cardio(over: .quarter), book = try await core.book()
        XCTAssertEqual(progress.kinds.map { $0.title(among: progress.kinds, in: book) }, ["Outdoor Run", "800 m", "Rower", "Outdoor Ride"])
        XCTAssertEqual(progress.kinds.map { [$0.value(in: .miles).number, $0.value(in: .miles).unit] },
                       [["8:51", "/ mi"], ["3:51", ""], ["2:10", "/ 500 m"], [(15.4).formatted(), "mph"]])
        XCTAssertEqual(progress.kinds[0].value(in: .kilometers).unit, "/ km")
        XCTAssertEqual(progress.kinds.prefix(3).map { $0.trend(in: .miles)?.text }, ["31 s faster", "10 s faster", "4 s faster"])
        let intervals = progress.kinds[1]
        XCTAssertEqual(intervals.onTarget, Trend("6 of 6 on target", better: true))
        let chart = try XCTUnwrap(CardioChart(intervals, in: .miles))
        XCTAssertEqual(chart.bands.map(\.values), [-238 ... -230, -232 ... -224], "the target moved once")
        XCTAssertEqual(chart.bands[0].dates.upperBound, chart.bands[1].dates.lowerBound)
        XCTAssertEqual(chart.axis.marks.map(chart.label), ["4:00", "3:50", "3:40"])
        XCTAssertNil(chart.single)
        XCTAssertNotNil(try XCTUnwrap(CardioChart(progress.kinds[0], in: .miles)).heartRate)
        XCTAssertEqual(progress.weeks.count, 13)
        XCTAssertEqual(progress.weekAxis.marks, [3600, 7200])
        let run = try XCTUnwrap(progress.workouts.first), upper = try XCTUnwrap(progress.workouts.first { $0.name == "Upper body" })
        XCTAssertEqual([run.title(in: book), run.size(in: .miles).main, run.size(in: .miles).more], ["Easy run", "5 mi", "8:47 / mi"])
        XCTAssertEqual(upper.size(in: .kilometers).main, "\(2000.formatted()) m")
    }

    /// The bug that started this: a track session and a run finished in the demo didn't show.
    func testCardioFinishedInTheAppShows() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        let empty = try await core.cardio(over: .quarter)
        XCTAssertTrue(empty.kinds.isEmpty && empty.workouts.isEmpty)
        XCTAssertEqual(empty.perWeek, .init(duration: 0, distance: 0))
        let lifts = try await core.strength(over: .quarter)
        XCTAssertTrue(lifts.exercises.isEmpty && lifts.workouts.isEmpty && lifts.setsPerWeek.isEmpty)

        try await run("Track", [230.0, 226].map { ["distance": .exact(800, unit: "m"), "duration": .exact($0, unit: "s")] }, in: core)
        let track = try await core.cardio(over: .month)
        XCTAssertEqual(track.kinds.map(\.id), ["outdoor_run 800 m"])
        XCTAssertEqual(track.kinds[0].trend(in: .miles)?.text, "New")
        XCTAssertEqual(CardioChart(track.kinds[0], in: .miles)?.single, [-230, -226])
        XCTAssertEqual(track.workouts.first?.size(in: .miles).main, "2 × 800 m")
    }

    /// A run finished just now, each of its efforts with those metrics.
    private func run(_ name: String, _ efforts: [Metrics], in core: Core) async throws {
        let id = UUID().uuidString.lowercased(), now = Timestamp.now()
        let session = SessionPayload(time: RecordTime(start: now, end: now), status: .completed, name: name)
        try await core.run("log", ["kind": "session", "id": .string(id), "payload": .of(session)])
        for metrics in efforts {
            let effort = EffortPayload(time: RecordTime(start: now), status: .completed,
                                       links: Links(partOf: Ref(kind: "session", id: id)), activityId: "outdoor_run", metrics: metrics)
            try await core.run("log", ["kind": "effort", "payload": .of(effort)])
        }
    }

    func testIntervalsByTimeReadAsTheirCountAndTime() throws {
        let kind = try JSONDecoder().decode(CardioKind.self, from: Data("""
        {"activity_id": "treadmill_run", "timed": true, "measure": "duration", "workouts": 1, "last_on": "2026-12-27",
         "current": true, "now": 960, "times": [{"workout_id": "w", "started_at": "2026-12-27T10:00:00-05:00", "value": 960, "count": 4}]}
        """.utf8))
        XCTAssertEqual(kind.id, "treadmill_run intervals")
        XCTAssertEqual(kind.title(among: [kind], in: Book()), "Treadmill_run intervals")
        XCTAssertEqual(kind.value(in: .miles).number, "16 min")
        let workout = try JSONDecoder().decode(CardioWorkout.self, from: Data("""
        {"id": "w", "started_at": "2026-12-27T10:00:00-05:00", "duration": 1920, "intervals": {"count": 4, "duration": 240}}
        """.utf8))
        XCTAssertEqual(workout.size(in: .miles).main, "4 × 4:00")
    }

    func testARunLoggedWithNoDistanceTakesOne() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        try await run("Run", [["duration": .exact(1800, unit: "s")]], in: core)
        var progress = try await core.cardio(over: .month)
        let run = try XCTUnwrap(progress.workouts.first), effort = try XCTUnwrap(run.lacksDistance)
        XCTAssertEqual(progress.kinds[0].value(in: .miles).number, "30 min")
        XCTAssertEqual(run.typedUnit(.miles).code, "[mi_i]")
        try await core.setDistance(3, unit: "[mi_i]", of: effort)
        progress = try await core.cardio(over: .month)
        XCTAssertNil(progress.workouts[0].lacksDistance)
        XCTAssertEqual(progress.workouts[0].size(in: .miles).main, "3 mi")
        XCTAssertEqual(progress.kinds[0].value(in: .miles).number, "10:00")
    }

    func testSetsReadByWhatMakesThemBetter() {
        func text(_ set: Metrics) -> String { SetText(set).line }
        XCTAssertEqual(text(["load": .exact(230, unit: "[lb_av]"), "reps": .exact(5)]), "230 lb × 5")
        XCTAssertEqual(text(["load": .exact(50, unit: "[lb_av]"), "duration": .exact(45, unit: "s")]), "50 lb × 0:45")
        XCTAssertEqual(text(["load": .exact(50, unit: "kg"), "distance": .exact(40, unit: "m")]), "50 kg × 40 m")
        XCTAssertEqual(text(["assistance": .exact(20, unit: "kg"), "reps": .exact(8)]), "20 kg help × 8")
        XCTAssertEqual(text(["reps": .exact(1)]), "1 rep")
        XCTAssertEqual(text(["duration": .exact(1.5, unit: "min")]), "1:30")
        XCTAssertEqual(text([:]), "–")
    }

    func testChangesSayWhichWay() throws {
        func trend(_ change: String?, current: Bool = true, first: Bool = false, last: String = "2020-11-20") throws -> Trend? {
            let json = """
                {"activity_id": "a", "last_on": "\(last)", "current": \(current), "first_time": \(first), "best": {},
                 "change": \(change ?? "null")}
                """
            return try JSONDecoder().decode(LiftProgress.self, from: Data(json.utf8)).trend
        }
        XCTAssertEqual(try trend(#"{"code": "load", "by": -5, "unit": "[lb_av]", "better": false}"#), Trend("5 lb down"))
        XCTAssertEqual(try trend(#"{"code": "reps", "by": 1, "better": true}"#), Trend("1 rep up", better: true))
        XCTAssertEqual(try trend(#"{"code": "assistance", "by": -10, "unit": "kg", "better": true}"#), Trend("10 kg less help", better: true))
        XCTAssertEqual(try trend(#"{"code": "duration", "by": 1.5, "unit": "min", "better": true}"#), Trend("1:30 longer", better: true))
        XCTAssertEqual(try trend(#"{"code": "load", "by": 0, "unit": "kg", "better": null}"#), Trend("Same"))
        XCTAssertEqual(try trend(nil, first: true), Trend("New"))
        XCTAssertNil(try trend(nil))
        let left = try XCTUnwrap(try trend(nil, current: false)).text
        XCTAssertTrue(left.hasPrefix("Last done") && left.contains("2020"), left)
    }

    func testCardioReadsByItsSport() {
        let ride = CardioReading(.pace, of: "outdoor_ride", in: .kilometers)
        XCTAssertEqual(ride.text(120).number, (30).formatted())
        XCTAssertEqual(ride.trend(from: 144, to: 120), Trend("5 km/h faster", better: true))
        XCTAssertGreaterThan(ride.drawn(120), ride.drawn(144))
        let run = CardioReading(.pace, of: "outdoor_run", in: .kilometers)
        XCTAssertEqual(run.trend(from: 300, to: 365), Trend("1:05 slower"))
        XCTAssertGreaterThan(run.drawn(300), run.drawn(365))
        XCTAssertEqual(CardioReading(.duration, of: "elliptical", in: .miles).trend(from: 1800, to: 2400), Trend("10 min longer"))
        XCTAssertEqual(CardioReading(.pace, of: "swimming", in: .miles).text(1600).number, "2:40")
    }

    func testAnAxisNamesAtMostThreeValues() {
        for (low, high) in [(230.0, 230.0), (200, 230), (57.5, 77.5), (0, 0), (3, 2400)] {
            let axis = ChartAxis([low, high], steps: ChartAxis.weights)
            XCTAssertTrue((1...3).contains(axis.marks.count), "\(low) to \(high): \(axis.marks)")
            XCTAssertTrue(axis.range.contains(low) && axis.range.contains(high) && axis.range.lowerBound < axis.range.upperBound)
            XCTAssertTrue(axis.marks.allSatisfy(axis.range.contains))
        }
    }

    func testEachLookbackNamesItsDates() throws {
        let end = try XCTUnwrap(LocalDate.date("2026-12-27"))
        func marks(_ lookback: Lookback) -> [String] { lookback.marks(to: end).map { LocalDate.string($0) } }
        XCTAssertEqual(marks(.month), ["2026-12-07", "2026-12-14", "2026-12-21"])
        XCTAssertEqual(marks(.quarter), ["2026-10-01", "2026-11-01", "2026-12-01"])
        XCTAssertEqual(marks(.half).count, 6)
        XCTAssertEqual(marks(.year), ["2026-01-01", "2026-03-01", "2026-05-01", "2026-07-01", "2026-09-01", "2026-11-01"])
        XCTAssertEqual(Lookback.allCases.map(\.line), ["Last 4 weeks", "Last 3 months", "Last 6 months", "Last year"])
    }

    func testADayGoneByReadsAsPeopleSayIt() {
        XCTAssertEqual(PastDay.text("2026-12-27", today: "2026-12-27"), "Today")
        XCTAssertEqual(PastDay.text("2026-12-26", today: "2026-12-27"), "Yesterday")
        XCTAssertTrue(PastDay.text("2026-12-22", today: "2026-12-27").contains("22"))
    }
}
