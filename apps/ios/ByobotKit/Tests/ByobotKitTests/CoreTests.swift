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
    func demo(today: String, planned: Bool = true) async throws -> Core {
        let core = try open()
        try await core.run("log", ["kind": "batch", "payload": Demo.records(today: today, planned: planned)])
        return core
    }

    func testTheDemoHasAPlanToStartAndHistory() async throws {
        let today = LocalDate.today()
        let book = try await demo(today: today).book(today: today)
        XCTAssertEqual(book.upNext(today: today)?.name, "Lower body")
        let days = book.plannedSessions(on: LocalDate.week()).map(\.day)
        XCTAssertEqual(days.count, 4)
        XCTAssertEqual(Set(days).count, 4, "one session a day")
        XCTAssertTrue(days.contains(today))
        XCTAssertEqual(book.finishedSessions.count, 52, "twelve weeks of lifts, runs, rides and 800s")
        XCTAssertEqual(book.location("example_gym")?.name, "Example Gym")
        XCTAssertEqual(book.currentLocationId, "example_gym")
        let gym = try XCTUnwrap(book.location("example_gym"))
        XCTAssertTrue(book.equipment(at: gym).isStrictSubset(of: book.everyEquipment))
        for id in Set(book.plannedSessions.flatMap(\.blocks).flatMap(\.efforts).map(\.activityId)) {
            XCTAssertEqual(try book.missing(for: XCTUnwrap(book.activity(id))), [], "the sample's gym fits its plan: \(id)")
        }
        let named = book.efforts.map { $0.activityId } + book.plannedSessions.flatMap { $0.blocks.flatMap(\.efforts) }.map(\.activityId)
        XCTAssertEqual(named.filter { book.activity($0) == nil }, [], "every activity is in the library")
        let track = try XCTUnwrap(book.plannedSessions(on: LocalDate.week()).first { $0.name == "Track 800s" })
        let plan = try XCTUnwrap(book.workout(track).cardio.first)
        XCTAssertEqual(plan.parts.map(\.amount), ["10:00", "6 × 800 m", "10:00"])
    }

    func testAPastWorkoutSaysWhatItCameTo() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today)
        let book = try await core.book(today: today)
        let session = try XCTUnwrap(book.finishedSessions.first { $0.name == "Lower body" })
        let recap = try await core.recap(of: session, library: book.activities)
        XCTAssertEqual(recap.items.map(\.done), ["77.5 kg × 5, 5", "57.5 kg × 8"])
        XCTAssertEqual(recap.items.map(\.change), [.up("2.5 kg"), .up("2.5 kg")], "than the week before")
        XCTAssertEqual(recap.kilograms, 1235)
        let all = try await core.lifted()
        XCTAssertEqual(all, 77_800)
        XCTAssertEqual(book.place(of: session), book.finishedSessions.count - 2, "all but it and yesterday's run")
    }

    func testTheDemoWithoutAPlanStillHasWorkoutsToStart() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today, planned: false)
        let book = try await core.book(today: today)
        XCTAssertNil(book.upNext(today: today))
        let known = try await core.workouts(in: book, today: today)
        XCTAssertEqual(known.coming, [])
        XCTAssertEqual(known.done.map(\.name), ["Easy run", "Lower body", "Upper body", "Track 800s", "Bike ride"], "each once")
        XCTAssertEqual(known.cards.map(\.name), ["Track 800s", "Upper body", "Lower body", "Easy run"], "the ride was weeks ago")

        try await core.run("log", ["kind": "batch", "payload": Demo.started()])
        let running = try await core.book(today: today)
        let started = running.workout(try XCTUnwrap(running.plannedSession(running.activeSession?.plannedSessionId)))
        XCTAssertEqual(started.session.name, "Squats")
        XCTAssertEqual(started.slots.map { $0.logged == nil }, [false])
    }

    func testAWorkoutWithNoPlanAndDoingItAgain() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today)
        var book = try await core.book(today: today)
        let week = LocalDate.week(containing: LocalDate.date(today) ?? Date())
        let planned = book.plannedSessions(on: week).count

        let picked = ["barbell_back_squat", "barbell_bench_press"]
        let built = try await core.workout(of: picked, in: book)
        XCTAssertEqual(built.blocks.map(\.rounds), [2, 3])
        XCTAssertEqual(built.blocks[0].efforts[0].metrics?["load"], .exact(77.5, unit: "kg"))
        let left = try await core.saveDraft(built, in: book)
        try await core.dropDrafts()
        let draft = try await core.saveDraft(built, in: book)
        book = try await core.book(today: today)
        XCTAssertNil(book.plannedSession(left.id))
        XCTAssertEqual(book.plannedSessions(on: week).count, planned, "a draft isn't in the plan")
        XCTAssertEqual(book.upNext(today: today)?.name, "Lower body")
        try await core.add("plank", in: book.workout(draft))
        try await core.start(draft, in: book)
        try await core.dropDrafts()
        book = try await core.book(today: today)
        let active = try XCTUnwrap(book.activeSession)
        let asked = try XCTUnwrap(book.plannedSession(active.plannedSessionId))
        XCTAssertEqual([active.id, active.name, asked.name], [asked.id, "Full body", "Full body"])
        XCTAssertEqual(active.locationId, "example_gym")
        XCTAssertEqual(book.plannedSessions(on: week).count, planned, "not one of the week's")
        XCTAssertEqual(book.upNext(today: today)?.name, "Lower body")

        let workout = book.workout(asked)
        XCTAssertTrue(workout.running)
        let squat = try XCTUnwrap(workout.slots.first)
        try await core.log(squat, metrics: book.asPlanned(squat, in: workout), in: workout, book: book)
        try await core.add("walking_lunge", rounds: 3, in: workout)
        book = try await core.book(today: today)
        XCTAssertEqual(book.changesToPlan(asked), [], "no plan to change")
        _ = try await core.finish(in: book)

        book = try await core.book(today: today)
        let known = try await core.workouts(in: book, today: today)
        let again = try XCTUnwrap(known.find("full squat", in: book).done.first)
        XCTAssertEqual(again.kind, .done(active.id))
        XCTAssertEqual(again.activityIds, ["barbell_back_squat"], "what you did in it")
        let same = try await core.session(for: again, in: book)
        XCTAssertEqual(same.id, "")
        XCTAssertEqual(same.blocks.flatMap(\.efforts).map(\.activityId), picked + ["plank", "walking_lunge"])

        let lower = try XCTUnwrap(known.find("romanian", in: book).done.last)
        let rebuilt = try await core.session(for: lower, in: book)
        XCTAssertEqual(rebuilt.blocks.map(\.rounds), [1, 1], "from its sets, when no plan is left")
        let dropped = try await core.saveDraft(rebuilt, in: book)
        try await core.dropDrafts()
        try await core.start(dropped, in: book)
        book = try await core.book(today: today)
        XCTAssertEqual(book.activeSession?.plannedSessionId, book.activeSession?.id)

        let upper = try XCTUnwrap(book.plannedSessions.first { $0.name == "Upper body" })
        let coming = KnownWorkout(kind: .planned(upper.id), name: "", detail: "", activityIds: [])
        let asPlanned = try await core.session(for: coming, in: book)
        XCTAssertEqual(asPlanned, upper)
    }

    func testANewLogbookStartsOnAStarter() async throws {
        let (today, core) = (LocalDate.today(), try open())
        var book = try await core.book(today: today)
        let cards = try await core.cards(in: book, today: today)
        XCTAssertEqual(cards.map(\.workout.name), ["Full body", "Easy run", "Upper body", "Lower body"], "every exercise is in the library")
        XCTAssertEqual(cards.map { book.workout($0.session).size },
                       ["5 exercises · 15 sets", "About 30 min", "5 exercises · 15 sets", "5 exercises · 15 sets"])
        XCTAssertEqual(book.workout(cards[1].session).cardio.first?.parts.map(\.kind), [.warmup, .steady, .cooldown])

        try await core.start(cards[0].session, in: book)
        book = try await core.book(today: today)
        let workout = try XCTUnwrap(book.plannedSession(book.activeSession?.plannedSessionId).map(book.workout))
        let squat = try XCTUnwrap(workout.slots.first)
        try await core.log(squat, metrics: ["reps": .exact(10), "load": .exact(16, unit: "kg")], in: workout, book: book)
        _ = try await core.finish(in: book)
        book = try await core.book(today: today)
        let next = try await core.cards(in: book, today: today)
        XCTAssertEqual(next.map(\.workout.name), ["Full body", "Easy run", "Upper body"])
        XCTAssertEqual(next[0].workout.label(today: today), "Last done today")
        XCTAssertEqual(next[0].session.blocks.count, 5, "all of it, not only what you logged")
        XCTAssertEqual(next[0].session.blocks[0].efforts[0].metrics, ["reps": Measure(min: 8, max: 12), "load": .exact(16, unit: "kg")])
    }

    func testASessionAnAgentStartedWithNoPlanOpensLikeAnyOther() async throws {
        let (today, id) = (LocalDate.today(), UUID().uuidString.lowercased())
        let core = try await demo(today: today, planned: false)
        let start = Timestamp.now()
        func log(_ activity: String, _ metrics: [String: JSONValue], side: String? = nil) async throws {
            var payload: [String: JSONValue] = ["activity_id": .string(activity), "status": "completed", "metrics": .object(metrics),
                                                "links": .object(["part_of": .object(["kind": "session", "id": .string(id)])]),
                                                "time": .object(["start": .string(Timestamp.now())])]
            if let side { payload["side"] = .string(side) }
            try await core.run("log", ["kind": "effort", "payload": .object(payload)])
        }
        func lift(_ load: Double) -> [String: JSONValue] {
            ["reps": .object(["value": .number(5)]), "load": .object(["value": .number(load), "unit": "kg"])]
        }
        try await core.run("log", ["kind": "session", "id": .string(id), "payload": .object([
            "name": "Hotel gym", "status": "in_progress", "time": .object(["start": .string(start)])])])
        var book = try await core.book(today: today)
        func workout() throws -> Workout { book.workout(try XCTUnwrap(book.plannedSession(book.activeSession?.plannedSessionId))) }
        XCTAssertTrue(try workout().running)
        XCTAssertEqual(try workout().session.name, "Hotel gym")
        XCTAssertEqual(try workout().slots.count, 0, "nothing in it yet")
        XCTAssertNil(book.upNext(today: today))

        try await log("barbell_back_squat", lift(80))
        try await log("side_plank", ["duration": .object(["value": .number(30), "unit": "s"])], side: "left")
        try await log("side_plank", ["duration": .object(["value": .number(30), "unit": "s"])], side: "right")
        try await log("barbell_back_squat", lift(85))
        book = try await core.book(today: today)
        XCTAssertEqual(try workout().session.blocks.map(\.rounds), [2, 1])
        XCTAssertTrue(try workout().slots.allSatisfy { $0.logged != nil })
        XCTAssertEqual(try workout().slots.compactMap { $0.logged?.metrics?["load"]?.value?.number }, [80, 85])
        let saved = try JSONDecoder().decode(JSONValue.self, from: await core.run("list", ["kind": "planned_session", "id": .string(id)]))
        XCTAssertEqual(saved["items"], .array([]), "nothing written to look at it")

        try await core.change(TargetChange(id: "b1", rounds: 3), in: try workout())
        book = try await core.book(today: today)
        let next = try XCTUnwrap(try workout().next)
        XCTAssertEqual(book.asPlanned(next, in: try workout())["load"], .exact(85, unit: "kg"), "from the last one")
        try await core.log(next, metrics: ["reps": .exact(5), "load": .exact(90, unit: "kg")], in: try workout(), book: book)
        try await core.run("workout add", ["activity": "walking_lunge", "rounds": .number(2)])
        try await log("walking_lunge", lift(12))
        try await log("barbell_back_squat", lift(95))
        book = try await core.book(today: today)
        XCTAssertEqual(try workout().session.blocks.map(\.rounds), [4, 1, 2], "the agent goes on from what the phone did")
        XCTAssertEqual(try workout().slots.filter { $0.logged == nil }.map(\.activityId), ["walking_lunge"])
        XCTAssertEqual(book.changesToPlan(try workout().session), [])
        let finished = try await core.finish(in: book)
        XCTAssertEqual(finished, id)
        book = try await core.book(today: today)
        XCTAssertNil(book.activeSession)
        let again = try await core.workouts(in: book, today: today).find("hotel", in: book).done
        XCTAssertEqual(again.map(\.name), ["Hotel gym"])
    }

    func testTheFirstExerciseOfASessionStartedWithNothingInIt() async throws {
        let (today, id) = (LocalDate.today(), UUID().uuidString.lowercased())
        let core = try open()
        try await core.run("log", ["kind": "session", "id": .string(id), "payload": .object([
            "status": "in_progress", "time": .object(["start": .string(Timestamp.now())])])])
        var book = try await core.book(today: today)
        let empty = book.workout(try XCTUnwrap(book.plannedSession(id)))
        XCTAssertEqual(empty.session.name, "Workout")
        try await core.add("barbell_back_squat", rounds: 3, in: empty)
        book = try await core.book(today: today)
        XCTAssertEqual(book.activeSession?.plannedSessionId, id)
        XCTAssertEqual(book.workout(try XCTUnwrap(book.plannedSession(id))).slots.count, 3)
    }

    func testWhatToCallYouIsAskedForChangedAndTakenBack() async throws {
        let core = try open()
        for name in ["Sam", "Sammy", nil, "Sam"] {
            try await core.setDisplayName(name)
            let book = try await core.book()
            XCTAssertEqual(book.displayName, name)
        }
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
        XCTAssertEqual(book.lifted, 400)
        XCTAssertEqual(book.recap(workout).totals(after: 60).prefix(9), "400 kg · ")

        try await core.edit(set, metrics: ["reps": .exact(4)], side: nil, notes: nil)
        let now = try await core.efforts(in: active)
        XCTAssertEqual(now.map(\.payload.metrics), [["reps": .exact(4)]])
        XCTAssertNil(now.first?.notes)

        let id = try await core.finish(notes: "Good one", in: try await core.book(today: today))
        book = try await core.book(today: today)
        XCTAssertNil(book.activeSession)
        let finished = try XCTUnwrap(book.sessions.first { $0.id == id })
        XCTAssertEqual(finished.notes, "Good one")
        XCTAssertEqual(finished.status, .completed)
        XCTAssertNotNil(finished.duration)
    }

    func testAPlannedWarmupLogsAsAWarmup() async throws {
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
    }

    func testLocationsAndTheirEquipment() async throws {
        let core = try open()
        var book = try await core.book()
        let groups = book.equipment
        XCTAssertEqual(groups.first { $0.name == "Leg machines" }?.items.first, Equipment(id: "leg_press", name: "Leg press"))
        try await core.addLocation(name: " Home Gym ", equipment: GymStart.home.equipment(of: groups), in: book)
        book = try await core.book()
        try await core.addLocation(name: "home gym!", equipment: GymStart.full.equipment(of: groups), in: book)
        book = try await core.book()
        XCTAssertEqual(book.locations.map(\.id).sorted(), ["home_gym", "home_gym_2"])
        XCTAssertEqual(book.location("home_gym")?.name, "Home Gym")
        XCTAssertEqual(book.pickedLocationId, "home_gym_2", "where you are from now on")

        let there = { (book: Book, id: String) in try book.equipment(at: XCTUnwrap(book.location(id))) }
        XCTAssertEqual(try there(book, "home_gym"), ["band", "bench", "dumbbell", "pull_up_bar"])
        XCTAssertEqual(try there(book, "home_gym_2"), book.everyEquipment)
        let legPress = try XCTUnwrap(book.activity("machine_leg_press"))
        XCTAssertEqual(book.missing(for: legPress), [])

        try await core.setEquipment(["leg_press", "cable"], has: false, at: "home_gym_2")
        try await core.setEquipment(["cable"], has: true, at: "home_gym_2")
        book = try await core.book()
        XCTAssertEqual(try there(book, "home_gym_2"), book.everyEquipment.subtracting(["leg_press"]))
        XCTAssertEqual(book.missing(for: legPress), ["leg_press"])
        XCTAssertEqual(book.needs(["leg_press", "ez_bar"]), "Needs leg press, EZ bar")
        let asked = { (ids: [String]) in try book.addQuestion(ids, to: XCTUnwrap(book.location("home_gym"))) }
        XCTAssertEqual(try asked(["leg_press"]), "Add a leg press to Home Gym?")
        XCTAssertEqual(try asked(["ab_wheel", "dumbbell"]), "Add an ab wheel and dumbbells to Home Gym?")
        XCTAssertEqual(try asked(["t_bar_row", "belt_squat"]), "Add a T-bar row and a belt squat to Home Gym?")
        let swaps = try await core.alternatives(to: "hack_squat", at: "home_gym_2", limit: 100)
        XCTAssertEqual(swaps.first { $0.id == "machine_leg_press" }?.missingEquipment, ["leg_press"])

        try await core.renameLocation("home_gym_2", to: "Garage")
        try await core.removeLocation("home_gym")
        book = try await core.book()
        XCTAssertEqual(book.locations.map(\.name), ["Garage"])
        XCTAssertEqual(try there(book, "home_gym_2"), book.everyEquipment.subtracting(["leg_press"]))
        try await core.removeLocation("home_gym_2")
        book = try await core.book()
        XCTAssertNil(book.currentLocationId)
        XCTAssertEqual(book.missing(for: legPress), [], "with no gym picked nothing is missing")
    }

    func testAPlannedSessionStartsAfterItsGymIsRemoved() async throws {
        let core = try open()
        try await core.addLocation(name: "Gym", equipment: [], in: try await core.book())
        let press = PlannedEffort(id: "press", activityId: "machine_leg_press")
        let today = PlannedSessionPayload(time: RecordTime(start: LocalDate.today() + "T00:00:00"), name: "Legs",
                                          locationId: "gym", blocks: [Block(id: "legs", efforts: [press])])
        try await core.run("log", ["kind": "planned_session", "payload": try JSONValue.of(today)])
        try await core.removeLocation("gym")
        var book = try await core.book()
        try await core.start(try XCTUnwrap(book.plannedSessions.first), in: book)
        book = try await core.book()
        XCTAssertNotNil(book.activeSession)
        XCTAssertNil(book.activeSession?.locationId)
    }

    func testEquipmentOnlyYouNameIsListedToo() async throws {
        let core = try open()
        try await core.run("log", ["kind": "activity", "id": "x.sled_push",
                                   "payload": .object(["name": "Sled Push", "equipment": .array(["push_sled"])])])
        try await core.addLocation(name: "Garage", equipment: ["belt_squat"], in: try await core.book())
        let book = try await core.book()
        let yours = [Equipment(id: "belt_squat", name: "Belt squat"), Equipment(id: "push_sled", name: "Push sled")]
        XCTAssertEqual(book.equipment.last, EquipmentGroup(name: "Yours", items: yours))
        XCTAssertTrue(book.everyEquipment.isSuperset(of: ["belt_squat", "push_sled"]))
        XCTAssertEqual(book.equipment(with: ["ab_wheel", "barbell", "rope"]).last?.items.map(\.id),
                       ["belt_squat", "push_sled", "rope"])
    }

    func testTypedEquipmentIsWhatGoesByThatNameOrYourOwn() async throws {
        let book = try await open().book()
        XCTAssertEqual(book.equipmentId("Hack squat"), "hack_squat_machine")
        XCTAssertEqual(book.equipmentId("cable machine "), "cable")
        XCTAssertEqual(book.equipmentId("T-bar row"), "t_bar_row")
        XCTAssertNil(book.equipmentId(" - "))
    }

    func testAnExerciseCanNeedYourOwnEquipment() async throws {
        let core = try open()
        try await core.run("log", ["kind": "activity", "id": "x.belt_squat", "payload": .object([
            "name": "Belt Squat", "equipment": .array(["belt_squat"]), "targets": .object(["main": .array(["quads"])]),
        ])])
        try await core.addLocation(name: "Garage", equipment: ["bench"], in: try await core.book())
        var book = try await core.book()
        let squat = try XCTUnwrap(book.activity("x.belt_squat"))
        XCTAssertEqual(book.missing(for: squat), ["belt_squat"])
        try await core.setEquipment([try XCTUnwrap(book.equipmentId("Belt squat"))], has: true, at: "garage")
        book = try await core.book()
        XCTAssertEqual(book.missing(for: squat), [])
        let swaps = try await core.alternatives(to: "machine_leg_press", at: "garage", limit: 1000)
        XCTAssertEqual(swaps.first { $0.id == "x.belt_squat" }?.missingEquipment, [])
    }

    func testFindingEquipment() throws {
        let legs = EquipmentGroup(name: "Leg machines", items: [Equipment(id: "a", name: "Leg press"), Equipment(id: "b", name: "Hack squat machine")])
        XCTAssertEqual(legs.matching(" squat ")?.items.map(\.id), ["b"])
        XCTAssertEqual(legs.matching("leg mach"), legs)
        XCTAssertNil(legs.matching("rower"))
        let yours = EquipmentGroup(name: EquipmentGroup.yours, items: [Equipment(id: "t_bar_row", name: "T bar row")])
        XCTAssertEqual(yours.matching("T-bar"), yours)
        XCTAssertNil(yours.matching("-"))
        XCTAssertNil(EquipmentGroup(name: EquipmentGroup.yours, items: []).matching("your"))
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
        var workout = book.workout(try XCTUnwrap(book.plannedSession(planned.id)))
        XCTAssertEqual(book.changesToPlan(workout.session), [
            PlanChange(name: "Squat", detail: "barbell back → barbell front"), PlanChange(name: "Order", detail: "changed"),
        ])
        let squat = try XCTUnwrap(workout.exercises.first { $0.id == "demo_lower_squat" })
        XCTAssertEqual(squat.activityId, "barbell_front_squat")
        XCTAssertEqual(squat.plannedActivityId, "barbell_back_squat")
        XCTAssertNil(squat.effort.metrics?["load"], "the back squat's load was for the back squat")
        XCTAssertEqual(workout.weights["demo_lower_squat"]?.why, "first")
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

    func testASetLoggedBeforeASwapKeepsItsExerciseEverywhere() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today)
        var book = try await core.book(today: today)
        let id = try XCTUnwrap(book.plannedSessions(on: LocalDate.week()).first { $0.name == "Run and legs" }).id
        func workout() throws -> Workout { book.workout(try XCTUnwrap(book.plannedSession(id))) }
        func lunges() throws -> [String: [String]] {
            Dictionary(grouping: try workout().slots.filter { $0.effort.id == "demo_mixed_lunges" }, by: \.activityId)
                .mapValues { $0.map(\.id) }
        }

        try await core.start(try workout().session, in: book)
        book = try await core.book(today: today)
        let first = try XCTUnwrap(try workout().slots.first { $0.effort.id == "demo_mixed_lunges" })
        try await core.log(first, metrics: ["reps": .exact(10), "load": .exact(12, unit: "kg")], in: workout(), book: book)
        book = try await core.book(today: today)
        try await core.swap("demo_mixed_lunge", to: "barbell_back_squat", in: workout())

        book = try await core.book(today: today)
        XCTAssertEqual(try lunges(), ["walking_lunge": ["demo_mixed_lunges:1"],
                                      "barbell_back_squat": ["demo_mixed_lunges:2", "demo_mixed_lunges:3"]])
        let session = try XCTUnwrap(book.activeSession)
        let sets = try await core.efforts(in: session)
        XCTAssertEqual(sets.map(\.activityId), ["walking_lunge"], "the logbook")
        let squat = try XCTUnwrap(try workout().stations.last)
        XCTAssertNil(book.asPlanned(squat.slots[0], in: try workout())["load"], "not the lunge's, and none was done for 10 reps")

        try await core.log(squat.slots[0], metrics: ["reps": .exact(5)], in: workout(), book: book)
        book = try await core.book(today: today)
        let recap = book.recap(try workout())
        XCTAssertEqual(recap.items.map(\.id), ["demo_mixed_run", "goblet_squat", "walking_lunge", "barbell_back_squat"])
        XCTAssertEqual(recap.items.map(\.done), [nil, nil, "12 kg × 10", "5 reps"])

        try await core.swap("demo_mixed_lunge", to: "walking_lunge", in: workout())
        book = try await core.book(today: today)
        XCTAssertEqual(try lunges(), ["walking_lunge": ["demo_mixed_lunges:1", "demo_mixed_lunges:3"],
                                      "barbell_back_squat": ["demo_mixed_lunges:2"]], "swapped back")
    }

    func testAWorkoutChangesBeforeItStarts() async throws {
        let today = LocalDate.today()
        let core = try await demo(today: today)
        var book = try await core.book(today: today)
        let id = try XCTUnwrap(book.plannedSessions(on: LocalDate.week()).first { $0.name == "Run and legs" }).id
        func workout() throws -> Workout { book.workout(try XCTUnwrap(book.plannedSession(id))) }

        XCTAssertFalse(try workout().running)
        let goblet = try XCTUnwrap(try workout().rows().first { $0.id == "demo_mixed_squat" })
        let fields = try XCTUnwrap(try workout().targets(of: goblet).first).fields
        XCTAssertEqual(fields.map(\.kind), [.sets, .reps, .load, .rest])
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
        XCTAssertEqual(book.changesToPlan(planned).map(\.detail), ["3 → 4 sets", "walking → barbell reverse"],
                       "changes from before the start count too, and a weight isn't one")
        _ = try await core.finish(in: book)
        book = try await core.book(today: today)
        XCTAssertTrue(book.isDone(planned))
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

    /// A new phone taking in `sessions`, each a session's payload, as another device's app wrote them.
    private func taking(_ sessions: [JSONValue]) async throws -> Core {
        let core = try open()
        let events = sessions.enumerated().map { n, payload in
            JSONValue.object([
                "schema_version": .number(1), "kind_version": .number(1), "op": "put", "prev": .array([]),
                "id": .string("0193b2a0-0000-7000-8000-00000000010\(n)"),
                "hlc": .string("1772400000000-00000\(n)"),
                "ts": "2026-03-02T09:00:00Z", "device_id": "0193b2a0-0000-7000-8000-000000000009",
                "actor": .object(["kind": "agent", "id": "Example coach"]),
                "record": .object(["kind": "session", "id": .string("0193b2a0-0000-7000-8000-00000000020\(n)")]),
                "payload": payload,
            ])
        }
        guard case .object(var answer) = SyncTests.first else { fatalError() }
        answer["events"] = .array(events)
        let sent = JSONValue.object(answer)
        try await core.sync { _ in try JSONEncoder().encode(sent) }
        return core
    }

    func testARecordThisAppCantReadLeavesTheRest() async throws {
        let time: JSONValue = .object(["start": "2026-03-02T09:00:00Z"])
        let file: JSONValue = .object(["id": "a1", "media_type": "image/png", "bytes": .number(3e20),
                                       "sha256": .string(String(repeating: "0", count: 64))])
        let core = try await taking([
            .object(["time": time, "name": "Legs"]),
            .object(["time": time, "name": "Too large", "attachments": .array([file])]),
            .object(["time": time, "name": "Arms"]),
        ])
        let book = try await core.book()
        XCTAssertEqual(Set(book.sessions.map(\.name)), ["Legs", "Arms"])
        XCTAssertEqual(book.unreadable, 1)
    }

    func testANumberOfAnySizeCanBeShown() {
        XCTAssertEqual(Int(capped: 4.6), 5)
        XCTAssertEqual([1e300, -1e300, .infinity, .nan].map { Int(capped: $0) },
                       [1_000_000_000_000_000, -1_000_000_000_000_000, 1_000_000_000_000_000, 0])
        XCTAssertFalse(CardioFormat.clock(1e300).isEmpty)
        XCTAssertFalse(CardioFormat.duration(1e300).isEmpty)
    }

    func testTurningOffAccessToATypeKeepsItsDays() throws {
        let steps = "HKQuantityTypeIdentifierStepCount", energy = "HKQuantityTypeIdentifierActiveEnergyBurned"
        let day = { (n: Int) in Calendar.contract.startOfDay(for: LocalDate.date("2026-03-0\(n)")!) }
        let total = { (type: String, n: Int) in DailyTotal(type: type, start: day(n), end: day(n + 1), value: 100) }
        let first = HealthMapping.days([total(steps, 1), total(steps, 2), total(energy, 1)], since: day(1), sent: [:],
                                       readAt: day(3))
        XCTAssertEqual(first.sent.count, 3)
        let off = HealthMapping.days([], since: day(1), sent: first.sent, readAt: day(3))
        XCTAssertEqual(off.deleted, [], "access is off")
        XCTAssertEqual(off.sent, first.sent)
        let later = HealthMapping.days([total(steps, 1)], since: day(1), sent: first.sent, readAt: day(3))
        XCTAssertEqual(later.deleted.map(\.sourceId), ["daily:\(steps):2026-03-02"], "a day of steps taken out")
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
