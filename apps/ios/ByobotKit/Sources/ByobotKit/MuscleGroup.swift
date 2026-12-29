// Copyright The byobot Authors. Licensed under Apache-2.0.

/// Muscles you'd look for an exercise under.
public enum MuscleGroup: String, CaseIterable, Sendable {
    case back = "Back", chest = "Chest", shoulders = "Shoulders", biceps = "Biceps", triceps = "Triceps", quads = "Quads",
         hamstrings = "Hamstrings", glutes = "Glutes and hips", calves = "Calves", core = "Core", forearms = "Forearms"

    /// Named as in library/vocabulary.json.
    var muscles: Set<String> {
        switch self {
        case .back: ["lats", "traps"]
        case .chest: ["pecs"]
        case .shoulders: ["front_delts", "side_delts", "rear_delts"]
        case .biceps, .triceps, .quads, .hamstrings, .calves, .forearms: [rawValue.lowercased()]
        case .glutes: ["glutes", "abductors", "adductors", "hip_flexors"]
        case .core: ["abs", "obliques", "erector_spinae"]
        }
    }

    /// What else you'd type to find it.
    private var aliases: [String] {
        switch self {
        case .back: ["lats", "traps"]
        case .chest: ["pecs"]
        case .shoulders: ["delts"]
        case .biceps, .triceps, .forearms: ["arms"]
        case .quads, .hamstrings: ["legs"]
        case .calves: ["calf", "legs"]
        case .glutes: ["hips", "legs", "abductors", "adductors"]
        case .core: ["abs", "obliques"]
        }
    }

    /// `text` begins this group's name or another word for it.
    func isNamed(_ text: String) -> Bool {
        !text.isEmpty && ([rawValue] + aliases).contains { $0.lowercased().hasPrefix(text.lowercased()) }
    }

    /// The first group with a muscle `activity` mainly works, so a squat is under the quads and a deadlift under the
    /// hamstrings.
    init?(_ activity: Activity) {
        let main = activity.targets?.main ?? []
        guard let group = Self.allCases.first(where: { !$0.muscles.isDisjoint(with: main) }) else { return nil }
        self = group
    }
}

/// Activities under one name, to pick from.
public struct ActivityGroup: Equatable, Sendable, Identifiable {
    public var name: String
    public var activities: [Activity]
    public var id: String { name }

    private func isNamed(_ text: String) -> Bool {
        MuscleGroup(rawValue: name)?.isNamed(text) ?? (!text.isEmpty && name.lowercased().hasPrefix(text.lowercased()))
    }

    /// What a search of `groups` for `text` finds: the groups it names, whole, then the activities it names in the rest.
    public static func search(_ groups: [ActivityGroup], for text: String) -> [ActivityGroup] {
        if text.isEmpty { return groups }
        return groups.filter { $0.isNamed(text) } + groups.filter { !$0.isNamed(text) }.compactMap { group in
            let found = group.activities.filter { $0.name.localizedCaseInsensitiveContains(text) }
            return found.isEmpty ? nil : ActivityGroup(name: group.name, activities: found)
        }
    }
}

extension Book {
    /// Every exercise once, by the muscles it works, with the cardio before or after them.
    public func exercises(cardioFirst: Bool) -> [ActivityGroup] {
        let lifts = Dictionary(grouping: activities.filter { !$0.isCardio && !$0.isDrill }, by: MuscleGroup.init)
        let groups = MuscleGroup.allCases.map { group($0.rawValue, lifts[$0] ?? []) } + [group("Other", lifts[nil] ?? [])]
        return (cardioFirst ? [cardio] + groups : groups + [cardio]).filter { !$0.activities.isEmpty }
    }

    public var cardio: ActivityGroup { group("Cardio", activities.filter(\.isCardio)) }

    public var drills: ActivityGroup { group("Drills", activities.filter(\.isDrill)) }

    /// By name, the ones the gym you're at has everything for first.
    private func group(_ name: String, _ activities: [Activity]) -> ActivityGroup {
        let sorted = activities.map { (lacks: missing(for: $0).isEmpty ? 0 : 1, activity: $0) }
            .sorted { ($0.lacks, $0.activity.name) < ($1.lacks, $1.activity.name) }
        return ActivityGroup(name: name, activities: sorted.map(\.activity))
    }
}
