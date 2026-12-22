import Foundation
import XCTest
@testable import ByobotKit

final class HeartRateTests: XCTestCase {
    func testAStrapsMeasurement() {
        XCTAssertEqual(HeartRate.bpm(Data([0b0, 72])), 72)
        XCTAssertEqual(HeartRate.bpm(Data([0b1, 0x2C, 0x01])), 300, "two bytes, the low one first")
        XCTAssertEqual(HeartRate.bpm(Data([0b10110, 151, 0x88, 0x01])), 151, "on the skin, with beat times after it")
        XCTAssertNil(HeartRate.bpm(Data([0b100, 60])), "off the skin")
        XCTAssertNil(HeartRate.bpm(Data([0b0, 0])))
        XCTAssertNil(HeartRate.bpm(Data([0b1, 72])))
        XCTAssertNil(HeartRate.bpm(Data()))
    }

    func testZonesAreShareOfYourHighest() {
        XCTAssertEqual([90, 119, 120, 145, 165, 180, 205].map { HeartRate.zone($0, highest: 200) }, [1, 1, 2, 3, 4, 5, 5])
    }

    func testTheAverageOfAStep() {
        let start = Date(timeIntervalSince1970: 1000)
        var trace = HeartRateTrace()
        for (n, bpm) in [100, 140, 150, 161, 200].enumerated() { trace.add(bpm, at: start.addingTimeInterval(Double(n))) }
        XCTAssertEqual(trace.average(from: start.addingTimeInterval(1), to: start.addingTimeInterval(3)), 150)
        XCTAssertNil(trace.average(from: start.addingTimeInterval(10), to: start.addingTimeInterval(20)))
    }
}
