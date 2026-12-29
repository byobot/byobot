// The phone's store, through the core: every read and write goes through one actor, off the main thread.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotCore
import Foundation

/// What the app keeps beside the store: how far Apple Health was read, and the server it syncs with.
public struct Prefs: Codable, Equatable, Sendable {
    public var health = HealthState()
    /// The planned sessions saved to change before you start them, in no plan.
    public var drafts: Set<String>?
    /// The server this logbook syncs with, from its first sync on. It never goes to another.
    public var server: URL?
    /// What that server is called, if it was given a name.
    public var serverName: String?

    public init() {}
}

/// Your server's answer erases `records` things this phone still holds. Nothing it sent was taken in.
public struct EraseQuestion: Error, Equatable {
    public var records: UInt64
}

public struct HealthState: Codable, Equatable, Sendable {
    public var enabled = false
    /// Where each type's reading stopped.
    public var anchors: [String: Data] = [:]
    /// Each daily total taken in, with the offset its day started at.
    public var days: [String: Int] = [:]
    public var readAt: String?

    public init() {}
}

/// The core said no, with its code, such as `invalid` or `conflict`.
public struct Refusal: LocalizedError, Equatable {
    public var code: String
    public var message: String
    public var errorDescription: String? { message }
}

public actor Core {
    private let store: Store
    private let prefsFile: URL
    private let origin: Origin
    public private(set) var prefs: Prefs
    private var prefsGeneration: UInt64 = 0
    private var syncing = false
    /// The server answered as one holding this store, so it may be sent what's new here.
    private var serverKnown = false
    /// How many records the lists read so far held that this app can't read.
    private var unreadable = 0
    /// The session you're in, as the last book showed it, when its workout isn't saved as shown.
    private var loose: LooseSets?

    /// The store in `directory`, made if there is none. Opening may rebuild it, so call this off the main thread.
    public init(directory: URL, origin: Origin) throws {
        store = try refusing { try Store.open(path: directory.appendingPathComponent("byobot.db").path) }
        prefsFile = directory.appendingPathComponent("prefs.json")
        prefs = (try? JSONDecoder().decode(Prefs.self, from: Data(contentsOf: prefsFile))) ?? Prefs()
        self.origin = origin
    }

    /// `name` in Application Support, readable once the phone has been unlocked after a restart, and left out of
    /// device backups: health data doesn't go to iCloud.
    public static func directory(_ name: String) throws -> URL {
        let fm = FileManager.default
        var dir = try fm.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            .appendingPathComponent(name, isDirectory: true)
        try fm.createDirectory(at: dir, withIntermediateDirectories: true,
                               attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication])
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try dir.setResourceValues(values)
        return dir
    }

    /// Changes with every write: a book read at the same generation shows the same thing.
    public var generation: UInt64 { store.generation() &+ prefsGeneration }

    // MARK: Commands

    @discardableResult
    public func run(_ command: String, _ args: [String: JSONValue] = [:]) throws -> Data {
        let json = String(decoding: try JSONEncoder().encode(JSONValue.object(args)), as: UTF8.self)
        return Data(try refusing { try store.run(command: command, args: json) }.utf8)
    }

    private func list<P>(_ kind: String, _ filters: [String: JSONValue] = [:]) throws -> [Record<P>] {
        let args = filters.merging(["kind": .string(kind), "detail": "payload", "limit": .number(1_000_000)]) { a, _ in a }
        let found = try JSONDecoder().decode(Items<Readable<Record<P>>>.self, from: run("list", args)).items
        let read = found.compactMap(\.value)
        unreadable += found.count - read.count
        return read
    }

    /// Write `kind` `id` as `new`, changing only what differs from `old`. The event that did it, to undo.
    @discardableResult
    private func update<P: Encodable>(_ kind: String, _ id: String, from old: P, to new: P) throws -> String? {
        let patch = try JSONValue.of(old).patch(to: JSONValue.of(new))
        guard case .object(let fields) = patch, !fields.isEmpty else { return nil }
        return try eventId(run("edit", ["kind": .string(kind), "id": .string(id), "patch": patch]))
    }

    // MARK: Reading

    /// What the app shows, as the store holds it now.
    public func book(today: String = LocalDate.today()) throws -> Book {
        let generation = self.generation
        unreadable = 0
        let day = { (offset: Int) in JSONValue.string(LocalDate.adding(days: offset, to: LocalDate.date(today) ?? Date())) }
        let settings: [Setting] = try list("setting")
        var sessions: [PerformedSession] = try list("session")
        let now = try JSONDecoder().decode(PlanNow.self, from: run("plan now", ["from": day(-7), "weeks": .number(4)]))
        let days = now.days.compactMap(\.value)
        unreadable += now.days.count - days.count
        var planned = days.map(\.session)
        let answered = sessions.first { $0.status == .inProgress }?.plannedSessionId
        if let answered, !planned.contains(where: { $0.id == answered }) {
            planned += try list("planned_session", ["id": .string(answered)])
        }
        var efforts: [PerformedEffort] = try list("effort", ["since": day(-30)])
        loose = sessions.first { $0.status == .inProgress }.flatMap { active in
            LooseSets(active, efforts: Book(efforts: efforts).efforts, planned: planned)
        }
        if let loose {
            planned = planned.filter { $0.id != loose.workout.id } + [loose.workout]
            sessions = sessions.map { $0.id == loose.session.now.id ? loose.session.now : $0 }
            let placed = Dictionary(loose.sets.map { ($0.now.id, $0.now) }, uniquingKeysWith: { a, _ in a })
            efforts = efforts.map { placed[$0.id] ?? $0 }
        }
        let conflicts = try JSONDecoder().decode(Items<Conflict>.self, from: run("conflicts")).items
        var book = Book(
            generation: generation, activities: try list("activity"), locations: try list("location"),
            settings: Dictionary(settings.map { ($0.id, $0.value) }, uniquingKeysWith: { a, _ in a }),
            plannedSessions: planned, sessions: sessions, efforts: efforts,
            conflicts: conflicts.filter { $0.differingNotes == nil },
            equipment: try equipment(), health: prefs.health)
        book.differingNotes = Dictionary(conflicts.compactMap { c in c.differingNotes.map { (c.recordId, $0) } },
                                         uniquingKeysWith: { a, _ in a })
        book.plans = try list("plan")
        book.followed = now.followed
        book.planDays = Dictionary(days.map { ($0.session.id, $0.plan) }, uniquingKeysWith: { a, _ in a })
        book.drafts = prefs.drafts ?? []
        book.unreadable = unreadable
        if let active = book.activeSession { book.lifted = try lifted(in: active) }
        if let active = book.activeSession, let planned = book.plannedSession(active.plannedSessionId) {
            let now = try JSONDecoder().decode(WorkoutNow.self, from: run("workout now"))
            book.swappedFrom = now.swappedFrom
            book.inPlan = now.inPlan?.blocks
            book.highestHeartRate = try highestHeartRate(since: LocalDate.adding(days: -365))
            for id in Set(book.workout(planned).slots.map(\.activityId)) {
                book.lastTimes[id] = try lastTime(id, at: book.currentLocationId, before: active.startedAt)
            }
        }
        return book
    }

    /// The sets of the last time you did `activityId` before `until`, at `location` where it has any.
    public func lastTime(_ activityId: String, at location: String?, before until: String) throws -> LastTime {
        var args: [String: JSONValue] = ["activity": .string(activityId), "until": .string(until), "limit": .number(1)]
        if let location { args["location"] = .string(location) }
        do {
            let history = try JSONDecoder().decode(History.self, from: run("effort history", args))
            guard let last = history.times.first else { return LastTime() }
            return LastTime(sets: last.sets.filter { $0.warmup != true }.map { $0.metrics ?? [:] },
                            locationId: last.locationId, elsewhere: history.elsewhere, date: last.date)
        } catch let refusal as Refusal where refusal.code == "not_found" {
            return LastTime()
        }
    }

    /// The weight you moved in a session's working sets, in kilograms, or in all you've ever done.
    public func lifted(in session: PerformedSession? = nil) throws -> Double {
        let only = session.map { " AND session_id = '\($0.id.replacingOccurrences(of: "'", with: "''"))'" } ?? ""
        return try first("SELECT sum(volume_kg) AS value FROM strength_sets WHERE warmup IS NULL" + only) ?? 0
    }

    public func strength(over lookback: Lookback) throws -> StrengthProgress {
        try JSONDecoder().decode(StrengthProgress.self, from: progress("strength", lookback))
    }

    /// One exercise over the lookback, with each workout's best set.
    public func strength(of activityId: String, over lookback: Lookback) throws -> LiftHistory {
        try JSONDecoder().decode(LiftHistory.self, from: progress("strength", lookback, ["activity": .string(activityId)]))
    }

    public func cardio(over lookback: Lookback) throws -> CardioProgress {
        try JSONDecoder().decode(CardioProgress.self, from: progress("cardio", lookback))
    }

    private func progress(_ of: String, _ lookback: Lookback, _ more: [String: JSONValue] = [:]) throws -> Data {
        try run("progress", more.merging(["of": .string(of), "days": .number(Double(lookback.rawValue))]) { a, _ in a })
    }

    /// The highest heart rate of any workout from `day` on, such as WHOOP or Apple Health measured.
    private func highestHeartRate(since day: String) throws -> Double? {
        try first("""
            SELECT max(m.std_value) AS value FROM workout_metrics m JOIN workouts w ON w.id = m.workout_id
            WHERE m.code = 'heart_rate_max' AND w.local_date >= '\(day)'
            """)
    }

    /// The first row's `value`.
    private func first(_ sql: String) throws -> Double? {
        struct Found: Decodable {
            struct Row: Decodable { var value: Double? }
            var rows: [Row]
        }
        return try JSONDecoder().decode(Found.self, from: run("query", ["sql": .string(sql)])).rows.first?.value
    }

    /// The equipment the core's vocabulary names.
    private func equipment() throws -> [EquipmentGroup] {
        struct Vocabulary: Decodable { var equipment: [EquipmentGroup] }
        return try JSONDecoder().decode(Vocabulary.self, from: run("schema", ["name": "vocabulary"])).equipment
    }

    /// Swaps for `activityId`, ranked by the muscles they share and the equipment at `location`.
    public func alternatives(to activityId: String, at location: String?, limit: Int? = nil) throws -> [Alternative] {
        var args: [String: JSONValue] = ["activity": .string(activityId)]
        if let location { args["location"] = .string(location) }
        if let limit { args["limit"] = .number(Double(limit)) }
        return try JSONDecoder().decode(Items<Alternative>.self, from: run("swap list", args)).items
    }

    /// A session's sets, in the order done.
    public func efforts(in session: PerformedSession) throws -> [PerformedEffort] {
        var args: [String: JSONValue] = ["since": .string(String(session.startedAt.prefix(10)))]
        if let end = session.endedAt.flatMap(Timestamp.date) {
            args["until"] = .string(LocalDate.adding(days: 1, to: end))
        }
        let all: [PerformedEffort] = try list("effort", args)
        return Book(efforts: all.filter { $0.sessionId == session.id }).efforts
    }

    /// The workouts you can start, from your plan, every session you finished and the library.
    public func workouts(in book: Book, today: String = LocalDate.today()) throws -> Workouts {
        struct Found: Decodable { var rows: [DoneActivity] }
        let sql = """
            SELECT e.session_id AS session, e.activity_id AS activity, count(*) AS sets, sum(far.std_value) AS meters,
              sum(took.std_value) AS seconds, max(far.unit) AS unit,
              CASE WHEN count(far.std_value) = count(*) AND min(far.std_value) = max(far.std_value) THEN min(far.std_value) END AS each
            FROM efforts e
            LEFT JOIN metrics far ON far.owner_kind = 'effort' AND far.owner_id = e.id AND far.code = 'distance'
            LEFT JOIN metrics took ON took.owner_kind = 'effort' AND took.owner_id = e.id AND took.code = 'duration'
            WHERE e.session_id IS NOT NULL AND e.warmup IS NULL AND e.status IS NOT 'skipped'
            GROUP BY e.session_id, e.activity_id ORDER BY min(e.start_ms), min(e.rowid)
            """
        let found = try JSONDecoder().decode(Found.self, from: run("query", ["sql": .string(sql), "limit": .number(1_000_000)]))
        return Workouts(book, done: found.rows, today: today)
    }

    /// What Today offers with nothing planned.
    public func cards(in book: Book, today: String = LocalDate.today()) throws -> [StartCard] {
        try workouts(in: book, today: today).cards.map { StartCard(workout: $0, session: try session(for: $0, in: book)) }
    }

    /// What a session you finished came to, beside the last times before it.
    public func recap(of session: PerformedSession, library: [Activity]) throws -> Recap {
        let efforts = try self.efforts(in: session)
        let planned: [PlannedSession] = try session.plannedSessionId.map { try list("planned_session", ["id": .string($0)]) } ?? []
        let workout = Book(activities: library, efforts: efforts).workout(planned.first ?? .empty)
        var lastTimes: [String: LastTime] = [:]
        for id in Set(efforts.map(\.activityId)) {
            lastTimes[id] = try lastTime(id, at: session.locationId, before: session.startedAt)
        }
        return workout.recap(efforts, lifted: try lifted(in: session), lastTimes: lastTimes)
    }

    // MARK: Sessions and sets

    /// Save the workout you're in as the book shows it, before a change to it.
    private func saveLoose() throws {
        guard let loose else { return }
        if let saved = loose.saved {
            try update("planned_session", saved.id, from: saved.payload, to: loose.workout.payload)
        } else {
            try run("log", ["kind": "planned_session", "id": .string(loose.workout.id), "payload": .of(loose.workout.payload)])
        }
        for set in loose.sets { try update("effort", set.was.id, from: set.was.payload, to: set.now.payload) }
        try update("session", loose.session.was.id, from: loose.session.was.payload, to: loose.session.now.payload)
        self.loose = nil
    }

    /// Start a planned session where it was planned if that gym is still there, else where you last trained. One in no
    /// plan gets a session of its id, and is saved first if it isn't there.
    public func start(_ planned: PlannedSession, in book: Book) throws {
        let planned = book.plannedSession(planned.id) == nil ? try saveDraft(planned, in: book) : planned
        let isDraft = prefs.drafts?.contains(planned.id) == true
        let location = book.location(planned.locationId)?.id ?? book.pickedLocationId
        let links = Links(partOf: planned.planId.map { Ref(kind: "plan", id: $0) }, answers: Ref(kind: "planned_session", id: planned.id))
        let session = SessionPayload(time: now(), origin: origin, status: .inProgress, links: links,
                                     name: planned.name, locationId: location)
        var args: [String: JSONValue] = ["kind": "session", "payload": try .of(session)]
        if isDraft { args["id"] = .string(planned.id) }
        try run("log", args)
        if isDraft {
            prefs.drafts?.remove(planned.id)
            try savePrefs()
        }
        if location != book.pickedLocationId { try setSetting(.currentLocation, location.map(JSONValue.string)) }
    }

    /// Save a workout in no plan, so it can change before you start it.
    public func saveDraft(_ workout: PlannedSession, in book: Book) throws -> PlannedSession {
        var draft = workout
        draft.id = UUID().uuidString.lowercased()
        draft.payload.time = now()
        draft.payload.origin = origin
        draft.payload.locationId = book.pickedLocationId
        prefs.drafts = (prefs.drafts ?? []).union([draft.id])
        try savePrefs()
        try run("log", ["kind": "planned_session", "id": .string(draft.id), "payload": .of(draft.payload)])
        return draft
    }

    /// Name a draft for what's in it now, if it had the name of what was in it as `was`.
    public func rename(draft was: PlannedSession, in book: Book) throws {
        guard book.drafts.contains(was.id), was.name == book.workoutName(was.payload.work) else { return }
        let found: [PlannedSession] = try list("planned_session", ["id": .string(was.id)])
        guard var now = found.first?.payload else { return }
        let old = now
        now.name = book.workoutName(now.work)
        if now.name != old.name { try update("planned_session", was.id, from: old, to: now) }
    }

    /// Take back the drafts you never started.
    public func dropDrafts() throws {
        guard let drafts = prefs.drafts, !drafts.isEmpty else { return }
        for id in drafts {
            let saved: [PlannedSession] = try list("planned_session", ["id": .string(id)])
            if !saved.isEmpty { try run("remove", ["kind": "planned_session", "id": .string(id)]) }
        }
        prefs.drafts = nil
        try savePrefs()
    }

    /// `activities` as a workout, each as you last did it where you are. It has no id until it's saved.
    public func workout(of activities: [String], name: String? = nil, in book: Book) throws -> PlannedSession {
        let blocks = try activities.compactMap(book.activity).enumerated().map { index, activity in
            Block(activity, last: try setsHere(activity.id, in: book), number: index + 1)
        }
        return PlannedSession(id: "", payload: PlannedSessionPayload(time: now(), name: name ?? book.workoutName(activities),
                                                                     blocks: blocks))
    }

    /// What starting `workout` asks for: your plan's session as it stands, else the blocks it was planned with, else each
    /// exercise as you did it. Weights are your last ones here.
    public func session(for workout: KnownWorkout, in book: Book) throws -> PlannedSession {
        switch workout.kind {
        case .planned(let id):
            if let planned = book.plannedSession(id) { return planned }
        case .starter(let id):
            if let starter = Starter.all.first(where: { $0.id == id }) {
                return PlannedSession(id: "", payload: PlannedSessionPayload(time: now(), name: workout.name,
                                                                             blocks: try weighted(starter.blocks, in: book)))
            }
        case .done(let id):
            if let asked = book.sessions.first(where: { $0.id == id })?.plannedSessionId,
               let planned: PlannedSession = try list("planned_session", ["id": .string(asked)]).first {
                return PlannedSession(id: "", payload: PlannedSessionPayload(time: now(), name: workout.name, metrics: planned.metrics,
                                                                             blocks: try weighted(planned.blocks, in: book),
                                                                             notes: planned.notes))
            }
        }
        return try self.workout(of: workout.activityIds, name: workout.name, in: book)
    }

    /// `blocks` with your last weights here.
    private func weighted(_ blocks: [Block], in book: Book) throws -> [Block] {
        var blocks = blocks
        for b in blocks.indices {
            for e in blocks[b].efforts.indices where blocks[b].efforts[e].warmup != true {
                var metrics = blocks[b].efforts[e].metrics ?? [:]
                metrics["load"] = try setsHere(blocks[b].efforts[e].activityId, in: book).last?["load"]
                blocks[b].efforts[e].metrics = metrics
            }
        }
        return blocks
    }

    /// The working sets of the last time you did `activityId` where you are.
    private func setsHere(_ activityId: String, in book: Book) throws -> [Metrics] {
        let last = try lastTime(activityId, at: book.pickedLocationId, before: Timestamp.now())
        return last.elsewhere ? [] : last.sets
    }

    /// Log a planned set, done from `startedAt` until `endedAt`, else until now: a planned warmup logs as a warmup.
    public func log(_ slot: Slot, metrics: Metrics, notes: String? = nil, startedAt: Date? = nil, endedAt: Date? = nil,
                    in workout: Workout, book: Book) throws {
        try saveLoose()
        let links = Links(partOf: book.activeSession.map { Ref(kind: "session", id: $0.id) },
                          answers: Ref(kind: "planned_session", id: workout.session.id, part: slot.effort.id))
        var time = now()
        if let startedAt {
            let end = min(endedAt ?? Date(), Date())
            time.end = Timestamp.string(end)
            time.start = Timestamp.string(min(startedAt, end))
        }
        let effort = EffortPayload(time: time, origin: origin, status: .completed, links: links, activityId: slot.activityId,
                                   round: slot.round, side: slot.effort.side, warmup: slot.effort.warmup == true ? true : nil,
                                   metrics: metrics.isEmpty ? nil : metrics,
                                   notes: notes?.isEmpty == true ? nil : notes)
        try run("log", ["kind": "effort", "payload": .of(effort)])
    }

    /// Save the rest taken after a set, in whole seconds.
    public func setRest(_ seconds: TimeInterval, after effort: PerformedEffort) throws {
        var new = effort.payload
        var metrics = new.metrics ?? [:]
        metrics["rest"] = .exact(seconds.rounded(), unit: "s")
        new.metrics = metrics
        try update("effort", effort.id, from: effort.payload, to: new)
    }

    /// Say how far a run, a ride or a row went, in `unit`.
    public func setDistance(_ distance: Double, unit: String, of effortId: String) throws {
        let found: [PerformedEffort] = try list("effort", ["id": .string(effortId)])
        guard let effort = found.first else { return }
        var new = effort.payload
        new.metrics = (new.metrics ?? [:]).merging(["distance": .exact(distance, unit: unit)]) { _, b in b }
        try update("effort", effortId, from: effort.payload, to: new)
    }

    /// Take a logged set back out of the logbook; the event that did it, to undo.
    public func remove(_ effort: PerformedEffort) throws -> String? {
        try eventId(run("remove", ["kind": "effort", "id": .string(effort.id)]))
    }

    /// Take back one change by its event.
    public func undo(event id: String) throws {
        try run("undo", ["event_id": .string(id)])
    }

    private func eventId(_ data: Data) throws -> String? {
        try JSONDecoder().decode(Events.self, from: data).events.last?.id
    }

    /// Finish the session you're in, with any note you typed; its id.
    public func finish(notes: String? = nil, in book: Book) throws -> String? {
        guard let session = book.activeSession else { return nil }
        var done = session.payload
        done.time.end = Timestamp.now()
        done.status = .completed
        if let notes, !notes.isEmpty { done.notes = notes }
        try update("session", session.id, from: session.payload, to: done)
        return session.id
    }

    /// Correct a logged set.
    public func edit(_ effort: PerformedEffort, metrics: Metrics, side: Side?, notes: String?,
                     activityId: String? = nil, performedAt: String? = nil) throws {
        var new = effort.payload
        new.metrics = metrics.isEmpty ? nil : metrics
        new.side = side
        new.notes = notes?.isEmpty == true ? nil : notes
        if let activityId, !activityId.isEmpty { new.activityId = activityId }
        if let performedAt {
            new.time.start = performedAt
            if let end = new.time.end.flatMap(Timestamp.micros), let start = Timestamp.micros(performedAt), end < start {
                new.time.end = nil
            }
        }
        try update("effort", effort.id, from: effort.payload, to: new)
    }

    /// Keep one version of a record two writers changed at once.
    public func resolve(_ conflict: Conflict, keeping version: Conflict.Version) throws {
        try run("resolve", ["kind": .string(conflict.kind), "id": .string(conflict.recordId),
                            "choice": .string(version.id), "seen": .array(conflict.versions.map { .string($0.id) })])
    }

    /// Run a `workout` command on `workout`, for its day or in its plan. The event that did it, to undo.
    @discardableResult
    private func change(_ workout: Workout, _ command: String, _ args: [String: JSONValue]) throws -> String? {
        if workout.running { try saveLoose() }
        let which: [String: JSONValue] = workout.place.map { ["plan": .string($0.plan), "workout": .string($0.workout)] }
            ?? ["planned_session": .string(workout.session.id)]
        return try eventId(run("workout " + command, args.merging(which) { a, _ in a }))
    }

    /// Do `activityId` in place of a planned effort; an activity it had before takes back its targets.
    public func swap(_ effortId: String, to activityId: String, reason: String? = nil, in workout: Workout) throws {
        var args: [String: JSONValue] = ["effort": .string(effortId), "to": .string(activityId)]
        if let reason, !reason.isEmpty { args["reason"] = .string(reason) }
        try change(workout, "swap", args)
    }

    /// Move a block, or an exercise within its superset, to `position`, counting from 1.
    public func move(_ id: String, to position: Int, in workout: Workout) throws {
        try change(workout, "move", ["id": .string(id), "to": .number(Double(position))])
    }

    /// Add `activityId` to `workout`: a set in the block `to`, else an exercise with `rounds` sets in a block of its own;
    /// at `at` counting from 1, else at the end.
    public func add(_ activityId: String, to block: String? = nil, at position: Int? = nil, targets: Metrics? = nil,
                    warmup: Bool = false, rounds: Int? = nil, in workout: Workout) throws {
        if workout.running, loose?.workout.blocks.isEmpty == true {
            loose?.begin(with: Block(id: "b1", rounds: rounds, efforts: [
                PlannedEffort(id: "b1_1", activityId: activityId, warmup: warmup ? true : nil, metrics: targets),
            ]))
            return try saveLoose()
        }
        var args: [String: JSONValue] = ["activity": .string(activityId)]
        if let block { args["to"] = .string(block) }
        if let position { args["at"] = .number(Double(position)) }
        if let targets, !targets.isEmpty { args["targets"] = try .of(targets) }
        if warmup { args["warmup"] = .bool(true) }
        if let rounds { args["rounds"] = .number(Double(rounds)) }
        try change(workout, "add", args)
    }

    /// Take an exercise, set or block not done yet out of `workout`. The event that did it, to undo.
    public func remove(_ id: String, in workout: Workout) throws -> String? {
        try change(workout, "remove", ["id": .string(id)])
    }

    /// Change the targets or rounds of a block or a planned effort, or whether it's a warmup. The event that did it, to undo.
    @discardableResult
    public func change(_ part: TargetChange, in workout: Workout) throws -> String? {
        var args: [String: JSONValue] = ["id": .string(part.id)]
        if let rounds = part.rounds { args["rounds"] = .number(Double(rounds)) }
        if let warmup = part.warmup { args["warmup"] = .bool(warmup) }
        if !part.targets.isEmpty {
            args["targets"] = .object(try part.targets.mapValues { try $0.map { try JSONValue.of($0) } ?? .null })
        }
        return try change(workout, "change", args)
    }

    /// Write the note of a planned effort's exercise, here and in its plan; an empty one takes it out. The event that did
    /// it, to undo.
    public func note(_ notes: String, on effortId: String, in workout: Workout) throws -> String? {
        try change(workout, "change", ["id": .string(effortId), "notes": .string(notes)])
    }

    /// Change the plan to do the workout in progress as it now stands, less its weights.
    public func keep() throws {
        try run("workout keep")
    }

    /// What a day of a new plan can have, with ids of their own and no days: the workouts of the plan you follow and those
    /// you did lately, or a few to begin with.
    public func choices(in book: Book, today: String = LocalDate.today()) throws -> [PlanWorkout] {
        var choices = book.following(on: today)?.plan.workouts ?? []
        var names = Set(choices.map { $0.name.lowercased() })
        let planned = !choices.isEmpty
        for known in try workouts(in: book, today: today).cards {
            if case .starter = known.kind, planned { continue }
            guard names.insert(known.name.lowercased()).inserted else { continue }
            choices.append(PlanWorkout(id: known.id, name: known.name, days: [],
                                       blocks: try session(for: known, in: book).blocks.map(\.unweighted)))
        }
        return choices.map { choice in
            var choice = choice.copy(name: choice.name)
            choice.days = []
            return choice
        }
    }

    /// A new plan, followed from `today` when no other is; its id.
    public func addPlan(name: String, today: String = LocalDate.today()) throws -> String {
        let id = UUID().uuidString.lowercased()
        try run("log", ["kind": "plan", "id": .string(id), "payload": .object(["name": .string(name)])])
        let now = try JSONDecoder().decode(PlanNow.self, from: run("plan now", ["weeks": .number(1)]))
        if now.plan == nil, !now.followed.contains(where: { $0.from > today && $0.planId != nil }) {
            try follow(id, from: today)
        }
        return id
    }

    /// Edit a plan. The event that did it, to undo.
    @discardableResult
    public func change(_ plan: Plan, _ edit: @Sendable (inout PlanPayload) -> Void) throws -> String? {
        var new = plan.payload
        edit(&new)
        return try update("plan", plan.id, from: plan.payload, to: new)
    }

    /// A copy of `plan` under a name of its own; its id.
    public func duplicate(_ plan: Plan, name: String) throws -> String {
        var copy = plan.payload
        copy.name = name
        let id = UUID().uuidString.lowercased()
        try run("log", ["kind": "plan", "id": .string(id), "payload": try JSONValue.of(copy).withoutIds])
        return id
    }

    /// Take `plan` out. What was to come after it comes in its place, else nothing. The events that did it, to undo.
    public func remove(_ plan: Plan, in book: Book, today: String = LocalDate.today()) throws -> [String] {
        var events: [String?] = []
        if let last = book.lastFollowed(plan.id), (last.until ?? today) >= today {
            let from = JSONValue.string(max(last.from, today))
            let next = last.until.flatMap { until in book.followed.first { $0.from > until }?.planId }
            events.append(try eventId(next.map { try run("plan follow", ["plan": .string($0), "from": from]) }
                                          ?? run("plan stop", ["from": from])))
        }
        events.append(try eventId(run("remove", ["kind": "plan", "id": .string(plan.id)])))
        return events.compactMap { $0 }
    }

    /// Follow `plan` from a day on, through `until` when it's only for a while.
    public func follow(_ plan: String, from: String, until: String? = nil) throws {
        var args: [String: JSONValue] = ["plan": .string(plan), "from": .string(from)]
        if let until { args["until"] = .string(until) }
        try run("plan follow", args)
    }

    /// Do a planned day on `date` instead, or not at all this week. The event that did it, to undo.
    public func move(day id: String, to date: String) throws -> String? {
        let next = LocalDate.adding(days: 1, to: LocalDate.date(date) ?? Date())
        return try edit(day: id, ["time": .object(["start": .string("\(date)T00:00:00"), "end": .string("\(next)T00:00:00")])])
    }

    public func skip(day id: String) throws -> String? {
        try edit(day: id, ["status": "skipped"])
    }

    /// Put a planned day back as its plan has it. The event that did it, to undo.
    public func restore(day id: String) throws -> String? {
        try eventId(run("remove", ["kind": "planned_session", "id": .string(id)]))
    }

    private func edit(day id: String, _ patch: [String: JSONValue]) throws -> String? {
        try eventId(run("edit", ["kind": "planned_session", "id": .string(id), "patch": .object(patch)]))
    }

    // MARK: Where you train

    /// What to call you. Without one it's your username.
    public func setDisplayName(_ name: String?) throws {
        try setSetting(.displayName, name.map(JSONValue.string))
    }

    private func setSetting(_ id: SettingId, _ value: JSONValue?) throws {
        let ref: [String: JSONValue] = ["kind": "setting", "id": .string(id.rawValue)]
        guard let value else {
            do { try run("remove", ref) } catch let refusal as Refusal where refusal.code == "not_found" {}
            return
        }
        do {
            try run("edit", ref.merging(["patch": .object(["value": value])]) { a, _ in a })
        } catch let refusal as Refusal where refusal.code == "not_found" {
            try run("log", ref.merging(["payload": .object(["value": value])]) { a, _ in a })
        }
    }

    /// Where you're training. During a session it moves the whole session, sets already logged included.
    public func setLocation(_ id: String?, in book: Book) throws {
        if id != book.pickedLocationId { try setSetting(.currentLocation, id.map(JSONValue.string)) }
        guard let session = book.activeSession, session.locationId != id else { return }
        var moved = session.payload
        moved.locationId = id
        try update("session", session.id, from: session.payload, to: moved)
    }

    /// A new place to train with all it has, where you are from now on.
    public func addLocation(name: String, equipment: Set<String>, in book: Book) throws {
        var taken = Set(book.locations.map(\.id))
        let payload = JSONValue.object(["name": .string(name.trimmingCharacters(in: .whitespacesAndNewlines)),
                                        "equipment": Self.names(equipment)])
        for _ in 0..<10 {
            let id = LocationId.make(name, taken: taken)
            do {
                try run("log", ["kind": "location", "id": .string(id), "payload": payload])
                return try setLocation(id, in: book)
            } catch let refusal as Refusal where refusal.code == "conflict" {
                taken.insert(id)
            }
        }
    }

    public func renameLocation(_ id: String, to name: String) throws {
        try run("edit", ["kind": "location", "id": .string(id), "patch": .object(["name": .string(name)])])
    }

    /// Take a place out of your list. What you did there keeps its loads.
    public func removeLocation(_ id: String) throws {
        try run("remove", ["kind": "location", "id": .string(id)])
    }

    /// Say `location` has `items`, or doesn't. The rest of its equipment stays as it is.
    public func setEquipment(_ items: Set<String>, has: Bool, at location: String) throws {
        try run("equipment change", ["location": .string(location), has ? "has" : "lacks": Self.names(items)])
    }

    private static func names(_ items: Set<String>) -> JSONValue {
        .array(items.sorted().map(JSONValue.string))
    }

    // MARK: Kept beside the store

    public func setHealth(_ health: HealthState) throws {
        prefs.health = health
        try savePrefs()
    }

    /// Keep this logbook to `server`.
    public func settle(on server: URL) throws {
        guard prefs.server != server else { return }
        prefs.server = server
        try savePrefs()
    }

    /// Keep what the server is called, to show it before the next sync.
    public func nameServer(_ name: String?) throws {
        guard prefs.serverName != name else { return }
        prefs.serverName = name
        try savePrefs()
    }

    private func savePrefs() throws {
        try JSONEncoder().encode(prefs).write(to: prefsFile, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        prefsGeneration += 1
    }

    // MARK: Apple Health

    /// Take in what Apple Health read, then keep where the reading stopped.
    public func ingest(samples: [Sample], deleted: [Deletion], health: HealthState) throws {
        let encode = { (value: any Encodable) in String(decoding: try JSONEncoder().encode(value), as: UTF8.self) }
        _ = try refusing { try store.ingest(samples: encode(samples), deleted: encode(deleted)) }
        try setHealth(health)
    }

    // MARK: Sync

    /// Exchange with the server until neither side has anything the other lacks, or the task is cancelled. A sync
    /// already running covers this one. It takes in erases of up to `erasing` things this phone holds, and throws an
    /// `EraseQuestion` for more.
    public func sync(with server: Server, erasing: UInt64 = 0) async throws {
        try await sync(erasing: erasing) { try await server.exchange($0) }
    }

    func sync(erasing: UInt64 = 0, through exchange: @Sendable (Data) async throws -> Data) async throws {
        guard !syncing else { return }
        syncing = true
        defer { syncing = false }
        var startedOver = false
        while true {
            try Task.checkCancellation()
            let request = try refusing { try store.syncRequest(sending: serverKnown) }
            serverKnown = false
            let answer = String(decoding: try await exchange(Data(request.utf8)), as: UTF8.self)
            let applied = try refusing { try store.syncApply(answer: answer, erasing: erasing) }
            serverKnown = true
            switch applied {
            case .synced(let more) where !more: return
            case .synced: continue
            case .reset where startedOver: throw SyncError.resetAgain
            case .reset: startedOver = true
            case .otherStore:
                serverKnown = false
                throw SyncError.otherStore
            case .erases(let records): throw EraseQuestion(records: records)
            }
        }
    }

    /// Have the server empty its copy of the logbook, which this phone fills again as it next syncs. A server that has
    /// changes this phone doesn't keeps its copy and says how far it goes. Give that as `leaving` to drop them.
    public func startOver(on server: Server, leaving: JSONValue? = nil) async throws -> JSONValue? {
        let leaving = try leaving.map { String(decoding: try JSONEncoder().encode($0), as: UTF8.self) }
        return try await server.startOver(Data(try refusing { try store.startOver(leaving: leaving) }.utf8))
    }

    /// Whether this phone holds its server's logbook, from its first sync on.
    public func synced() throws -> Bool {
        try refusing { try store.synced() }
    }

    /// Events your server doesn't have yet, as far as this phone knows.
    public func unsent() throws -> UInt64 {
        try refusing { try store.unsent() }
    }

    // MARK: Export

    /// The whole logbook and the store's key in `file`, as `byobot export` writes it.
    public func export(to file: URL) throws {
        let text = try refusing { try store.export() }
        try Data(text.utf8).write(to: file, options: [.withoutOverwriting, .completeFileProtection])
    }

    private func now() -> RecordTime {
        RecordTime(start: Timestamp.now(), zone: Timestamp.zone())
    }
}

private func refusing<T>(_ body: () throws -> T) throws -> T {
    do {
        return try body()
    } catch Failure.Refused(let code, let message) {
        throw Refusal(code: code, message: message)
    }
}

private struct Items<T: Decodable>: Decodable {
    var items: [T]
}

/// An item, or nil where this app can't read it.
struct Readable<T: Decodable>: Decodable {
    var value: T?

    init(from decoder: Decoder) throws {
        value = try? T(from: decoder)
    }
}

private struct WorkoutNow: Decodable {
    struct Plan: Decodable { var blocks: [Efforts] }
    struct Efforts: Decodable { var efforts: [Effort] }
    struct Effort: Decodable {
        var id: String
        var plannedActivityId: String?
        enum CodingKeys: String, CodingKey {
            case id
            case plannedActivityId = "planned_activity_id"
        }
    }
    struct Workout: Decodable { var blocks: [Block] }
    var plannedSession: Plan?
    /// The workout as its plan had it when it started.
    var inPlan: Workout?
    enum CodingKeys: String, CodingKey {
        case plannedSession = "planned_session"
        case inPlan = "in_plan"
    }

    /// Each planned effort swapped since the workout started, to the activity it started with.
    var swappedFrom: [String: String] {
        let efforts = (plannedSession?.blocks ?? []).flatMap(\.efforts)
        return Dictionary(efforts.compactMap { e in e.plannedActivityId.map { (e.id, $0) } },
                          uniquingKeysWith: { a, _ in a })
    }
}

private struct Events: Decodable {
    struct Event: Decodable { var id: String }
    var events: [Event]
}

private struct History: Decodable {
    struct Time: Decodable {
        var date: String?
        var locationId: String?
        var sets: [Effort]
        enum CodingKeys: String, CodingKey {
            case date, sets
            case locationId = "location_id"
        }
    }
    struct Effort: Decodable {
        var metrics: Metrics?
        var warmup: Bool?
    }
    var elsewhere: Bool
    var times: [Time]
}

extension JSONValue {
    /// The JSON merge patch that turns this into `new`.
    func patch(to new: JSONValue) -> JSONValue {
        guard case .object(let old) = self, case .object(let fields) = new else { return new }
        var out: [String: JSONValue] = [:]
        for key in old.keys where fields[key] == nil { out[key] = .null }
        for (key, value) in fields where old[key] != value {
            out[key] = old[key].map { $0.patch(to: value) } ?? value
        }
        return .object(out)
    }
}
