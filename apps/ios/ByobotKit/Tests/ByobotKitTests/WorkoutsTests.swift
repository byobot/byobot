import XCTest
@testable import ByobotKit

/// The workouts you can start again, and finding one.
final class WorkoutsTests: XCTestCase {
    private let today = "2026-12-27"

    private func activity(_ id: String, _ muscles: [String]) -> Activity {
        let name = id.replacingOccurrences(of: "_", with: " ").capitalized
        return Activity(id: id, payload: ActivityPayload(name: name, tags: muscles.isEmpty ? ["cardio"] : nil,
                                                         targets: muscles.isEmpty ? nil : Targets(main: muscles)))
    }

    private lazy var library = [
        activity("bench_press", ["pecs"]), activity("barbell_row", ["lats"]), activity("back_squat", ["quads"]),
        activity("plank", ["abs"]), activity("outdoor_run", []), activity("rower", []),
    ]

    private struct Item {
        var name: String?
        var days: Int
        var activities: [String]
        var plan: String?
        var cardio: DoneActivity?
    }

    private func short(_ day: String) -> String {
        LocalDate.date(day)?.formatted(.dateTime.month(.abbreviated).day()) ?? ""
    }

    /// Workouts done and planned, by how many days from today.
    private func workouts(_ done: [Item], plan: [Item] = []) -> (known: Workouts, book: Book) {
        let day = { (offset: Int) in LocalDate.adding(days: offset, to: LocalDate.date(self.today) ?? Date()) }
        let link = { (plan: String?) in plan.map { Links(partOf: Ref(kind: "plan", id: $0)) } }
        let sessions = done.enumerated().map { index, item in
            PerformedSession(id: "s\(index)", payload: SessionPayload(
                time: RecordTime(start: "\(day(item.days))T12:00:00Z", end: "\(day(item.days))T13:00:00Z"),
                status: .completed, links: link(item.plan), name: item.name))
        }
        let planned = plan.enumerated().map { index, item in
            PlannedSession(id: "p\(index)", payload: PlannedSessionPayload(
                time: RecordTime(start: "\(day(item.days))T00:00:00Z"), links: link(item.plan), name: item.name ?? "",
                blocks: [Block(id: "b", efforts: item.activities.map { PlannedEffort(id: $0, activityId: $0) })]))
        }
        let book = Book(activities: library, plannedSessions: planned, sessions: sessions)
        let did = done.enumerated().flatMap { index, item in
            item.cardio.map { [DoneActivity(session: "s\(index)", activity: item.activities[0], sets: $0.sets, meters: $0.meters,
                                            seconds: $0.seconds, each: $0.each, unit: $0.unit)] }
                ?? item.activities.map { DoneActivity(session: "s\(index)", activity: $0, sets: 3) }
        }
        return (Workouts(book, done: did, today: today), book)
    }

    func testThePlansComeByDayThenTheOnesDoneNewestFirst() {
        let push = ["bench_press"], pull = ["barbell_row"], legs = ["back_squat"]
        let (known, book) = workouts(
            [Item(name: "Legs", days: -4, activities: legs, plan: "p"), Item(name: "Push", days: -5, activities: push, plan: "p"),
             Item(name: "Easy run", days: -1, activities: ["outdoor_run"]), Item(name: "Hotel", days: -90, activities: pull),
             Item(name: "Pull", days: -9, activities: pull), Item(name: "Push", days: -3, activities: push),
             Item(name: "Empty", days: -2, activities: [])],
            plan: [Item(name: "Legs", days: 0, activities: legs, plan: "p"), Item(name: "Push", days: 2, activities: push, plan: "p"),
                   Item(name: "Track", days: 1, activities: ["outdoor_run"], plan: "p"),
                   Item(name: "Push", days: 5, activities: push, plan: "p"), Item(name: "Class", days: 3, activities: legs)])
        let all = known.find(" ", in: book)
        XCTAssertEqual(all.coming.map(\.name), ["Track", "Push"])
        XCTAssertEqual(all.coming.map(\.kind), [.planned("p2"), .planned("p1")])
        XCTAssertEqual(all.coming.map { $0.label(today: today) }, ["Tomorrow", "Tuesday"])
        XCTAssertEqual(all.done.map(\.name), ["Easy run", "Legs", "Pull", "Hotel"], "today's is on Today; done, it can be done again")
        XCTAssertEqual(all.done.map { $0.label(today: today) },
                       ["Last done yesterday", "Last done Wednesday", "Last done \(short("2026-12-18"))", "Last done \(short("2026-09-28"))"])
        XCTAssertEqual(all.done.map { $0.when(today: today) }, ["Yesterday", "Wednesday", short("2026-12-18"), short("2026-09-28")])
    }

    /// The cards' names with those done, by how many days ago, in a library that has every starter's exercises.
    private func cards(_ done: [(name: String, ago: Int)]) -> [String] {
        library += Set(Starter.all.flatMap { $0.blocks.flatMap(\.efforts).map(\.activityId) }).subtracting(library.map(\.id))
            .map { activity($0, ["quads"]) }
        return workouts(done.map { Item(name: $0.name, days: -$0.ago, activities: ["back_squat"]) }).known.cards.map(\.name)
    }

    func testTheFirstCardsAreStarters() {
        XCTAssertEqual(workouts([]).known.cards.map(\.name), ["Easy run"], "none this library can't make")
        XCTAssertEqual(cards([]), ["Full body", "Easy run", "Upper body", "Lower body"])
        XCTAssertEqual(workouts([]).known.cards.map { $0.label(today: today) }, [nil, nil, nil, nil])
        XCTAssertEqual(workouts([]).known.find("run", in: Book(activities: library)).done, [], "they aren't yours to find")
    }

    func testYourOwnTakeTheStartersPlacesLongestAgoFirst() {
        XCTAssertEqual(cards([("Full body", 1)]), ["Full body", "Easy run", "Upper body"])
        XCTAssertEqual(cards([("Pull", 1), ("Push", 3)]), ["Push", "Pull", "Full body"])
        XCTAssertEqual(cards([("Pull", 1), ("Push", 3), ("Legs", 5)]), ["Legs", "Push", "Pull"])
        XCTAssertEqual(cards((1...8).map { ("Day \($0)", $0) }), ["Day 6", "Day 5", "Day 4", "Day 3", "Day 2", "Day 1"])
        XCTAssertEqual(cards([("Pull", 90), ("Push", 100), ("Hotel", 140)]), ["Push", "Pull", "Full body"],
                       "the four weeks before you stopped")
    }

    func testASwipeMovesByOneCard() {
        let rest = { (from: CGFloat, toward: CGFloat) in CardStep.rest(from: from, toward: toward, step: 350, end: 674) }
        XCTAssertEqual(rest(0, 60), 0, "too short to count")
        XCTAssertEqual(rest(0, 120), 350)
        XCTAssertEqual(rest(0, 900), 350, "a hard one too")
        XCTAssertEqual(rest(350, 1000), 674, "the last card ends at the page's margin")
        XCTAssertEqual(rest(674, 500), 350)
        XCTAssertEqual(rest(0, -200), 0)
        XCTAssertEqual(CardStep.rest(from: 0, toward: 300, step: 350, end: -20), 0, "one card stays put")
    }

    func testAPlansWorkoutIsOneWhateverYouSwappedInIt() {
        let (known, _) = workouts([
            Item(name: "Push", days: -2, activities: ["bench_press", "plank"], plan: "p"),
            Item(name: "push", days: -9, activities: ["bench_press"], plan: "p"),
            Item(name: "Upper body", days: -10, activities: ["bench_press", "barbell_row"]),
            Item(name: "Upper body", days: -11, activities: ["barbell_row", "bench_press"]),
            Item(name: "Upper body", days: -12, activities: ["bench_press"]),
        ])
        XCTAssertEqual(known.done.map(\.id), ["s0", "s2", "s4"],
                       "without a plan, other exercises make another workout")
    }

    func testTheLastTenAreShownAndASearchFindsTheRest() {
        let (known, book) = workouts((1...12).flatMap { n in
            [Item(name: "Day \(n)", days: -n, activities: ["bench_press"]), Item(name: "Day \(n)", days: -n - 20, activities: ["bench_press"])]
        })
        XCTAssertEqual(known.find("", in: book).done.map(\.name), (1...10).map { "Day \($0)" }, "each once, where you last did it")
        XCTAssertEqual(known.find("day 12", in: book).done.map(\.name), ["Day 12"])
        XCTAssertEqual(known.find("bench", in: book).done.count, 12)
    }

    func testMusclesFindTheWorkoutsNamedAfterThem() {
        let (known, book) = workouts([Item(name: "Full body", days: -1, activities: ["back_squat"]),
                                      Item(name: "Back day", days: -2, activities: ["barbell_row"])])
        XCTAssertEqual(known.find("back", in: book).done.map(\.name), ["Back day"])
        XCTAssertEqual(known.find("back squat", in: book).done.map(\.name), ["Full body"])
    }

    func testCardioSaysHowFarAndHowLong() {
        let run = { (cardio: DoneActivity) in
            self.workouts([Item(name: "Run", days: -1, activities: ["outdoor_run"], cardio: cardio)]).known.done[0].detail
        }
        XCTAssertEqual(run(DoneActivity(session: "", activity: "", sets: 1, meters: 5000, seconds: 1570, each: 5000, unit: "km")),
                       "5 km in 26:10")
        XCTAssertEqual(run(DoneActivity(session: "", activity: "", sets: 6, meters: 4800, seconds: 1362, each: 800, unit: "m")),
                       "6 × 800 m")
        XCTAssertEqual(run(DoneActivity(session: "", activity: "", sets: 2, meters: 4000, seconds: 1200, unit: "m")),
                       "4,000 m in 20:00")
        XCTAssertEqual(run(DoneActivity(session: "", activity: "", sets: 1, seconds: 1200)), "20:00")
        XCTAssertEqual(run(DoneActivity(session: "", activity: "", sets: 1)), "Outdoor Run")
    }

    func testAWordFindsANameOrAnExercise() {
        let (known, book) = workouts([
            Item(name: "Upper", days: -1, activities: ["bench_press", "barbell_row"]),
            Item(name: "Bench day", days: -2, activities: ["bench_press"]),
            Item(name: "Easy run", days: -3, activities: ["outdoor_run"]), Item(days: -4, activities: ["back_squat", "plank"]),
        ])
        let names = { (text: String) in known.find(text, in: book).done.map(\.name) }
        XCTAssertEqual(names("bench"), ["Upper", "Bench day"])
        XCTAssertEqual(names("ROW upper"), ["Upper"], "every word, in any order")
        XCTAssertEqual(names("outdoor"), ["Easy run"], "cardio too")
        XCTAssertEqual(names("lower"), ["Lower body"], "one nobody named")
        XCTAssertEqual(names("bench squat"), [])
    }

    func testAWorkoutNobodyNamedSaysWhatItWorks() {
        let book = Book(activities: library)
        XCTAssertEqual(book.workoutName(["bench_press", "barbell_row", "plank"]), "Upper body")
        XCTAssertEqual(book.workoutName(["back_squat", "plank"]), "Lower body")
        XCTAssertEqual(book.workoutName(["bench_press", "back_squat", "rower"]), "Rower + Full body")
        XCTAssertEqual(book.workoutName(["bench_press", "bench_press"]), "Bench Press")
        XCTAssertEqual(book.workoutName(["outdoor_run", "rower"]), "Cardio")
        XCTAssertEqual(book.workoutName(["outdoor_run", "rower", "plank"]), "Cardio + Core")
        XCTAssertEqual(book.workoutName(["rower", "someones_own"]), "Rower + Workout")
    }

    func testAnExerciseIsAskedForAsLastTime() {
        let set = { (reps: Double, load: Double) -> Metrics in ["reps": .exact(reps), "load": .exact(load, unit: "kg"), "rir": .exact(1)] }
        let block = { (id: Int, last: [Metrics]) in Block(self.library[id], last: last, number: 2) }
        let same = block(0, [set(8, 70), set(8, 70), set(7, 70)])
        XCTAssertEqual(same.rounds, 3)
        XCTAssertEqual(same.efforts.map(\.metrics), [["reps": .exact(8), "load": .exact(70, unit: "kg")]])
        let climbing = block(0, [set(10, 60), set(8, 70)])
        XCTAssertEqual(climbing.rounds, 1)
        XCTAssertEqual(climbing.efforts.map(\.id), ["b2_1", "b2_2"])
        XCTAssertEqual(climbing.efforts.map { $0.metrics?["load"]?.display }, ["60 kg", "70 kg"])
        let new = block(0, [])
        XCTAssertEqual(new.rounds, 3)
        XCTAssertNil(new.efforts[0].metrics)
        XCTAssertEqual(block(4, []).efforts[0].metrics, ["duration": .exact(1200, unit: "s")])
        XCTAssertEqual(block(4, [["distance": .exact(5, unit: "km"), "heart_rate": .exact(150)]]).efforts[0].metrics,
                       ["distance": .exact(5, unit: "km")])
    }
}
