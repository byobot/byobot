// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// One of the notes two writers gave an exercise at once.
public struct NoteChoice: Decodable, Equatable, Sendable {
    public var notes: String
    public var by: Actor
    public var at: String
}

extension Sequence where Element == Slot {
    /// The planned effort whose note shows for these sets: the one up next, else the last.
    public var noted: PlannedEffort? {
        var last: Slot?
        for slot in self {
            if slot.logged == nil { return slot.effort }
            last = slot
        }
        return last?.effort
    }
}

extension [Block] {
    /// Without the exercises' notes, which aren't part of what a workout changes.
    var withoutNotes: [Block] {
        map { block in
            var block = block
            for i in block.efforts.indices { block.efforts[i].notes = nil }
            return block
        }
    }
}

extension Conflict {
    /// The versions differ only in exercises' notes, which you pick between on the exercise's page.
    var onlyNotesDiffer: Bool {
        guard kind == "planned_session", versions.allSatisfy({ $0.payload != nil }) else { return false }
        return Set(versions.map { $0.payload?.withoutNotes }).count == 1
    }
}

private extension JSONValue {
    /// A planned session without its exercises' notes.
    var withoutNotes: JSONValue {
        mapping("blocks") { $0.mapping("efforts") { $0.dropping("notes") } }
    }

    func mapping(_ key: String, _ change: (JSONValue) -> JSONValue) -> JSONValue {
        guard case .object(var fields) = self, case .array(let items)? = fields[key] else { return self }
        fields[key] = .array(items.map(change))
        return .object(fields)
    }

    func dropping(_ key: String) -> JSONValue {
        guard case .object(var fields) = self else { return self }
        fields[key] = nil
        return .object(fields)
    }
}
