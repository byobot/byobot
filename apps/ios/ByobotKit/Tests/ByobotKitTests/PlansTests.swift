// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation
import XCTest
@testable import ByobotKit

/// A plan, the weeks it's laid out on and what you change in either.
final class PlansTests: XCTestCase {
    private var directory: URL!
    private let today = LocalDate.today()

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDown() { try? FileManager.default.removeItem(at: directory) }

    private func open() throws -> Core { try Core(directory: directory, origin: Origin(app: "byobot_ios")) }

    private func demo(planned: Bool = true) async throws -> Core {
        let core = try open()
        try await core.run("log", ["kind": "batch", "payload": Demo.records(today: today, planned: planned)])
        return core
    }

    func testThePlanReadsAsItsWeek() async throws {
        let book = try await demo().book(today: today)
        let following = try XCTUnwrap(book.following(on: today))
        XCTAssertEqual(following.plan.payload.name, "Example strength")
        XCTAssertLessThan(following.from, LocalDate.adding(days: -77))
        XCTAssertNil(following.until)
        let week = book.week(of: following.plan)
        XCTAssertEqual(week.map(\.day.number), week.map(\.day.number).sorted())
        XCTAssertEqual(week.size, "4 days · 27 sets · 1 cardio day")
        let on = Dictionary(week.map { ($0.workout.session.name, $0) }, uniquingKeysWith: { a, _ in a })
        let lower = try XCTUnwrap(on["Lower body"]), track = try XCTUnwrap(on["Track 800s"])
        XCTAssertEqual(lower.day, LocalDate.weekday())
        XCTAssertEqual([lower.workout.amount, lower.workout.contents],
                       ["10 sets", "Barbell Back Squat, Barbell Romanian Deadlift, Walking Lunge"])
        XCTAssertEqual(track.workout.contents, "Outdoor Run 6 × 800 m")
        XCTAssertTrue(track.workout.setsPerMuscle.isEmpty)
        XCTAssertGreaterThanOrEqual(lower.workout.setsPerMuscle["quads"] ?? 0, 6)
        XCTAssertNil(lower.workout.weights["demo_lower_squat"], "a plan has no weights")
        let squat = try XCTUnwrap(lower.workout.rows().first)
        XCTAssertEqual(lower.workout.targets(of: squat)[0].fields.map(\.kind), [.sets, .reps, .effort, .rest])
    }

    func testAChangeToThePlanIsInEveryWeekAndToADayOnlyInThatOne() async throws {
        let core = try await demo()
        var book = try await core.book(today: today)
        let plan = try XCTUnwrap(book.plans.first)
        let place = PlanPlace(plan: plan.id, workout: "demo_lower")
        func days() -> [Workout] { book.plannedSessions.filter { $0.name == "Lower body" && $0.day >= today }.map { book.workout($0) } }
        func rounds() -> [Int?] { days().map { $0.session.blocks.first { $0.id == "demo_lower_main" }?.rounds } }

        try await core.change(TargetChange(id: "demo_lower_main", rounds: 5), in: XCTUnwrap(book.workout(place.id)))
        book = try await core.book(today: today)
        XCTAssertEqual(rounds(), [5, 5, 5])
        try await core.change(TargetChange(id: "demo_lower_main", rounds: 2), in: days()[0])
        book = try await core.book(today: today)
        XCTAssertEqual(rounds(), [2, 5, 5])
        XCTAssertEqual(book.workout(at: place)?.session.blocks[1].rounds, 5)

        let first = days()[0].session.id
        XCTAssertEqual(book.planDays[first]?.changed, true)
        let restored = try await core.restore(day: first)
        book = try await core.book(today: today)
        XCTAssertEqual(rounds(), [5, 5, 5])
        try await core.undo(event: XCTUnwrap(restored))
        book = try await core.book(today: today)
        XCTAssertEqual(rounds(), [2, 5, 5])
    }

    func testADayMovesAndSkipsForOneWeek() async throws {
        let core = try await demo()
        var book = try await core.book(today: today)
        let lower = try XCTUnwrap(book.upNext(today: today))
        let next = LocalDate.adding(days: 7)
        let coming = try XCTUnwrap(book.plannedSessions(on: [next]).first)

        _ = try await core.skip(day: lower.id)
        let there = LocalDate.adding(days: 8)
        _ = try await core.move(day: coming.id, to: there)
        book = try await core.book(today: today)
        XCTAssertEqual(book.plannedSession(lower.id)?.isOn, false)
        XCTAssertNotEqual(book.upNext(today: today)?.id, lower.id)
        XCTAssertEqual(WeekProgress(book, days: LocalDate.week()).sessionsPlanned, 3)
        XCTAssertEqual(book.plannedSession(coming.id)?.day, there)
        XCTAssertEqual(book.planDays[coming.id]?.movedFrom, next)
        XCTAssertEqual(book.workout(try XCTUnwrap(book.plannedSession(coming.id))).weights["demo_lower_squat"]?.raised, true)
    }

    func testAPlanIsMadeCopiedFollowedForAWeekAndTakenOut() async throws {
        let core = try open()
        let first = try await core.addPlan(PlanPayload(name: "Example A"))
        var book = try await core.book(today: today)
        XCTAssertNil(book.following(on: today), "not until you start it")
        XCTAssertNil(book.next(after: today))
        try await core.follow(first, from: today)
        book = try await core.book(today: today)
        XCTAssertEqual(book.following(on: today), Following(plan: try XCTUnwrap(book.plan(first)), from: today))
        XCTAssertEqual(book.week(of: try XCTUnwrap(book.plan(first))).size, "")

        try await core.change(try XCTUnwrap(book.plan(first))) {
            $0.workouts = [PlanWorkout(id: "a", name: "Legs", days: [.monday, .thursday], blocks: [
                Block(id: "b", rounds: 3, efforts: [PlannedEffort(id: "e", activityId: "barbell_back_squat")]),
            ])]
        }
        book = try await core.book(today: today)
        let copied = try await core.duplicate(try XCTUnwrap(book.plan(first)), name: "Example B")
        let monday = LocalDate.week(containing: try XCTUnwrap(LocalDate.date(LocalDate.adding(days: 7))))
        try await core.follow(copied, from: monday[0], until: monday[6])
        book = try await core.book(today: today)
        XCTAssertEqual(book.plan(copied)?.workouts.map(\.name), ["Legs"])
        XCTAssertNotEqual(book.plan(copied)?.workouts.first?.id, "a")
        XCTAssertEqual(book.week(of: try XCTUnwrap(book.plan(copied))).size, "2 days · 6 sets")
        XCTAssertEqual(book.following(on: monday[2])?.plan.id, copied)
        XCTAssertEqual(book.following(on: monday[2])?.until, monday[6])
        XCTAssertEqual(book.next(after: today)?.plan.id, copied)
        XCTAssertEqual(book.next(after: monday[0])?.plan.id, first)
        XCTAssertEqual(book.following(on: LocalDate.adding(days: 21))?.plan.id, first, "then back to yours")

        let gone = try await core.remove(try XCTUnwrap(book.plan(copied)), in: book, today: today)
        book = try await core.book(today: today)
        XCTAssertEqual(book.followed, [FollowedPlan(from: today, planId: first)], "yours goes on through that week")
        for event in gone.reversed() { try await core.undo(event: event) }
        book = try await core.book(today: today)
        XCTAssertEqual(book.following(on: monday[2])?.plan.id, copied)

        let removed = try await core.remove(try XCTUnwrap(book.plan(first)), in: book, today: today)
        book = try await core.book(today: today)
        XCTAssertNil(book.plan(first))
        for event in removed.reversed() { try await core.undo(event: event) }
        book = try await core.book(today: today)
        XCTAssertEqual(book.following(on: today)?.plan.id, first)
    }

    func testWhenAPlanIsFollowedReadsShort() {
        let plan = Plan(id: "p", payload: PlanPayload(name: "Example"))
        let period = { (from: String, until: String?) in
            Following(plan: plan, from: from, until: until).period(today: "2026-12-27")
        }
        XCTAssertEqual(period("2026-11-02", nil), "since Nov 2")
        XCTAssertEqual(period("2027-01-04", nil), "from Jan 4")
        XCTAssertEqual(period("2027-01-04", "2027-01-10"), "Jan 4 – 10")
        XCTAssertEqual(period("2026-12-28", "2027-01-03"), "Dec 28 – Jan 3")
        XCTAssertEqual(period("2026-11-02", "2027-01-03"), "until Jan 3")
        XCTAssertEqual(period("2026-10-12", "2026-10-18"), "Oct 12 – 18")
    }

    func testANewPlanTakesAWorkoutForEachDay() {
        let full = PlanWorkout(id: "full", name: "Full body", days: [], blocks: []), run = PlanWorkout(id: "run", name: "Easy run", days: [], blocks: [])
        var plan = PlanPayload(name: "3-day plan")
        let week = { plan.workouts?.map { "\($0.name): \($0.days.short)" } }
        plan.put(full, on: .wednesday)
        plan.put(full, on: .monday)
        plan.put(run, on: .saturday)
        XCTAssertEqual(week(), ["Full body: Mon, Wed", "Easy run: Saturday"], "the same one on two days is one workout")
        plan.change("full") { $0.name = "All of it" }
        plan.put(full, on: .monday)
        XCTAssertEqual(week(), ["All of it: Mon, Wed", "Easy run: Saturday"], "picked again, it keeps your changes")
        plan.put(run, on: .wednesday)
        XCTAssertEqual(week(), ["All of it: Monday", "Easy run: Wed, Sat"])
        plan.keep([.wednesday, .friday])
        XCTAssertEqual(week(), ["Easy run: Wednesday"])
    }

    func testANewPlansNameIsItsOwn() {
        func named(_ names: [String]) -> Book {
            var book = Book()
            book.plans = names.map { Plan(id: $0, payload: PlanPayload(name: $0)) }
            return book
        }
        XCTAssertEqual(named([]).planName(days: 3), "3-day plan")
        XCTAssertEqual(named(["3-day plan", "3-day plan 2"]).planName(days: 3), "3-day plan 3")
        XCTAssertEqual(named(["3-day plan"]).planName(days: 3, besides: "3-day plan"), "3-day plan")
    }

    func testANewPlanCanHaveYourPlansWorkoutsElseSimpleOnes() async throws {
        var core = try open()
        var book = try await core.book(today: today)
        let first = try await core.choices(in: book, today: today)
        XCTAssertEqual(first.map(\.name), Starter.all.map(\.name))

        core = try await demo()
        book = try await core.book(today: today)
        let choices = try await core.choices(in: book, today: today)
        XCTAssertEqual(Array(choices.map(\.name).prefix(4)), book.following(on: today)?.plan.workouts.map(\.name))
        XCTAssertTrue(choices.allSatisfy(\.days.isEmpty))
        XCTAssertEqual(Set(choices.map { $0.name.lowercased() }).count, choices.count)
    }

    func testANewPlanCanHaveWhatYouDidWithoutTheWeights() async throws {
        let core = try await demo(planned: false)
        var book = try await core.book(today: today)
        let done = try await core.choices(in: book, today: today)
        let asked = done.flatMap(\.blocks).flatMap(\.efforts).compactMap(\.metrics)
        XCTAssertTrue(asked.contains { $0["reps"] != nil } && !asked.contains { $0["load"] != nil })
        var plan = PlanPayload(name: book.planName(days: 7))
        for (day, workout) in zip(Weekday.allCases, done) { plan.put(workout, on: day) }
        let id = try await core.addPlan(plan)
        book = try await core.book(today: today)
        XCTAssertEqual(book.plan(id)?.workouts.map(\.name), done.map(\.name), "the core takes them all")
    }

    func testAPlansWorkoutsAreEditedByTheirIds() {
        var plan = PlanPayload(name: "Example", workouts: [PlanWorkout(name: "Legs", days: [.friday, .monday])])
        let legs = plan.workouts![0]
        XCTAssertEqual(legs.days, [.monday, .friday])
        plan.change(legs.id) { $0.name = "Lower" }
        plan.change("gone") { $0.name = "Nothing" }
        XCTAssertEqual(plan.workouts?.map(\.name), ["Lower"])
        let full = PlanWorkout(id: "a", name: "Legs", days: [.monday], blocks: [
            Block(id: "b", efforts: [PlannedEffort(id: "e", activityId: "barbell_back_squat")]),
        ])
        let copy = full.copy(name: "Legs 2")
        XCTAssertEqual([copy.name, copy.blocks[0].efforts[0].activityId], ["Legs 2", "barbell_back_squat"])
        XCTAssertTrue(Set([copy.id, copy.blocks[0].id, copy.blocks[0].efforts[0].id]).isDisjoint(with: ["a", "b", "e"]))
    }

    func testWhatChangedReadsAsNamesAndNumbers() {
        let names = ["back_squat": "Barbell Back Squat", "barbell_rdl": "Barbell Romanian Deadlift",
                     "dumbbell_rdl": "Dumbbell Romanian Deadlift", "leg_press": "Leg Press", "curl": "Curl"]
        func block(_ id: String, _ activity: String, rounds: Int, _ metrics: Metrics = ["reps": Measure(min: 5, max: 8)]) -> Block {
            Block(id: "b" + id, rounds: rounds, efforts: [PlannedEffort(id: id, activityId: activity, metrics: metrics)])
        }
        func changes(_ after: [Block]) -> [[String]] {
            PlanChange.between([block("1", "back_squat", rounds: 4), block("2", "barbell_rdl", rounds: 3)], after) { names[$0] ?? $0 }
                .map { [$0.name, $0.detail] }
        }
        let squat = block("1", "back_squat", rounds: 4), hinge = block("2", "barbell_rdl", rounds: 3)
        XCTAssertEqual(changes([squat, hinge]), [])
        XCTAssertEqual(changes([block("1", "back_squat", rounds: 5), block("2", "dumbbell_rdl", rounds: 3)]),
                       [["Barbell Back Squat", "4 → 5 sets"], ["Romanian Deadlift", "barbell → dumbbell"]])
        XCTAssertEqual(changes([block("1", "leg_press", rounds: 4), hinge, block("3", "curl", rounds: 2)]),
                       [["Barbell Back Squat", "→ Leg Press"], ["Curl", "added"]])
        XCTAssertEqual(changes([hinge]), [["Barbell Back Squat", "removed"]])
        XCTAssertEqual(changes([hinge, squat]), [["Order", "changed"]])
        let run = [block("1", "outdoor_run", rounds: 1), block("2", "outdoor_run", rounds: 6), block("3", "outdoor_run", rounds: 1)]
        XCTAssertEqual(
            PlanChange.between(run, [run[0], run[1], block("3", "outdoor_walk", rounds: 1)]) { $0 }.map { [$0.name, $0.detail] },
            [["outdoor_run", "8 → 7 sets"], ["outdoor_walk", "added"]], "part of an exercise swapped lists it once")
        let steady = [block("1", "outdoor_run", rounds: 1, ["duration": .exact(1200, unit: "s")])]
        var walk = block("2", "outdoor_run", rounds: 1, ["duration": .exact(300, unit: "s")])
        walk.efforts[0].warmup = true
        let repeats = block("1", "outdoor_run", rounds: 6, ["duration": .exact(120, unit: "s")])
        let cardio = { (after: [Block]) in PlanChange.between(steady, after) { $0 } isCardio: { _ in true }.map(\.detail) }
        XCTAssertEqual(cardio([repeats]), ["20:00 → 6 × 2:00"])
        XCTAssertEqual(cardio([walk] + steady), ["5:00 warmup added"])
        let heavy: Metrics = ["reps": Measure(min: 3, max: 5), "load": .exact(100, unit: "kg")]
        XCTAssertEqual(changes([block("1", "back_squat", rounds: 4, heavy), hinge]), [["Barbell Back Squat", "5–8 → 3–5 reps"]],
                       "a weight isn't a change to the plan")
    }
}
