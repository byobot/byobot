// Records as the core lists them: each one's id and the payload it holds now.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// A live record: its id and its current payload.
@dynamicMemberLookup
public struct Record<Payload: Codable & Hashable & Sendable>: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var payload: Payload
    /// Two writers changed it at once; this is the version reads show.
    public var conflict: Bool?

    public init(id: String, payload: Payload, conflict: Bool? = nil) {
        self.id = id
        self.payload = payload
        self.conflict = conflict
    }

    public subscript<T>(dynamicMember path: KeyPath<Payload, T>) -> T {
        payload[keyPath: path]
    }
}

public typealias Activity = Record<ActivityPayload>
public typealias Location = Record<LocationPayload>
public typealias PlannedSession = Record<PlannedSessionPayload>
public typealias PerformedSession = Record<SessionPayload>
public typealias PerformedEffort = Record<EffortPayload>
public typealias Setting = Record<SettingPayload>

extension Links {
    /// The id of the parent this names, if it is of `kind`.
    func parent(of kind: String) -> String? {
        partOf?.kind == kind ? partOf?.id : nil
    }
}

extension Record where Payload == EffortPayload {
    public var performedAt: String { payload.time.start }
    public var sessionId: String? { payload.links?.parent(of: "session") }
    public var plannedSessionId: String? { payload.links?.answers?.id }
    public var plannedEffortId: String? { payload.links?.answers?.part }
    /// A set that counts toward training: not a warmup, and not skipped or cancelled.
    public var isWorkingSet: Bool {
        payload.warmup != true && payload.status != .skipped && payload.status != .cancelled
    }
}

extension Record where Payload == SessionPayload {
    public var startedAt: String { payload.time.start }
    public var endedAt: String? { payload.time.end }
    public var plannedSessionId: String? { payload.links?.answers?.id }
    public var planId: String? { payload.links?.parent(of: "plan") }

    /// From start to end, once it has ended.
    public var duration: TimeInterval? {
        guard let end = endedAt.flatMap(Timestamp.date), let start = Timestamp.date(startedAt) else { return nil }
        return end.timeIntervalSince(start)
    }
}

extension Record where Payload == PlannedSessionPayload {
    public var planId: String? { payload.links?.parent(of: "plan") }
    /// The date it is planned for, in the offset it was written in.
    public var day: String { String(payload.time.start.prefix(10)) }
    /// It's still to be done: not skipped or cancelled.
    public var isOn: Bool { payload.status != .skipped && payload.status != .cancelled }

    /// A workout with nothing in it yet.
    public static var empty: Self { Self(id: "", payload: PlannedSessionPayload(time: RecordTime(start: ""), name: "", blocks: [])) }
}

extension PlannedSessionPayload {
    /// What it's for: its activities that aren't warmups.
    var work: [String] { blocks.flatMap(\.efforts).filter { $0.warmup != true }.map(\.activityId) }
}

extension Record where Payload == ActivityPayload {
    /// A run, a ride or time on a machine, done on a clock.
    public var isCardio: Bool { payload.tags?.contains("cardio") == true }
    /// A stretch or an easy move to warm up with.
    var isDrill: Bool { payload.tags?.contains("mobility") == true }
    /// It's done with a weight, even before you've set one.
    public var isLoaded: Bool {
        payload.defaultMetrics?.contains("load") ?? !["bodyweight", "band"].contains(payload.loadType)
    }
}

extension JSONValue {
    /// Any value as JSON, and back.
    static func of<T: Encodable>(_ value: T) throws -> JSONValue {
        try parse(JSONEncoder().encode(value))
    }

    subscript(key: String) -> JSONValue? {
        if case .object(let fields) = self { return fields[key] }
        return nil
    }

    var string: String? {
        if case .string(let s) = self { return s }
        return nil
    }

    /// Without any part's `id`, so a copy gets its own.
    var withoutIds: JSONValue {
        switch self {
        case .object(let fields): .object(fields.filter { $0.key != "id" }.mapValues(\.withoutIds))
        case .array(let items): .array(items.map(\.withoutIds))
        default: self
        }
    }

    var array: [JSONValue] {
        if case .array(let items) = self { return items }
        return []
    }
}
