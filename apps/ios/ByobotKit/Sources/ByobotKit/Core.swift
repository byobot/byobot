// The phone's store, through the core: every read and write goes through one actor, off the main thread.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotCore
import Foundation

/// What the app keeps beside the store: your order and swaps for each workout, and how far Apple Health was read.
public struct Prefs: Codable, Equatable, Sendable {
    public var workouts: [String: WorkoutChanges] = [:]
    public var health = HealthState()

    public init() {}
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
        return try JSONDecoder().decode(Items<Record<P>>.self, from: run("list", args)).items
    }

    /// Write `kind` `id` as `new`, changing only what differs from `old`.
    private func update<P: Encodable>(_ kind: String, _ id: String, from old: P, to new: P) throws {
        let patch = try JSONValue.of(old).patch(to: JSONValue.of(new))
        guard case .object(let fields) = patch, !fields.isEmpty else { return }
        try run("edit", ["kind": .string(kind), "id": .string(id), "patch": patch])
    }

    // MARK: Reading

    /// What the app shows, as the store holds it now.
    public func book(today: String = LocalDate.today()) throws -> Book {
        let generation = self.generation
        let day = { (offset: Int) in JSONValue.string(LocalDate.adding(days: offset, to: LocalDate.date(today) ?? Date())) }
        let settings: [Setting] = try list("setting")
        let sessions: [PerformedSession] = try list("session")
        var planned: [PlannedSession] = try list("planned_session", ["since": day(-7), "until": day(14)])
        let answered = sessions.first { $0.status == .inProgress }?.plannedSessionId
        if let answered, !planned.contains(where: { $0.id == answered }) {
            planned += try list("planned_session", ["id": .string(answered)])
        }
        var book = Book(
            generation: generation, activities: try list("activity"), locations: try list("location"),
            settings: Dictionary(settings.map { ($0.id, $0.value) }, uniquingKeysWith: { a, _ in a }),
            plannedSessions: planned, sessions: sessions, efforts: try list("effort", ["since": day(-30)]),
            conflicts: try JSONDecoder().decode(Items<Conflict>.self, from: run("conflicts")).items,
            changes: prefs.workouts, health: prefs.health)
        if let active = book.activeSession, let planned = book.plannedSession(active.plannedSessionId) {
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
            return LastTime(sets: last.sets.map { $0.metrics ?? [:] }, locationId: last.locationId,
                            elsewhere: history.elsewhere)
        } catch let refusal as Refusal where refusal.code == "not_found" {
            return LastTime()
        }
    }

    /// Swaps for `activityId`, ranked by the muscles they share and the equipment at `location`.
    public func alternatives(to activityId: String, at location: String?) throws -> [Alternative] {
        var args: [String: JSONValue] = ["activity": .string(activityId)]
        if let location { args["location"] = .string(location) }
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

    // MARK: Sessions and sets

    /// Start a session, from a planned one or on its own, where it was planned or else where you last trained.
    public func start(_ planned: PlannedSession?, name: String? = nil, in book: Book) throws {
        let location = planned?.locationId ?? book.pickedLocationId
        let links = planned.map { p in
            Links(partOf: p.planId.map { Ref(kind: "plan", id: $0) }, answers: Ref(kind: "planned_session", id: p.id))
        }
        let session = SessionPayload(time: now(), origin: origin, status: .inProgress, links: links,
                                     name: planned?.name ?? name, locationId: location)
        try run("log", ["kind": "session", "payload": .of(session)])
        if location != book.pickedLocationId { try setSetting(.currentLocation, location.map(JSONValue.string)) }
    }

    /// Log one effort in the session you're in, or a planned one when `planned` names it.
    public func log(activityId: String, metrics: Metrics, planned: (session: String, effort: String)? = nil,
                    round: Int? = nil, side: Side? = nil, notes: String? = nil, in book: Book) throws {
        let partOf = book.activeSession.map { Ref(kind: "session", id: $0.id) }
        let answers = planned.map { Ref(kind: "planned_session", id: $0.session, part: $0.effort) }
        let links = partOf == nil && answers == nil ? nil : Links(partOf: partOf, answers: answers)
        let effort = EffortPayload(time: now(), origin: origin, status: .completed, links: links, activityId: activityId,
                                   round: round, side: side, metrics: metrics.isEmpty ? nil : metrics,
                                   notes: notes?.isEmpty == true ? nil : notes)
        try run("log", ["kind": "effort", "payload": .of(effort)])
    }

    /// Log a planned set, swap and all.
    public func log(_ slot: Slot, metrics: Metrics, notes: String? = nil, in workout: Workout, book: Book) throws {
        try log(activityId: slot.activityId, metrics: metrics, planned: (workout.session.id, slot.effort.id),
                round: slot.round, side: slot.effort.side, notes: workout.notes(for: slot, notes), in: book)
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

    /// Take back the last change to a set: a set just logged goes away, an edit goes back.
    public func undo(_ effort: PerformedEffort) throws {
        let versions = try JSONDecoder().decode(Versions.self,
                                                from: run("versions", ["kind": "effort", "id": .string(effort.id)]))
        guard let last = versions.record?.current else { return }
        try run("undo", ["event_id": .string(last)])
    }

    /// Keep one version of a record two writers changed at once.
    public func resolve(_ conflict: Conflict, keeping version: Conflict.Version) throws {
        try run("resolve", ["kind": .string(conflict.kind), "id": .string(conflict.recordId),
                            "choice": .string(version.id), "seen": .array(conflict.versions.map { .string($0.id) })])
    }

    // MARK: Where you train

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

    /// A new place to train, where you are from now on.
    public func addLocation(name: String, in book: Book) throws {
        var taken = Set(book.locations.map(\.id))
        let payload = JSONValue.object(["name": .string(name.trimmingCharacters(in: .whitespacesAndNewlines))])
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

    /// The equipment you have where you are, or by default; nil means everything counts.
    public func setEquipment(_ items: Set<String>?, in book: Book) throws {
        guard let here = book.location(book.currentLocationId) else {
            return try setSetting(.equipment, items.map { .array($0.sorted().map(JSONValue.string)) })
        }
        var changed = here.payload
        changed.equipment = items?.sorted()
        try update("location", here.id, from: here.payload, to: changed)
    }

    // MARK: Kept beside the store

    public func setOrder(_ effortIds: [String], for plannedSessionId: String) throws {
        try change(plannedSessionId) { $0.order = effortIds.isEmpty ? nil : effortIds }
    }

    /// Do another activity in place of a planned effort; nil goes back to the plan.
    public func swap(_ effortId: String, to swap: Swap?, for plannedSessionId: String) throws {
        try change(plannedSessionId) { changes in
            var swaps = changes.swaps ?? [:]
            swaps[effortId] = swap
            changes.swaps = swaps.isEmpty ? nil : swaps
        }
    }

    private func change(_ plannedSessionId: String, _ body: (inout WorkoutChanges) -> Void) throws {
        var changes = prefs.workouts[plannedSessionId] ?? WorkoutChanges()
        body(&changes)
        prefs.workouts[plannedSessionId] = changes.order == nil && changes.swaps == nil ? nil : changes
        try savePrefs()
    }

    public func setHealth(_ health: HealthState) throws {
        prefs.health = health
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
    /// already running covers this one.
    public func sync(with server: Server) async throws {
        try await sync { try await server.exchange($0) }
    }

    func sync(through exchange: @Sendable (Data) async throws -> Data) async throws {
        guard !syncing else { return }
        syncing = true
        defer { syncing = false }
        var startedOver = false
        while true {
            try Task.checkCancellation()
            let request = try refusing { try store.syncRequest() }
            let answer = String(decoding: try await exchange(Data(request.utf8)), as: UTF8.self)
            switch try refusing({ try store.syncApply(answer: answer) }) {
            case .synced(let more) where !more: return
            case .synced: continue
            case .reset where startedOver: throw SyncError.resetAgain
            case .reset: startedOver = true
            case .otherStore: throw SyncError.otherStore
            }
        }
    }

    /// Whether this phone holds its server's logbook, from its first sync on.
    public func synced() throws -> Bool {
        try refusing { try store.synced() }
    }

    /// Events your server doesn't have yet, as far as this phone knows.
    public func unsent() throws -> UInt64 {
        try refusing { try store.unsent() }
    }

    /// `example_gym` named two ways, so neither write saw the other. The store must be empty: it takes the first
    /// version the way a phone takes a server's, then both sides rename it.
    public func sampleConflict() async throws {
        let peerDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("byobot-sample-conflict-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: peerDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: peerDir) }
        let peer = try Core(directory: peerDir, origin: origin)
        let gym: [String: JSONValue] = ["kind": "location", "id": "example_gym",
                                         "payload": .object(["name": "Example Gym"])]
        try await peer.run("log", gym)
        try await pull(from: peer)
        let patch = { (name: String) in
            ["kind": "location", "id": "example_gym", "patch": .object(["name": .string(name)])]
        }
        try await run("edit", patch("Example Gym North"))
        try await peer.run("edit", patch("Example Gym South"))
        try await pull(from: peer)
    }

    /// One exchange of whatever `peer` holds now. A phone that has never synced adopts the peer's store.
    private func pull(from peer: Core) async throws {
        let rounds = Rounds()
        try await sync { request in
            if rounds.next() > 3 {
                throw Refusal(code: "invalid", message: "sample conflict sync didn't finish")
            }
            let asking = try JSONValue.parse(request)
            return try await peer.sampleAnswer(adopting: asking["store_id"] == nil)
        }
    }

    /// A sync answer carrying this store's events. `adopting` includes the store key, for a phone's first exchange.
    private func sampleAnswer(adopting: Bool) throws -> Data {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("byobot-sample-\(UUID().uuidString).jsonl")
        defer { try? FileManager.default.removeItem(at: file) }
        try export(to: file)
        let lines = try String(contentsOf: file, encoding: .utf8).split(whereSeparator: \.isNewline).map(String.init)
        guard let headerLine = lines.first else {
            throw Refusal(code: "invalid", message: "sample export was empty")
        }
        let header = try JSONValue.parse(Data(headerLine.utf8))
        guard let storeId = header["store_id"]?.string, let storeKey = header["store_key"]?.string else {
            throw Refusal(code: "invalid", message: "sample export has no store")
        }
        let events = lines.dropFirst().joined(separator: ",")
        let key = adopting ? ",\"store_key\":\"\(storeKey)\"" : ""
        let pulled = lines.count - 1
        let body = "{\"sync\":1,\"status\":\"ok\",\"store_id\":\"\(storeId)\"\(key),\"pulled\":\(pulled),"
            + "\"pushed\":1000000000,\"events\":[\(events)],\"refused\":[]}"
        return Data(body.utf8)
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

/// How many exchanges one pull has made. Sync awaits each one, so the count moves one at a time.
private final class Rounds: @unchecked Sendable {
    private var n = 0
    func next() -> Int {
        n += 1
        return n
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

private struct Versions: Decodable {
    struct Record: Decodable { var current: String? }
    var record: Record?
}

private struct History: Decodable {
    struct Time: Decodable {
        var locationId: String?
        var sets: [Effort]
        enum CodingKeys: String, CodingKey {
            case sets
            case locationId = "location_id"
        }
    }
    struct Effort: Decodable { var metrics: Metrics? }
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
