// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public struct Equipment: Decodable, Equatable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String

    public init(id: String, name: String) {
        self.id = id
        self.name = name
    }

    /// Your own, named by its id.
    init(yours id: String) {
        self.init(id: id, name: id.prefix(1).uppercased() + id.dropFirst().replacingOccurrences(of: "_", with: " "))
    }

    /// Its name without the word its group already says.
    public var short: String {
        let word = " machine"
        return name.hasSuffix(word) && !["cable", "smith_machine"].contains(id) ? String(name.dropLast(word.count)) : name
    }

    /// Its name inside a sentence, such as `leg press`, `EZ bar` or `T-bar row`.
    var inline: String {
        name.dropFirst().first?.isLowercase == true ? name.prefix(1).lowercased() + name.dropFirst() : name
    }

    /// One of it, such as `a leg press`, `an EZ bar` or `dumbbells`.
    var one: String {
        if name.hasSuffix("s"), !name.hasSuffix("ss") { return inline }
        return ("AEIOU".contains(name.prefix(1).uppercased()) ? "an " : "a ") + inline
    }
}

/// Equipment found together, such as the leg machines, as the core's vocabulary has it.
public struct EquipmentGroup: Decodable, Equatable, Sendable, Identifiable {
    /// The last group: what your own activities need or your gyms have that the vocabulary doesn't name.
    public static let yours = "Yours"

    public var name: String
    public var items: [Equipment]
    public var id: String { name }

    enum CodingKeys: String, CodingKey {
        case name = "group"
        case items
    }

    public init(name: String, items: [Equipment]) {
        self.name = name
        self.items = items
    }

    /// The group with the items a search for `words` finds, by their name or the group's; nil with none.
    public func matching(_ words: String) -> EquipmentGroup? {
        let words = words.trimmingCharacters(in: .whitespaces)
        if words.isEmpty { return self }
        let slug = Slug.make(words)
        let found = name.localizedCaseInsensitiveContains(words) ? items : items.filter {
            $0.name.localizedCaseInsensitiveContains(words) || !slug.isEmpty && $0.id.contains(slug)
        }
        return found.isEmpty ? nil : EquipmentGroup(name: name, items: found)
    }
}

/// What a new gym starts with, to change from there.
public enum GymStart: String, CaseIterable, Identifiable, Sendable {
    case full, hotel, home

    public var id: String { rawValue }

    public func equipment(of groups: [EquipmentGroup]) -> Set<String> {
        switch self {
        case .full: Set(groups.flatMap(\.items).map(\.id))
        case .hotel: ["bench", "cable", "dumbbell", "elliptical", "exercise_bike", "treadmill"]
        case .home: ["band", "bench", "dumbbell", "pull_up_bar"]
        }
    }
}

extension Book {
    /// The id of everything there is.
    public var everyEquipment: Set<String> { Set(equipment.flatMap(\.items).map(\.id)) }

    /// What `gym` has. One that lists nothing has everything.
    public func equipment(at gym: Location) -> Set<String> {
        gym.payload.equipment.map(Set.init) ?? everyEquipment
    }

    /// What `activity` needs that the gym you're at doesn't have; none with no gym picked.
    public func missing(for activity: Activity) -> [String] {
        guard let gym = location(currentLocationId) else { return [] }
        let load = activity.payload.loadType.map { [$0] } ?? []
        let needs = load.filter(everyEquipment.contains) + (activity.payload.equipment ?? [])
        let here = equipment(at: gym)
        return needs.filter { !here.contains($0) }
    }

    private func named(_ id: String) -> Equipment {
        equipment.lazy.flatMap(\.items).first { $0.id == id } ?? Equipment(yours: id)
    }

    /// `Needs leg press, bench`.
    public func needs(_ missing: [String]) -> String {
        "Needs " + missing.map { named($0).inline }.joined(separator: ", ")
    }

    /// `Add a leg press and a bench to Home Gym?`
    public func addQuestion(_ missing: [String], to gym: Location) -> String {
        "Add \(missing.map { named($0).one }.joined(separator: " and ")) to \(gym.name)?"
    }

    /// The equipment someone typed: what already goes by that name, else a new id; nil when none can be made of it.
    public func equipmentId(_ typed: String) -> String? {
        let slug = Slug.make(typed)
        guard !slug.isEmpty else { return nil }
        let known = equipment.lazy.flatMap(\.items).first { [$0.id, Slug.make($0.name), Slug.make($0.short)].contains(slug) }
        return known?.id ?? slug
    }

    /// The equipment in groups, with `ids` among yours when they're new.
    public func equipment(with ids: Set<String>) -> [EquipmentGroup] {
        Self.equipment(Array(equipment.dropLast()), and: ids.union(equipment.last?.items.map(\.id) ?? []))
    }

    /// `groups`, and yours: what `ids` names that isn't in them.
    static func equipment(_ groups: [EquipmentGroup], and ids: Set<String>) -> [EquipmentGroup] {
        let yours = ids.subtracting(groups.flatMap(\.items).map(\.id)).sorted()
        return groups + [EquipmentGroup(name: EquipmentGroup.yours, items: yours.map(Equipment.init(yours:)))]
    }
}
