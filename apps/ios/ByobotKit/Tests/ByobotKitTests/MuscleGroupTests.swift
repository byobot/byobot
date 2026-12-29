// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation
import XCTest
@testable import ByobotKit

/// The list to pick an exercise from.
final class MuscleGroupTests: XCTestCase {
    private func open() throws -> Core {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try FileManager.default.removeItem(at: dir) }
        return try Core(directory: dir, origin: Origin(app: "byobot_tests"))
    }

    private func ids(_ groups: [ActivityGroup], _ name: String) -> [String] {
        groups.first { $0.name == name }?.activities.map(\.id) ?? []
    }

    func testEveryExerciseIsListedOnceByTheMusclesItWorks() async throws {
        let book = try await open().book()
        let groups = book.exercises(cardioFirst: true)
        XCTAssertEqual(groups.map(\.name), ["Cardio"] + MuscleGroup.allCases.map(\.rawValue), "none is left over")
        XCTAssertEqual(book.exercises(cardioFirst: false).map(\.name).last, "Cardio")
        let listed = groups.flatMap(\.activities).map(\.id)
        XCTAssertEqual(listed.count, Set(listed).count)
        XCTAssertEqual(Set(listed), Set(book.activities.map(\.id)).subtracting(book.drills.activities.map(\.id)))
        XCTAssertTrue(ids(groups, "Quads").contains("barbell_back_squat"))
        XCTAssertTrue(ids(groups, "Hamstrings").contains("barbell_romanian_deadlift"))
        XCTAssertTrue(ids(groups, "Back").contains("ring_muscle_up"))
        XCTAssertTrue(book.drills.activities.map(\.id).contains("arm_circle"))
    }

    func testWhatTheGymLacksIsListedLastInItsGroup() async throws {
        let core = try open()
        try await core.addLocation(name: "Example Gym", equipment: ["barbell", "rack"], in: core.book())
        var book = try await core.book()
        let quads = { (book: Book) in self.ids(book.exercises(cardioFirst: true), "Quads") }
        let fits = quads(book).prefix { book.activity($0).map(book.missing(for:)) == [] }
        XCTAssertTrue(fits.contains("barbell_back_squat"))
        XCTAssertEqual(fits, fits.sorted { book.name(of: $0) < book.name(of: $1) }[...])
        XCTAssertTrue(quads(book).dropFirst(fits.count).allSatisfy { book.activity($0).map(book.missing(for:)) != [] })
        XCTAssertFalse(fits.contains("hack_squat"))
        try await core.setEquipment(["hack_squat_machine"], has: true, at: "example_gym")
        book = try await core.book()
        XCTAssertEqual(book.activity("hack_squat").map(book.missing(for:)), [])
    }

    func testAnExerciseOfYoursWithNoMusclesIsUnderOther() {
        let own = Activity(id: "example_carry", payload: ActivityPayload(name: "Example carry"))
        XCTAssertEqual(Book(activities: [own]).exercises(cardioFirst: false), [ActivityGroup(name: "Other", activities: [own])])
    }

    func testASearchForMusclesPutsTheirGroupFirst() async throws {
        let groups = try await open().book().exercises(cardioFirst: true)
        let find = { (text: String) in ActivityGroup.search(groups, for: text) }
        let whole = { (name: String) in groups.filter { $0.name == name } }
        XCTAssertEqual(find(""), groups)
        XCTAssertEqual(find("quads"), whole("Quads"))
        XCTAssertEqual(find("Qua"), whole("Quads"))
        XCTAssertEqual(find("back").first, whole("Back").first)
        XCTAssertTrue(ids(Array(find("back").dropFirst()), "Quads").contains("barbell_back_squat"), "then those named so")
        XCTAssertEqual(find("legs").map(\.name), ["Quads", "Hamstrings", "Glutes and hips", "Calves"])
        XCTAssertEqual(find("arms").map(\.name), ["Biceps", "Triceps", "Forearms"])
        XCTAssertEqual(find("abs"), whole("Core"))
        XCTAssertEqual(find("cardio"), whole("Cardio"))
        XCTAssertEqual(find("hack squat").flatMap(\.activities).map(\.id), ["hack_squat"])
        XCTAssertEqual(find("nothing like it"), [])
    }
}
