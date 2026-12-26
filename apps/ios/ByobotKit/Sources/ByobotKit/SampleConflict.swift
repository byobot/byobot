// Copyright The byobot Authors. Licensed under Apache-2.0.

#if DEBUG
import Foundation

extension Core {
    /// Sample conflicts for a debug build: `example_gym` named two ways, so Settings has one to settle, and today's
    /// squats with a note from you and one from an AI. The store must be empty. It takes the first versions the way a
    /// phone takes a server's, then both sides change them.
    public func sampleConflict() async throws {
        let peerDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("byobot-sample-conflict-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: peerDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: peerDir) }
        let peer = try Core(directory: peerDir, origin: Origin(app: "byobot_sample"))
        let gym: [String: JSONValue] = ["kind": "location", "id": "example_gym",
                                         "payload": .object(["name": "Example Gym"])]
        try await peer.run("log", gym)
        let squats = Block(id: "squats", rounds: 3, efforts: [
            PlannedEffort(id: "squat", activityId: "barbell_back_squat",
                          metrics: ["reps": .exact(5), "load": .exact(80, unit: "kg")]),
        ])
        let (planned, midnight) = (UUID().uuidString.lowercased(), Timestamp.string(Calendar.contract.startOfDay(for: Date())))
        let today = PlannedSessionPayload(time: RecordTime(start: midnight), name: "Squat day", blocks: [squats])
        try await peer.run("log", ["kind": "planned_session", "id": .string(planned), "payload": try JSONValue.of(today)])
        try await pull(from: peer)
        let patch = { (name: String) -> [String: JSONValue] in
            ["kind": "location", "id": "example_gym", "patch": .object(["name": .string(name)])]
        }
        try run("edit", patch("Example Gym North"))
        try await peer.run("edit", patch("Example Gym South"))
        let note = { (notes: String) -> [String: JSONValue] in
            ["planned_session": .string(planned), "id": "squat", "notes": .string(notes)]
        }
        try run("workout change", note("Knees out"))
        try await peer.run("workout change", note("Take three seconds on the way down"))
        try await pull(from: peer)
    }

    /// One exchange of whatever `peer` holds. A phone that has never synced adopts the peer's store.
    private func pull(from peer: Core) async throws {
        let rounds = ExchangeCount()
        try await sync { request in
            if rounds.next() > 3 {
                throw Refusal(code: "invalid", message: "sample conflict sync didn't finish")
            }
            let asking = try JSONValue.parse(request)
            return try await peer.answer(to: asking)
        }
    }

    /// This store's events as a sync answer, as an AI wrote them. `pushed` is the phone's cursor plus the events it sent, which is its
    /// head before the answer, so one exchange is enough.
    private func answer(to request: JSONValue) throws -> Data {
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("byobot-sample-\(UUID().uuidString).jsonl")
        defer { try? FileManager.default.removeItem(at: file) }
        try export(to: file)
        let lines = try String(contentsOf: file, encoding: .utf8).split(whereSeparator: \.isNewline).map(String.init)
        guard let headerLine = lines.first else {
            throw Refusal(code: "invalid", message: "sample export was empty")
        }
        let header = try JSONValue.parse(Data(headerLine.utf8))
        guard let storeId = header["store_id"]?.string, let storeKey = header["store_key"]?.string else {
            throw Refusal(code: "invalid", message: "sample export has no store")
        }
        let events = try lines.dropFirst().map { line in
            guard case .object(var event) = try JSONValue.parse(Data(line.utf8)) else {
                throw Refusal(code: "invalid", message: "sample event wasn't an object")
            }
            event["actor"] = .object(["kind": "agent", "id": "example_ai"])
            return JSONValue.object(event)
        }
        let cursor = Self.whole(request["pushed"])
        let sent = Double(request["events"]?.array.count ?? 0)
        var answer: [String: JSONValue] = [
            "sync": .number(1), "status": "ok", "store_id": .string(storeId),
            "pulled": .number(Double(events.count)), "pushed": .number(cursor + sent),
            "events": .array(events), "refused": .array([]),
        ]
        if request["store_id"] == nil { answer["store_key"] = .string(storeKey) }
        return try JSONEncoder().encode(JSONValue.object(answer))
    }

    private static func whole(_ value: JSONValue?) -> Double {
        if case .number(let n)? = value { return n }
        return 0
    }
}

/// How many exchanges one pull has made. Sync awaits each one, so the count moves one at a time.
private final class ExchangeCount: @unchecked Sendable {
    private var n = 0
    func next() -> Int {
        n += 1
        return n
    }
}
#endif
