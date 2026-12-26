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
    /// Each planned effort of the workout in progress swapped since it started, to the activity it started with.
    public var swappedFrom: [String: String]
    /// The workout in progress changed since it started: a swap, a move, an exercise added or taken out.
    public var changedSinceStart = false
    /// The notes to pick between that two writers gave an exercise at once, by planned session and planned effort.
    public var differingNotes: [String: [String: [NoteChoice]]] = [:]
    /// The blocks of each session you changed before starting it, as they were planned.
    public var asPlanned: [String: [Block]] = [:]
    /// The highest heart rate of your workouts in the last year, during a workout; nil with none read.
    public var highestHeartRate: Double?
    /// The last time you did each activity of the session you're in, before it started.
    public var lastTimes: [String: LastTime]
    /// The equipment where you are; nil until you pick a gym.
    public var gym: GymEquipment?
    public var health: HealthState
    /// How many records this app couldn't read, such as one holding a number too large for it.
    public var unreadable = 0
    private var byId: [String: Activity]

    public init(generation: UInt64 = 0, activities: [Activity] = [], locations: [Location] = [],
                settings: [String: JSONValue] = [:], plannedSessions: [PlannedSession] = [],
                sessions: [PerformedSession] = [], efforts: [PerformedEffort] = [], conflicts: [Conflict] = [],
                swappedFrom: [String: String] = [:], lastTimes: [String: LastTime] = [:],
                gym: GymEquipment? = nil, health: HealthState = HealthState()) {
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
        self.swappedFrom = swappedFrom
        self.lastTimes = lastTimes
        self.gym = gym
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
        let live = activeSession?.plannedSessionId == planned.id
        let swapped = asPlanned[planned.id].map { Self.swapped($0, to: planned.blocks) } ?? (live ? swappedFrom : [:])
        return Workout(session: planned, running: live, swappedFrom: swapped, logged: logged(for: planned),
                       library: activities)
    }

    private static func swapped(_ before: [Block], to now: [Block]) -> [String: String] {
        let planned = Dictionary(before.flatMap(\.efforts).map { ($0.id, $0.activityId) }, uniquingKeysWith: { a, _ in a })
        var out: [String: String] = [:]
        for effort in now.flatMap(\.efforts) {
            if let activity = planned[effort.id], activity != effort.activityId { out[effort.id] = activity }
        }
        return out
    }

    /// The notes to pick between for a planned effort of a planned session; nil when it has one or none.
    public func differingNotes(for effortId: String, in planned: String) -> [NoteChoice]? {
        differingNotes[planned]?[effortId]
    }

    /// The session isn't what was planned any more, by a change before or after its start. A note is no such change.
    public func changed(_ planned: PlannedSession) -> Bool {
        if let before = asPlanned[planned.id] { return before.withoutNotes != planned.blocks.withoutNotes }
        return activeSession?.plannedSessionId == planned.id && changedSinceStart
    }

    /// You finished its workout, so it's no longer a plan to change.
    public func isDone(_ planned: PlannedSession) -> Bool {
        finishedSessions.contains { $0.plannedSessionId == planned.id }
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

    /// Working sets per muscle from `since` on: one for each muscle a set mainly works and a half for each it helps.
    public func setsPerMuscle(since: Date) -> [String: Double] {
        var out: [String: Double] = [:]
        for effort in efforts where effort.isWorkingSet {
            guard (Timestamp.date(effort.performedAt) ?? .distantPast) >= since,
                  let targets = activity(effort.activityId)?.targets else { continue }
            for muscle in targets.main ?? [] { out[muscle, default: 0] += 1 }
            for muscle in targets.synergists ?? [] { out[muscle, default: 0] += 0.5 }
        }
        return out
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

}

/// The equipment at a gym, as `equipment list` counts it from what you said and the exercises planned or done there.
public struct GymEquipment: Decodable, Equatable, Sendable {
    /// What counts as there; nil means nothing is known, so everything counts.
    public var equipment: [String]?
    public var inferred: [Inferred]
    public var lacks: [String]

    public struct Inferred: Decodable, Equatable, Sendable {
        public var equipment: String
        public var activities: [String]
    }

    public func has(_ item: String) -> Bool { equipment?.contains(item) ?? true }

    /// It counts because an exercise there needs it.
    public func inferred(_ item: String) -> Bool { inferred.contains { $0.equipment == item } }

    /// Every item to show: what the activities need, and what the gym has or lacks.
    public func items(_ book: Book) -> [String] {
        Set(book.allEquipment).union(equipment ?? []).union(lacks).sorted()
    }
}

extension Book {
    /// The other cardio activities, by name, with the equipment each needs that this gym lacks.
    public func cardioSwaps(for activityId: String) -> [Alternative] {
        activities.filter { $0.isCardio && $0.id != activityId }
            .sorted { $0.name < $1.name }
            .map { a in
                Alternative(id: a.id, name: a.name, targets: nil, missingEquipment: a.needs.filter { !(gym?.has($0) ?? true) })
            }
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
