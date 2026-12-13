// What the app shows, read from the core in one go: a value the views read on the main thread while the core
// works elsewhere.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public struct Book: Sendable {
    /// The core's generation when this was read: a book with the same one shows the same thing.
    public var generation: UInt64
    /// Your activities and the library's, by name.
    public var activities: [Activity]
    public var locations: [Location]
    public var settings: [String: JSONValue]
    /// Planned sessions from a week back to two weeks ahead, by day.
    public var plannedSessions: [PlannedSession]
    /// Every session, newest first.
    public var sessions: [PerformedSession]
    /// Sets from the last month, in the order done.
    public var efforts: [PerformedEffort]
    public var conflicts: [Conflict]
    /// Your order and swaps for each planned session.
    public var changes: [String: WorkoutChanges]
    /// The last time you did each activity of the session you're in, before it started.
    public var lastTimes: [String: LastTime]
    public var health: HealthState
    private var byId: [String: Activity]

    public init(generation: UInt64 = 0, activities: [Activity] = [], locations: [Location] = [],
                settings: [String: JSONValue] = [:], plannedSessions: [PlannedSession] = [],
                sessions: [PerformedSession] = [], efforts: [PerformedEffort] = [], conflicts: [Conflict] = [],
                changes: [String: WorkoutChanges] = [:], lastTimes: [String: LastTime] = [:],
                health: HealthState = HealthState()) {
        self.generation = generation
        self.activities = activities
        self.locations = locations
        self.settings = settings
        self.plannedSessions = plannedSessions.sorted {
            (Timestamp.micros($0.time.start) ?? 0, $0.id) < (Timestamp.micros($1.time.start) ?? 0, $1.id)
        }
        self.sessions = sessions
        self.efforts = efforts.sorted { (Timestamp.micros($0.performedAt) ?? 0) < (Timestamp.micros($1.performedAt) ?? 0) }
        self.conflicts = conflicts
        self.changes = changes
        self.lastTimes = lastTimes
        self.health = health
        byId = Dictionary(activities.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
    }

    // MARK: Activities

    public func activity(_ id: String) -> Activity? { byId[id] }

    /// The activity's name, else its id.
    public func name(of id: String) -> String { activity(id)?.name ?? id }

    /// Every load type and piece of kit the activities need, sorted.
    public var allEquipment: [String] { Set(activities.flatMap(\.needs)).sorted() }

    // MARK: Plan

    public func plannedSession(_ id: String?) -> PlannedSession? {
        id.flatMap { id in plannedSessions.first { $0.id == id } }
    }

    /// Planned sessions grouped by day, in date order.
    public var days: [(date: String, sessions: [PlannedSession])] {
        let grouped = Dictionary(grouping: plannedSessions, by: { $0.day })
        return grouped.keys.sorted().map { ($0, grouped[$0] ?? []) }
    }

    public func workout(_ planned: PlannedSession) -> Workout {
        Workout(session: planned, changes: changes[planned.id] ?? WorkoutChanges(), logged: logged(for: planned),
                library: activities)
    }

    /// What has been logged against each planned effort and round.
    public func logged(for planned: PlannedSession) -> [String: [Int: PerformedEffort]] {
        let plannedIds = Set(planned.blocks.flatMap { $0.efforts.map(\.id) })
        var out: [String: [Int: PerformedEffort]] = [:]
        for effort in efforts {
            guard effort.plannedSessionId == planned.id, let pid = effort.plannedEffortId,
                  plannedIds.contains(pid) else { continue }
            out[pid, default: [:]][effort.round ?? 1] = effort
        }
        return out
    }

    /// The first planned session from `today` on that you haven't finished or logged in full.
    public func upNext(today: String) -> PlannedSession? {
        let finished = Set(finishedSessions.compactMap(\.plannedSessionId))
        return plannedSessions.first { $0.day >= today && !finished.contains($0.id) && workout($0).next != nil }
    }

    /// "Done as planned" for a slot, starting from the round before and the last time you did it here.
    public func asPlanned(_ slot: Slot, in workout: Workout) -> Metrics {
        let last = lastTime(slot.activityId)
        return Prefill.asPlanned(slot, previous: workout.previous(slot), lastTime: last.elsewhere ? nil : last.sets.last,
                                 atAnotherGym: plannedElsewhere(workout.session))
    }

    public func lastTime(_ activityId: String) -> LastTime { lastTimes[activityId] ?? LastTime() }

    // MARK: Sessions

    /// The session you're in: the latest one still in progress.
    public var activeSession: PerformedSession? { sessions.first { $0.status == .inProgress } }

    /// Sessions you finished, newest first.
    public var finishedSessions: [PerformedSession] { sessions.filter { $0.endedAt != nil } }

    public func efforts(inSession id: String) -> [PerformedEffort] {
        efforts.filter { $0.sessionId == id }
    }

    /// The session's sets outside the plan.
    public func extras(inSession id: String) -> [PerformedEffort] {
        efforts(inSession: id).filter { $0.plannedEffortId == nil }
    }

    // MARK: Where you train

    public func location(_ id: String?) -> Location? {
        id.flatMap { id in locations.first { $0.id == id } }
    }

    /// The last place you picked, while it is still one of your locations.
    public var pickedLocationId: String? {
        settings[SettingId.currentLocation.rawValue]?.string.flatMap { location($0)?.id }
    }

    /// Where you are: the active session's location, else the last one you picked.
    public var currentLocationId: String? {
        if let session = activeSession { return session.locationId }
        return pickedLocationId
    }

    /// The planned session's loads were set for another location than the one you're at.
    public func plannedElsewhere(_ planned: PlannedSession) -> Bool {
        guard let plannedAt = planned.locationId, let here = currentLocationId else { return false }
        return plannedAt != here
    }

    /// The equipment you have where you are: the location's, else your default; nil means everything counts.
    public var equipment: Set<String>? {
        if let own = location(currentLocationId)?.equipment { return Set(own) }
        guard let items = settings[SettingId.equipment.rawValue] else { return nil }
        return Set(items.array.compactMap(\.string))
    }
}

/// A swap for a planned activity, as `swap list` ranks it.
public struct Alternative: Decodable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var targets: Targets?
    /// Equipment it needs that you said you don't have.
    public var missingEquipment: [String]

    enum CodingKeys: String, CodingKey {
        case id, name, targets
        case missingEquipment = "missing_equipment"
    }
}
