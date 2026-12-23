import Foundation
import XCTest
@testable import ByobotKit

/// The actor against a real store in a folder of its own.
final class CoreTests: XCTestCase {
    var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: dir)
    }

    func open() throws -> Core {
        try Core(directory: dir, origin: Origin(app: "byobot_tests"))
    }

    /// A store with the demo in it.
    func demo(today: String) async throws -> Core {
        let core = try open()
        try await core.run("log", ["kind": "batch", "payload": Demo.records(today: today)])
        return core
    }

    func testTheDemoHasAPlanToStartAndHistory() async throws {
        let today = LocalDate.today()
        let book = try await demo(today: today).book(today: today)
        XCTAssertEqual(book.upNext(today: today)?.name, "Lower body")
        let days = book.plannedSessions.map { $0.day }
        XCTAssertEqual(days.count, 4)
        XCTAssertEqual(Set(days).count, 4, "one session a day")
        XCTAssertTrue(days.contains(today))
        XCTAssertTrue(Set(days).isSubset(of: LocalDate.week()), "every session is this week")
        XCTAssertEqual(book.finishedSessions.count, 1)
        XCTAssertEqual(book.efforts.count, 3)
        XCTAssertEqual(book.location("example_gym")?.name, "Example Gym")
        XCTAssertEqual(book.currentLocationId, "example_gym")
        XCTAssertEqual(book.gym?.equipment, ["barbell", "rack"], "what the sample's squats and deadlifts there need")
        let named = book.efforts.map { $0.activityId } + book.plannedSessions.flatMap { $0.blocks.flatMap(\.efforts) }.map(\.activityId)
        XCTAssertEqual(named.filter { book.activity($0) == nil }, [], "every activity is in the library")
        let track = try XCTUnwrap(book.plannedSessions.first { $0.name == "Track 800s" })
        let plan = try XCTUnwrap(book.workout(track).cardio.first)
        XCTAssertEqual(plan.parts.map(\.name), ["Warm-up", "6 × 800 m", "Cool-down"])
    }

    func testAWorkoutFromStartToFinish() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today)
        var book = try await core.book(today: today)
        let planned = try XCTUnwrap(book.upNext(today: today))
        try await core.start(planned, in: book)
        try await core.setLocation("example_gym", in: try await core.book(today: today))
        book = try await core.book(today: today)
        let active = try XCTUnwrap(book.activeSession)
        XCTAssertEqual(active.plannedSessionId, planned.id)
        XCTAssertEqual(active.locationId, "example_gym")
        XCTAssertEqual(book.pickedLocationId, "example_gym")
        XCTAssertEqual(book.lastTime("barbell_back_squat").sets.count, 2, "the demo's session three days ago")
        XCTAssertFalse(book.lastTime("barbell_back_squat").elsewhere)

        var workout = book.workout(planned)
        let squat = try XCTUnwrap(workout.slots.first { $0.activityId == "barbell_back_squat" })
        XCTAssertEqual(book.asPlanned(squat, in: workout)["load"], .exact(80, unit: "kg"))
        let before = book.generation
        try await core.log(squat, metrics: ["reps": .exact(5), "load": .exact(80, unit: "kg")], notes: "easy",
                           in: workout, book: book)
        book = try await core.book(today: today)
        XCTAssertGreaterThan(book.generation, before)
        workout = book.workout(planned)
        let set = try XCTUnwrap(workout.slots.first { $0.id == squat.id }?.logged)
        XCTAssertEqual(set.sessionId, active.id)
        XCTAssertEqual(set.notes, "easy")
        XCTAssertEqual(set.round, 1)

        try await core.edit(set, metrics: ["reps": .exact(4)], side: nil, notes: nil)
        var now = try await core.efforts(in: active)
        XCTAssertEqual(now.map(\.payload.metrics), [["reps": .exact(4)]])
        XCTAssertNil(now.first?.notes)
        try await core.undo(try XCTUnwrap(now.first))
        now = try await core.efforts(in: active)
        XCTAssertEqual(now.first?.notes, "easy", "the edit taken back")
        try await core.log(activityId: "goblet_squat", metrics: ["reps": .exact(10)], in: try await core.book(today: today))
        now = try await core.efforts(in: active)
        XCTAssertEqual(now.count, 2)
        try await core.undo(try XCTUnwrap(now.last))
        now = try await core.efforts(in: active)
        XCTAssertEqual(now.map(\.id), [set.id], "a set just logged taken back")

        let id = try await core.finish(notes: "Good one", in: try await core.book(today: today))
        book = try await core.book(today: today)
        XCTAssertNil(book.activeSession)
        let finished = try XCTUnwrap(book.sessions.first { $0.id == id })
        XCTAssertEqual(finished.notes, "Good one")
        XCTAssertEqual(finished.status, .completed)
        XCTAssertNotNil(finished.duration)
    }

    func testAPlannedWarmUpLogsAsAWarmUpAndCountsForNoMuscle() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today)
        var book = try await core.book(today: today)
        let planned = try XCTUnwrap(book.upNext(today: today))
        try await core.start(planned, in: book)
        book = try await core.book(today: today)
        let workout = book.workout(planned)
        let goblet = try XCTUnwrap(workout.slots.first { $0.activityId == "goblet_squat" })
        XCTAssertEqual(goblet.effort.warmup, true)
        try await core.log(goblet, metrics: book.asPlanned(goblet, in: workout), in: workout, book: book)
        book = try await core.book(today: today)
        let set = try XCTUnwrap(book.workout(planned).slots.first { $0.id == goblet.id }?.logged)
        XCTAssertEqual(set.payload.warmup, true)
        XCTAssertFalse(set.isWorkingSet)
        XCTAssertNil(book.setsPerMuscle(since: Date().addingTimeInterval(-3600))["quads"])
    }

    func testLocationsAndTheirEquipment() async throws {
        let core = try open()
        try await core.addLocation(name: " Home Gym ", in: try await core.book())
        try await core.addLocation(name: "home gym!", in: try await core.book())
        var book = try await core.book()
        XCTAssertEqual(book.locations.map(\.id).sorted(), ["home_gym", "home_gym_2"])
        XCTAssertEqual(book.location("home_gym")?.name, "Home Gym")
        XCTAssertEqual(book.pickedLocationId, "home_gym_2", "where you are from now on")

        XCTAssertEqual(book.gym?.equipment, nil, "nothing known, so everything counts")
        XCTAssertTrue(book.gym?.has("barbell") ?? false)

        try await core.setEquipment("cable", has: true, at: "home_gym_2")
        try await core.setEquipment("barbell", has: false, at: "home_gym_2")
        book = try await core.book()
        XCTAssertEqual(book.location("home_gym_2")?.payload.equipment, ["cable"])
        XCTAssertEqual(book.gym?.lacks, ["barbell"])
        XCTAssertEqual(book.gym?.has("cable"), true)
        XCTAssertEqual(book.gym?.has("barbell"), false)
        XCTAssertTrue(book.gym?.items(book).contains("barbell") ?? false, "what it lacks stays listed")

        try await core.setLocation(nil, in: book)
        book = try await core.book()
        XCTAssertNil(book.gym)
    }

    func testASwapAndAMoveInTheWorkoutGoInTheLogbook() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today)
        var book = try await core.book(today: today)
        let planned = try XCTUnwrap(book.upNext(today: today))
        try await core.start(planned, in: book)

        book = try await core.book(today: today)
        try await core.swap("demo_lower_squat", to: "barbell_front_squat", reason: "rack taken", in: book.workout(planned))
        try await core.move("demo_lower_more", to: 1, in: book.workout(planned))
        book = try await core.book(today: today)
        XCTAssertTrue(book.changed(planned))
        var workout = book.workout(try XCTUnwrap(book.plannedSession(planned.id)))
        let squat = try XCTUnwrap(workout.exercises.first { $0.id == "demo_lower_squat" })
        XCTAssertEqual(squat.activityId, "barbell_front_squat")
        XCTAssertEqual(squat.plannedActivityId, "barbell_back_squat")
        XCTAssertNil(squat.effort.metrics?["load"], "the back squat's load was for the back squat")
        XCTAssertEqual(workout.exercises.first?.block.id, "demo_lower_more")
        let now = String(decoding: try await core.run("workout now"), as: UTF8.self)
        XCTAssertTrue(now.contains("rack taken"), "your agent sees the swap and why")

        try await core.swap("demo_lower_squat", to: "barbell_back_squat", in: workout)
        book = try await core.book(today: today)
        workout = book.workout(try XCTUnwrap(book.plannedSession(planned.id)))
        let back = try XCTUnwrap(workout.exercises.first { $0.id == "demo_lower_squat" })
        XCTAssertNil(back.plannedActivityId)
        XCTAssertEqual(back.effort.metrics?["load"], .exact(80, unit: "kg"))
    }

    func testAWorkoutChangesBeforeItStarts() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today)
        var book = try await core.book(today: today)
        let id = try XCTUnwrap(book.plannedSessions.first { $0.name == "Run and legs" }).id
        func workout() throws -> Workout { book.workout(try XCTUnwrap(book.plannedSession(id))) }

        XCTAssertFalse(try workout().running)
        XCTAssertFalse(book.changed(try XCTUnwrap(book.plannedSession(id))))
        let goblet = try XCTUnwrap(try workout().rows.first { $0.id == "demo_mixed_squat" })
        let fields = try XCTUnwrap(try workout().targets(of: goblet).first).fields
        XCTAssertEqual(fields.map(\.kind), [.sets, .reps, .load])
        for change in try workout().changes(fields[0], to: 4) + workout().changes(fields[2], to: 24) {
            try await core.change(change, in: workout())
        }
        try await core.swap("demo_mixed_lunges", to: "barbell_reverse_lunge", in: workout())
        let removed = try await core.remove("demo_mixed_run", in: workout())
        book = try await core.book(today: today)
        let squat = try XCTUnwrap(try workout().exercises.first { $0.id == "demo_mixed_goblet" })
        XCTAssertEqual(squat.total, 4)
        XCTAssertEqual(squat.effort.metrics?["load"], .exact(24, unit: "kg"))
        XCTAssertEqual(try workout().exercises.last?.plannedActivityId, "walking_lunge", "it still knows what was planned")
        XCTAssertTrue(try workout().cardio.isEmpty)
        try await core.undo(event: try XCTUnwrap(removed))

        book = try await core.book(today: today)
        XCTAssertEqual(try workout().cardio.map(\.name), ["Treadmill Run"])
        let planned = try XCTUnwrap(book.plannedSession(id))
        try await core.start(planned, in: book)
        book = try await core.book(today: today)
        XCTAssertTrue(try workout().running)
        XCTAssertTrue(book.changed(planned), "changes from before the start count too")
        _ = try await core.finish(in: book)
        book = try await core.book(today: today)
        XCTAssertTrue(book.isDone(planned))
        XCTAssertEqual(book.asPlanned, [:])
    }

    func testHowFarHealthWasReadOutlastsReopening() async throws {
        let core = try open()
        let before = await core.generation
        let sample = Sample(source: "apple_health", sourceId: "a1", type: "HKQuantityTypeIdentifierBodyMass",
                            start: "2026-03-01T07:00:00Z", end: "2026-03-01T07:00:00Z", value: .number(80.5), unit: "kg")
        var health = HealthState()
        health.enabled = true
        health.readAt = "2026-03-01T08:00:00Z"
        try await core.ingest(samples: [sample], deleted: [], health: health)
        let after = await core.generation
        XCTAssertGreaterThan(after, before)
        let reopened = try await open().book()
        XCTAssertEqual(reopened.health, health)
    }

    func testTheCoreSaysWhyItRefused() async throws {
        do {
            try await open().run("list", ["kind": "nothing"])
            XCTFail("listed nothing")
        } catch let refusal as Refusal {
            XCTAssertEqual(refusal.code, "invalid")
        }
    }

    func testEditsSendOnlyWhatChanged() {
        let old: JSONValue = .object(["a": "1", "b": .object(["c": "2", "d": "3"]), "gone": "x"])
        let new: JSONValue = .object(["a": "1", "b": .object(["c": "2", "d": "4"]), "e": "5"])
        XCTAssertEqual(old.patch(to: new), .object(["b": .object(["d": "4"]), "e": "5", "gone": .null]))
        XCTAssertEqual(old.patch(to: old), .object([:]))
    }

    func testThePhonesDataStaysOutOfBackups() throws {
        let name = "byobot-tests-\(UUID().uuidString)"
        let made = try Core.directory(name)
        defer { try? FileManager.default.removeItem(at: made) }
        XCTAssertEqual(made.lastPathComponent, name)
        XCTAssertEqual(try made.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
    }
}
