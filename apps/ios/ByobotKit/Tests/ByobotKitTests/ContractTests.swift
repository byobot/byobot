import Foundation
import XCTest
@testable import ByobotKit

/// The generated types against the shared contract fixtures: every payload the app reads decodes and encodes back
/// to the same JSON, so no field is dropped, renamed or reshaped on the way through.
final class ContractTests: XCTestCase {
    func roundTrip<T: Codable>(_ type: T.Type, _ value: JSONValue, _ name: String) throws {
        let decoded: T
        do {
            decoded = try JSONDecoder().decode(T.self, from: Fixtures.data(value))
        } catch {
            return XCTFail("\(name): does not decode as \(T.self): \(error)")
        }
        let again = try JSONValue.parse(JSONEncoder().encode(decoded))
        XCTAssertEqual(again, value, "\(name): \(T.self) does not encode back to the same JSON")
    }

    func testEachKindTheAppReadsRoundTripsAsItsType() throws {
        var checked = Set<String>()
        for item in try Fixtures.items("schema/fixtures/v1/cases.json", "cases") {
            guard item.string("outcome") == "accepted", let event = item["data"], event["op"] == "put",
                  (event["erased_by"] ?? .null) == .null,
                  let kind = event["record"]?["kind"]?.string, let payload = event["payload"] else { continue }
            let name = item.string("name") ?? kind
            let coreConvertsIt = kind == "location" && event["kind_version"] == .number(2)
            if coreConvertsIt { continue }
            switch kind {
            case "activity": try roundTrip(ActivityPayload.self, payload, name)
            case "location": try roundTrip(LocationPayload.self, payload, name)
            case "setting": try roundTrip(SettingPayload.self, payload, name)
            case "planned_session": try roundTrip(PlannedSessionPayload.self, payload, name)
            case "session": try roundTrip(SessionPayload.self, payload, name)
            case "effort": try roundTrip(EffortPayload.self, payload, name)
            default: continue
            }
            checked.insert(kind)
        }
        XCTAssertEqual(checked.count, 6, "\(checked.sorted())")
    }

    func testAParentOfAnotherKindLeavesARecordUnattached() {
        XCTAssertEqual(Links(partOf: Ref(kind: "session", id: "s1")).parent(of: "session"), "s1")
        XCTAssertNil(Links(partOf: Ref(kind: "lab_report", id: "s1")).parent(of: "session"))
        XCTAssertNil(Links().parent(of: "session"))
    }

    /// The core and the app read the same text as the same instant and day.
    func testTimesReadAsTheCoreReadsThem() throws {
        for item in try Fixtures.items("schema/fixtures/v1/times.json", "timestamps") {
            let text = try XCTUnwrap(item.string("text"))
            var micros: Int64?
            if case .number(let n)? = item["micros"] { micros = Int64(n) }
            XCTAssertEqual(Timestamp.micros(text), micros, text)
        }
        for item in try Fixtures.items("schema/fixtures/v1/times.json", "dates") {
            let text = try XCTUnwrap(item.string("text"))
            XCTAssertEqual(LocalDate.valid(text), item["valid"] == .bool(true), text)
        }
    }

    func testWholeNumbersStayWhole() throws {
        let m: Metrics = ["reps": .exact(5), "load": .exact(102.5, unit: "kg"), "x.grade": .text("V4"),
                          "rir": Measure(min: 1, max: 2)]
        let json = String(decoding: try JSONEncoder().encode(m), as: UTF8.self)
        XCTAssertTrue(json.contains("\"value\":5}") || json.contains("\"value\":5,"), json)
        XCTAssertFalse(json.contains("5.0"), json)
        XCTAssertTrue(json.contains("102.5"), json)
        XCTAssertTrue(json.contains("\"min\":1"), json)
    }

    func testScalarsKeepTheirKind() throws {
        let values = try JSONDecoder().decode([Scalar].self, from: Data("[true, 1, 1.5, \"V4\", false, 0]".utf8))
        XCTAssertEqual(values, [.bool(true), .number(1), .number(1.5), .string("V4"), .bool(false), .number(0)])
    }

    func testMetricRegistryMatchesTheContract() throws {
        guard case .object(let doc) = try Fixtures.json("schema/v1/registry.json"),
              case .object(let codes)? = doc["codes"] else { return XCTFail("registry not found") }
        XCTAssertEqual(Set(MetricRegistry.all.map(\.name)), Set(codes.keys))
        var healthkit: [String: String] = [:]
        for spec in MetricRegistry.all {
            guard case .object(let code)? = codes[spec.name] else { continue }
            var units: Set<String> = []
            if case .object(let u)? = code["units"] { units = Set(u.keys) }
            XCTAssertEqual(Set(spec.units), units, spec.name)
            XCTAssertEqual(spec.units.first, code.string("unit"), spec.name)
            if case .number(let max)? = code["maximum"] { XCTAssertEqual(spec.maximum, max, spec.name) }
            XCTAssertEqual(spec.exclusiveMinimum, code["exclusive_minimum"] != nil, spec.name)
            if let hk = code.string("healthkit") { healthkit[hk] = spec.name }
        }
        XCTAssertEqual(MetricRegistry.healthkit, healthkit)
        XCTAssertEqual(MetricRegistry.spec("load")?.units, ["kg", "[lb_av]"])
        XCTAssertEqual(MetricRegistry.spec("reps")?.kind, .integer)
        XCTAssertEqual(MetricRegistry.sorted(["x.b", "load", "x.a", "reps"]), ["reps", "load", "x.a", "x.b"])
        XCTAssertEqual(MetricRegistry.spec("sleep_stage")?.values, HealthMapping.sleepStages.sorted { $0.key < $1.key }.map(\.value))
        XCTAssertTrue(MetricRegistry.isCustom("x.grade"))
        XCTAssertFalse(MetricRegistry.isCustom("grade"))
        XCTAssertFalse(MetricRegistry.isCustom("x.Grade"))
    }

    func testTheSettingsTheAppWritesAreInTheRegistry() throws {
        guard case .object(let doc) = try Fixtures.json("schema/v1/registry.json"),
              case .object(let settings)? = doc["settings"] else { return XCTFail("registry not found") }
        XCTAssertEqual(Set(SettingId.allCases.map(\.rawValue)), Set(settings.keys))
    }

    func testMeasureDisplay() {
        XCTAssertEqual(Measure.exact(100, unit: "kg").display, "100 kg")
        XCTAssertEqual(Measure.exact(225, unit: "[lb_av]").display, "225 lb")
        XCTAssertEqual(Measure(min: 140, max: 150, unit: "/min").display, "140–150 bpm")
        XCTAssertEqual(Measure(min: 6, max: 8).display, "6–8")
        XCTAssertEqual(Measure(min: 8).display, "≥ 8")
        XCTAssertEqual(Measure.exact(8.5).display, "8.5")
        XCTAssertEqual(Measure.text("3010").display, "3010")
    }
}
