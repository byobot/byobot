import Foundation
import XCTest
@testable import ByobotKit

final class ComparisonTests: XCTestCase {
    private func every(_ kilograms: Double) -> [Comparison] {
        (0..<60).compactMap { Comparison.lifted(kilograms, turn: $0) }
    }

    func testAnElephantIsAnElephant() {
        let first = Comparison.lifted(6050, turn: 0)
        XCTAssertEqual(first?.scene, "elephant")
        XCTAssertEqual(first?.finished, "You lifted an elephant.")
        XCTAssertEqual(first?.soFar, "An elephant so far.")
        XCTAssertEqual(first?.shared, "I lifted an elephant.")
        XCTAssertEqual(Comparison.lifted(18_100, turn: 0)?.finished, "You lifted 3 elephants.")
        XCTAssertEqual(Comparison.lifted(18_100, turn: 0)?.scene, "elephants")
    }

    func testBigThingsAndBigNumbersTakeTurns() {
        let said = (0..<4).compactMap { Comparison.lifted(6050, turn: $0)?.finished }
        XCTAssertEqual(said, ["You lifted an elephant.", "You lifted 10,000 basketballs.",
                              "You lifted an elephant.", "You lifted 490 corgis."])
        XCTAssertEqual(Set(every(6050).map(\.scene)), ["elephant", "basketballs", "corgis", "golf_balls", "quarters"])
        XCTAssertEqual(Comparison.lifted(6050, turn: 7), Comparison.lifted(6050, turn: 7), "a workout keeps its own")
    }

    func testEveryAmountSaysSomethingTrue() {
        for kilograms in stride(from: 5.0, through: 40_000, by: 7.5) {
            XCTAssertNotNil(Comparison.lifted(kilograms, turn: 0), "\(kilograms) kg")
        }
        XCTAssertNil(Comparison.lifted(0, turn: 0))
        XCTAssertNil(Comparison.lifted(2, turn: 3))
        XCTAssertEqual(Comparison.lifted(3420, turn: 0)?.finished, "You lifted 5 cows.")
        XCTAssertFalse(every(3000).contains { $0.scene.hasPrefix("cows") }, "4.4 cows is neither 4 nor 5")
        XCTAssertTrue(every(1890).contains { $0.finished == "You lifted the Liberty Bell twice." })
        XCTAssertTrue(every(2270).contains { $0.finished == "You lifted $100,000 in quarters." })
    }

    func testEveryComparisonHasItsAnimation() throws {
        let scenes = Fixtures.root.appendingPathComponent("apps/ios/Byobot/Scenes")
        let drawn = Set(try FileManager.default.contentsOfDirectory(atPath: scenes.path)
            .filter { $0.hasSuffix(".gif") }.map { String($0.dropLast(4)) })
        var used: Set = ["titanic", "station"]
        for kilograms in stride(from: 5.0, through: 40_000, by: 20) { used.formUnion(every(kilograms).map(\.scene)) }
        XCTAssertEqual(used, drawn)
    }

    func testARunGoesPastTitanics() {
        XCTAssertEqual(Comparison.passed(4800, on: "outdoor_run")?.finished, "You ran past 18 Titanics.")
        XCTAssertEqual(Comparison.passed(270, on: "treadmill_walk")?.finished, "You walked past the Titanic.")
        XCTAssertEqual(Comparison.passed(42_195, on: "outdoor_ride")?.shared, "I rode past 160 Titanics.")
        XCTAssertNil(Comparison.passed(2000, on: "rower"), "7.4 is neither 7 nor 8")
        XCTAssertEqual(Comparison.passed(2150, on: "rower")?.finished, "You rowed past 8 Titanics.")
        XCTAssertNil(Comparison.passed(0, on: nil))
    }

    func testTimeAloneFliesWithTheSpaceStation() {
        XCTAssertEqual(Comparison.during(30 * 60, on: "treadmill_run", miles: false)?.finished,
                       "You ran while the space station flew 14,000 km.")
        XCTAssertEqual(Comparison.during(30 * 60, on: nil, miles: true)?.finished,
                       "You trained while the space station flew 8,800 miles.")
        XCTAssertEqual(Comparison.during(30 * 60, on: nil, miles: false)?.soFar,
                       "The space station has flown 14,000 km so far.")
        XCTAssertNil(Comparison.during(20, on: nil, miles: false))
    }
}
