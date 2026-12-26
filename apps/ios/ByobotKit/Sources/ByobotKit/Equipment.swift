// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public struct Equipment: Decodable, Equatable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String

    public init(id: String, name: String) {
        self.id = id
        self.name = name
    }
}

/// Equipment found together, such as the leg machines, as the core's vocabulary has it.
public struct EquipmentGroup: Decodable, Equatable, Sendable, Identifiable {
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
        guard !words.isEmpty, !name.localizedCaseInsensitiveContains(words) else { return self }
        let found = items.filter { $0.name.localizedCaseInsensitiveContains(words) }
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

    public func equipmentName(_ id: String) -> String {
        equipment.lazy.flatMap(\.items).first { $0.id == id }?.name ?? id
    }

    /// `groups`, and one more for what your own activities need or your gyms have that isn't in them.
    static func equipment(_ groups: [EquipmentGroup], and activities: [Activity],
                          at gyms: [Location]) -> [EquipmentGroup] {
        let known = Set(groups.flatMap(\.items).map(\.id))
        let named = activities.flatMap { $0.payload.equipment ?? [] } + gyms.flatMap { $0.payload.equipment ?? [] }
        let yours = Set(named).subtracting(known).sorted()
        let items = yours.map { Equipment(id: $0, name: $0.replacingOccurrences(of: "_", with: " ")) }
        return items.isEmpty ? groups : groups + [EquipmentGroup(name: "Yours", items: items)]
    }
}
