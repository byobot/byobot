// Gyms and other places you train. Loads compare within one, because the same plates and machines
// can feel different at another gym.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The sets you did last time, in the order done, and whether their loads were at another gym than today's.
public struct LastTime: Equatable, Sendable {
    public var sets: [Metrics]
    public var locationId: String?
    /// Done somewhere other than where you are now (or somewhere unrecorded), so the load may not carry over.
    public var elsewhere: Bool
    /// The local date it was done.
    public var date: String?

    public init(sets: [Metrics] = [], locationId: String? = nil, elsewhere: Bool = false, date: String? = nil) {
        self.sets = sets
        self.locationId = locationId
        self.elsewhere = elsewhere
        self.date = date
    }
}

/// An activity id from what someone typed: one they already have, else theirs as `x.` and a slug.
public enum ActivityId {
    public static func make(_ text: String, known: [Activity]) -> String {
        let typed = text.trimmingCharacters(in: .whitespaces)
        if let match = known.first(where: { $0.id == typed }) { return match.id }
        let slug = Slug.make(typed, max: 62)
        guard !slug.isEmpty else { return "" }
        if let match = known.first(where: { $0.id == slug || $0.id == "x.\(slug)" || Slug.make($0.payload.name) == slug }) {
            return match.id
        }
        return "x.\(slug)"
    }
}

public enum Slug {
    /// An id from what someone typed: lowercase letters, digits and underscores. `Pull Up` → `pull_up`.
    public static func make(_ text: String, max: Int = 64) -> String {
        let words = text.lowercased().split { !($0.isASCII && ($0.isLetter || $0.isNumber)) }
        return String(words.joined(separator: "_").prefix(max))
    }
}

public enum LocationId {
    /// A slug for a new location's name, unique among `taken`.
    public static func make(_ name: String, taken: Set<String>) -> String {
        var base = Slug.make(name, max: 60)
        if base.isEmpty { base = "gym" }
        var id = base
        var n = 2
        while taken.contains(id) {
            id = "\(base)_\(n)"
            n += 1
        }
        return id
    }
}
