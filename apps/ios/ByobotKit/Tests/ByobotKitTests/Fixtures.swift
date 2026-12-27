import Foundation
import XCTest
@testable import ByobotKit

/// The shared fixtures at the repository root: the same files the Rust core tests against.
enum Fixtures {
    static let root: URL = {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        while dir.path != "/" {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("schema/fixtures/v1").path) {
                return dir
            }
            dir = dir.deletingLastPathComponent()
        }
        fatalError("schema/fixtures/v1 not found above \(#filePath)")
    }()

    static func json(_ path: String) throws -> JSONValue {
        try JSONValue.parse(Data(contentsOf: root.appendingPathComponent(path)))
    }

    static func items(_ path: String, _ key: String) throws -> [[String: JSONValue]] {
        try XCTUnwrap(json(path)[key]).array.compactMap { if case .object(let o) = $0 { return o } else { return nil } }
    }

    /// Sets logged by planned effort and round, each done as the activity `blocks` plan, or as `activity`.
    static func logged(_ done: [String: [Int]], in blocks: [Block], as activity: String? = nil)
        -> [String: [Int: PerformedEffort]] {
        let planned = Dictionary(uniqueKeysWithValues: blocks.flatMap(\.efforts).map { ($0.id, $0.activityId) })
        return Dictionary(uniqueKeysWithValues: done.map { effort, rounds in
            (effort, Dictionary(uniqueKeysWithValues: rounds.map { round in
                (round, PerformedEffort(id: "\(effort)\(round)", activityId: activity ?? planned[effort] ?? "",
                                        performedAt: "2026-12-22T12:00:00Z", planned: "s", part: effort, round: round))
            }))
        })
    }

    static func data(_ value: JSONValue) throws -> Data {
        try JSONEncoder().encode(value)
    }

    /// Activities and planned sessions of every shape, for the app's own tests.
    struct Plan: Decodable {
        var activities: [Activity]
        var plannedSessions: [PlannedSession]

        enum CodingKeys: String, CodingKey {
            case activities
            case plannedSessions = "planned_sessions"
        }

        func session(_ id: String) throws -> PlannedSession {
            try XCTUnwrap(plannedSessions.first { $0.id == id }, id)
        }
    }

    static func plan() throws -> Plan {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("plan.json")
        return try JSONDecoder().decode(Plan.self, from: Data(contentsOf: url))
    }

    /// A book of the plan, with what the store would add to it.
    static func book(sessions: [PerformedSession] = [], efforts: [PerformedEffort] = [],
                     swappedFrom: [String: String] = [:], lastTimes: [String: LastTime] = [:],
                     locations: [Location] = [], settings: [String: JSONValue] = [:]) throws -> Book {
        let plan = try plan()
        return Book(activities: plan.activities, locations: locations, settings: settings,
                    plannedSessions: plan.plannedSessions, sessions: sessions, efforts: efforts, swappedFrom: swappedFrom,
                    lastTimes: lastTimes)
    }
}

extension Dictionary where Key == String, Value == JSONValue {
    func string(_ key: String) -> String? {
        if case .string(let s)? = self[key] { return s }
        return nil
    }
}

extension Record where Payload == EffortPayload {
    init(id: String, activityId: String, performedAt: String, session: String? = nil, planned: String? = nil,
         part: String? = nil, round: Int? = nil, metrics: Metrics? = nil) {
        let links = Links(partOf: session.map { Ref(kind: "session", id: $0) },
                          answers: planned.map { Ref(kind: "planned_session", id: $0, part: part) })
        self.init(id: id, payload: EffortPayload(time: RecordTime(start: performedAt), status: .completed,
                                                 links: session == nil && planned == nil ? nil : links,
                                                 activityId: activityId, round: round, metrics: metrics))
    }
}

extension Record where Payload == SessionPayload {
    init(id: String, startedAt: String, endedAt: String? = nil, planned: String? = nil, locationId: String? = nil) {
        self.init(id: id, payload: SessionPayload(
            time: RecordTime(start: startedAt, end: endedAt), status: endedAt == nil ? .inProgress : .completed,
            links: planned.map { Links(answers: Ref(kind: "planned_session", id: $0)) }, locationId: locationId))
    }
}
