// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// One of the notes two writers gave an exercise at once.
public struct NoteChoice: Decodable, Equatable, Sendable {
    public var notes: String
    public var by: Actor
    public var at: String
}

extension Sequence where Element == Slot {
    /// The planned effort whose note shows for these sets: the one up next, else the last. A set done before a swap has
    /// none, as a note goes with its exercise.
    public var noted: PlannedEffort? {
        var last: Slot?
        for slot in self where !slot.beforeSwap {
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
