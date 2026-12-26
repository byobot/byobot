// Records two writers changed at once: what each wrote, and the write that ends it.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// A record in conflict, with each of its current versions.
public struct Conflict: Identifiable, Equatable, Sendable {
    public struct Version: Decodable, Equatable, Sendable {
        /// The event that wrote it, which `resolve` keeps.
        public var id: String
        /// Nil when this version removed the record.
        public var payload: JSONValue?
        public var actor: Actor
        public var ts: String

        enum CodingKeys: String, CodingKey { case id, op, payload, actor, ts }

        public init(id: String, payload: JSONValue?, actor: Actor, ts: String) {
            self.id = id
            self.payload = payload
            self.actor = actor
            self.ts = ts
        }

        public init(from decoder: any Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            id = try c.decode(String.self, forKey: .id)
            let put = try c.decode(String.self, forKey: .op) == "put"
            payload = try put ? c.decodeIfPresent(JSONValue.self, forKey: .payload) : nil
            actor = try c.decode(Actor.self, forKey: .actor)
            ts = try c.decode(String.self, forKey: .ts)
        }
    }

    public var kind: String
    public var recordId: String
    public var versions: [Version]
    /// A planned session whose versions differ in exercises' notes alone: the notes to pick between, by planned effort.
    public var differingNotes: [String: [NoteChoice]]?

    public var id: String { "\(kind)/\(recordId)" }

    enum CodingKeys: String, CodingKey {
        case kind, versions
        case recordId = "id"
        case differingNotes = "differing_notes"
    }

    /// The record's name, where a version has one.
    public var name: String? {
        versions.lazy.compactMap { $0.payload?["name"]?.string }.first
    }

    /// The fields the versions don't agree on, by name.
    public var fields: [String] {
        let payloads = versions.map { version -> [String: JSONValue] in
            if case .object(let fields)? = version.payload { return fields }
            return [:]
        }
        let names = Set(payloads.flatMap(\.keys))
        return names.filter { name in Set(payloads.map { $0[name] }).count > 1 }.sorted()
    }
}

extension Conflict: Decodable {}
