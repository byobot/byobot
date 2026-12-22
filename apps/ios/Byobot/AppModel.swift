// The app's state and the things it does. Views read `book` and call these; every write goes through the core,
// one at a time, and the book is read again when the store changed.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import AuthenticationServices
import BackgroundTasks
import ByobotKit
import Foundation
import SwiftUI
import UIKit

@MainActor
final class AppModel: ObservableObject {
    @Published private(set) var book = Book()
    @Published private(set) var ready = false
    /// Sample data in a store of its own, such as for App Review.
    @Published private(set) var demo = false
    @Published var message: String?
    /// The rest between sets, counting down. End it with `endRest`.
    @Published private(set) var rest: Countdown?
    /// What you typed or nudged for each set not done yet, by slot id.
    @Published var drafts: [String: Metrics] = [:]
    /// Counts each set and drill finished, so the page can cheer it.
    @Published private(set) var finishes = 0
    /// Something just taken out, with the change to take back to bring it back.
    @Published var undoable: Undoable?
    /// When the set you do next began: the end of the last rest or set, or when you came to its page if later.
    private var setBegan: Date?
    private var arrived: Date?
    /// An interval block or a hold running on the clock.
    @Published var clock: RunningClock?
    /// The cardio step under way: when it started and how long it has stood paused.
    @Published var cardioClock: CardioClock?
    private var clockPhase: Int?
    /// Clock slots already sent to be logged, so a tick doesn't log one twice.
    private var clockLogged: Set<String> = []
    /// Apple Health has types byobot reads that you haven't been asked about yet.
    @Published var healthNeedsAccess = false
    var healthEnabled: Bool { book.health.enabled }
    /// The server you're signed in to.
    @Published private(set) var server: URL?
    /// This phone holds your server's logbook, so you can log: true from the first sync after signing in.
    @Published private(set) var hasLogbook = false
    @Published private(set) var syncedAt: String?
    @Published private(set) var syncProblem: String?
    /// Your account as your server sees it, read after each sync.
    @Published private(set) var serverAccount: AccountStatus?
    var syncing: Bool { syncRun != nil }

    let health = HealthKitReader()
    private var store: Core?
    private var demoStore: Core?
    private var core: Core? { demoStore ?? store }
    private var writing: Task<Void, Never>?
    private var readingHealth = false
    private var opening: Task<Void, Never>?
    private let signedIn: SignedIn
    @Published private var syncRun: Task<Void, Never>?
    private var syncAgain = false
    private var syncSoon: Task<Void, Never>?
    private let origin = Origin(app: "byobot_ios", version: AppModel.version, device: UIDevice.current.name)

    nonisolated private static let directory = "byobot"
    nonisolated private static let demoDirectory = "byobot-demo"

    static let backgroundSync = "io.github.byobot.sync"

    init() {
        let account = Keychain.account()
        signedIn = SignedIn(account) { try Keychain.save($0) }
        server = account?.server
        opening = Task { await open() }
    }

    static var version: String? { Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String }

    private func open() async {
        #if DEBUG
        await resetForLaunch()
        #endif
        do {
            store = try await Self.open(Self.directory, origin: origin)
            #if DEBUG
            if Launch.requested().contains(.conflict) {
                do { try await store?.sampleConflict() } catch { message = error.localizedDescription }
            }
            #endif
            hasLogbook = try await store?.synced() ?? false
            if Self.demoExists { demoStore = try await Self.open(Self.demoDirectory, origin: origin) }
            demo = demoStore != nil
            #if DEBUG
            if Launch.requested().contains(.sample), !Launch.requested().contains(.conflict) {
                await openDemo()
            }
            #endif
            await refresh()
        } catch {
            message = "Couldn't open byobot's data on this phone: \(error.localizedDescription)"
        }
        ready = true
    }

    #if DEBUG
    /// A UI test or an agent asked for a known screen: drop this phone's account and start from an empty store.
    private func resetForLaunch() async {
        guard !Launch.requested().isEmpty else { return }
        await signedIn.forget()
        server = nil
        syncedAt = nil
        syncProblem = nil
        serverAccount = nil
        hasLogbook = false
        UserDefaults.standard.removeObject(forKey: "serverAddress")
        for name in [Self.directory, Self.demoDirectory] {
            if let dir = Self.url(name) { try? FileManager.default.removeItem(at: dir) }
        }
    }
    #endif

    nonisolated private static func open(_ name: String, origin: Origin) async throws -> Core {
        try await Task.detached { try Core(directory: Core.directory(name), origin: origin) }.value
    }

    nonisolated private static func url(_ name: String) -> URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent(name, isDirectory: true)
    }

    nonisolated private static var demoExists: Bool {
        url(demoDirectory).map { FileManager.default.fileExists(atPath: $0.path) } ?? false
    }

    // MARK: Reading and writing

    /// Read the book again if the store changed since, or the day did.
    func refresh() async {
        guard let core else { return }
        let today = LocalDate.today()
        guard await core.generation != book.generation || today != bookDay else { return }
        do {
            let read = try await core.book(today: today)
            // a read from the store you just left, or one older than a read that landed first, is dropped
            guard core === self.core, read.generation >= book.generation else { return }
            book = read
            bookDay = today
        } catch {
            message = error.localizedDescription
        }
        UIApplication.shared.isIdleTimerDisabled = book.activeSession != nil
    }

    private var bookDay: String?

    /// Run `work` after the writes before it, against the book as they left it; then read the book again.
    @discardableResult
    private func write(_ work: @escaping @Sendable (Core, Book) async throws -> Void) -> Task<Void, Never> {
        let previous = writing
        let task = Task {
            await previous?.value
            guard let core, demo || hasLogbook else { return }
            do {
                try await work(core, book)
            } catch {
                message = error.localizedDescription
            }
            await refresh()
            syncShortly()
        }
        writing = task
        return task
    }

    // MARK: Demo

    /// Sample data to look around with: a plan, a session to start and some history.
    func startDemo() {
        Task { await openDemo() }
    }

    private func openDemo() async {
        do {
            let sample = try await Self.open(Self.demoDirectory, origin: origin)
            try await sample.run("log", ["kind": "batch", "payload": Demo.records(today: LocalDate.today())])
            demoStore = sample
            demo = true
            book = Book()
            await refresh()
        } catch {
            message = error.localizedDescription
        }
    }

    /// Back to your own data, keeping nothing from the demo.
    func leaveDemo() {
        clearWorkout()
        stopClock()
        demoStore = nil
        demo = false
        if let dir = Self.url(Self.demoDirectory) { try? FileManager.default.removeItem(at: dir) }
        book = Book()
        Task { await refresh() }
    }

    // MARK: Apple Health

    /// Take in what Apple Health has new since the last read.
    func readHealth() async {
        guard !demo, hasLogbook, healthEnabled, health.available, !readingHealth else { return }
        readingHealth = true
        defer { readingHealth = false }
        healthNeedsAccess = await health.needsAccess()
        let before = book.health
        do {
            let now = Date()
            let yearAgo = now.addingTimeInterval(-365 * 86_400)
            let changes = try await health.changes(since: yearAgo, anchors: before.anchors)
            // Days still being counted are read again from a month back, so totals an app wrote late still arrive.
            let from = before.readAt.flatMap(Timestamp.date)?.addingTimeInterval(-30 * 86_400) ?? yearAgo
            let totals = try await health.dailyTotals(since: from)
            let days = HealthMapping.days(totals, since: from, sent: before.days, readAt: now)
            let samples = changes.readings.compactMap { HealthMapping.sample($0) } + days.samples
            let deleted = changes.deleted.map { HealthMapping.deletion($0.0, type: $0.1) } + days.deleted
            var read = before
            read.anchors = changes.anchors
            read.days = days.sent
            read.readAt = Timestamp.string(now)
            let after = read
            await write { core, _ in try await core.ingest(samples: samples, deleted: deleted, health: after) }.value
        } catch {
            message = error.localizedDescription
        }
    }

    func enableHealth() async {
        do {
            try await health.requestAccess()
            healthNeedsAccess = false
            await write { core, book in
                var health = book.health
                health.enabled = true
                try await core.setHealth(health)
            }.value
            await readHealth()
        } catch {
            message = error.localizedDescription
        }
    }

    // MARK: Your server

    /// Sign in at the server's page in a browser, then sync: this phone takes your server's logbook.
    func signIn(_ address: String, through browser: (URL) async throws -> URL) async {
        do {
            let signIn = try await SignIn.begin(address)
            let account = try await signIn.finish(try await browser(signIn.page))
            try await signedIn.signIn(account)
            server = account.server
            syncProblem = nil
            await sync()
        } catch let error as ASWebAuthenticationSessionError where error.code == .canceledLogin {
            // you closed the page
        } catch {
            syncProblem = error.localizedDescription
        }
    }

    /// Sign out and remove this phone's copy of the logbook. Your server keeps its own, so anything still unsent
    /// is lost unless you export it first.
    func signOut() async {
        await writing?.value
        syncSoon?.cancel()
        clearWorkout()
        store = nil
        await syncRun?.value
        hasLogbook = false
        book = Book()
        await signedIn.signOut()
        server = nil
        syncedAt = nil
        syncProblem = nil
        serverAccount = nil
        do {
            if let dir = Self.url(Self.directory) { try FileManager.default.removeItem(at: dir) }
            store = try await Self.open(Self.directory, origin: origin)
        } catch {
            message = "Couldn't remove byobot's data from this phone: \(error.localizedDescription)"
        }
        await refresh()
    }

    /// Events your server doesn't have yet.
    func unsent() async -> UInt64 {
        (try? await store?.unsent()) ?? 0
    }

    /// Send your server what's new here and take in what it has; once more after a sync under way. Cancelling the
    /// caller, as iOS does when background time ends, stops it. The demo's store never syncs.
    func sync() async {
        syncAgain = true
        if syncRun == nil {
            syncRun = Task {
                await opening?.value
                while syncAgain, !Task.isCancelled {
                    syncAgain = false
                    await syncOnce()
                }
                syncRun = nil
            }
        }
        guard let run = syncRun else { return }
        await withTaskCancellationHandler { await run.value } onCancel: { run.cancel() }
    }

    private func syncOnce() async {
        guard let store, await signedIn.account != nil else { return }
        do {
            try await withServer { try await store.sync(with: $0) }
            syncedAt = Timestamp.string(Date())
            syncProblem = nil
            await readAccount()
        } catch {
            if !Task.isCancelled { syncProblem = error.localizedDescription }
        }
        hasLogbook = (try? await store.synced()) ?? false
        server = await signedIn.account?.server
        await refresh()
    }

    /// `call` your server, and once more with a fresh access token if the server turned the first one down: a
    /// sign-out if the server says so.
    private func withServer<T: Sendable>(_ call: @Sendable (Server) async throws -> T) async throws -> T {
        guard let account = await signedIn.account else { throw SyncError.signedOut }
        let signedIn = self.signedIn
        let remote = try Server(url: account.server) { try await signedIn.token() }
        do {
            return try await call(remote)
        } catch SyncError.signedOut {
            guard await signedIn.account != nil else { throw SyncError.signedOut }
            await signedIn.expire()
            return try await call(remote)
        }
    }

    /// Read your account as your server sees it again, such as after connecting WHOOP.
    func readAccount() async {
        serverAccount = try? await withServer { try await $0.account() }
    }

    /// As your server's admin, make an account `name` for a person: the link where they set its password.
    func invite(_ name: String) async throws -> URL {
        try await withServer { try await $0.invite(name) }
    }

    /// A link that connects your WHOOP to your account on your server.
    func whoopLink() async -> URL? {
        do {
            return try await withServer { try await $0.connectWhoop() }
        } catch {
            syncProblem = error.localizedDescription
            return nil
        }
    }

    /// While a workout is on screen, take in what your agent changed in it every few seconds, until cancelled. Each
    /// sync runs on its own, so cancelling this never cuts one short.
    func followWorkout() async {
        while !Task.isCancelled {
            try? await Task.sleep(for: .seconds(5))
            guard !Task.isCancelled, server != nil else { continue }
            await Task { await sync() }.value
        }
    }

    /// A sync a moment after a write, so a burst of sets goes in one.
    private func syncShortly() {
        guard server != nil else { return }
        syncSoon?.cancel()
        syncSoon = Task {
            try? await Task.sleep(for: .seconds(3))
            guard !Task.isCancelled else { return }
            await sync()
        }
    }

    /// This phone's logbook in a folder of its own, to share; remove the folder when done. Never the demo's.
    func exportLogbook() async -> URL? {
        guard let store else { return nil }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
            let file = folder.appendingPathComponent("byobot-logbook-\(LocalDate.today()).jsonl")
            try await store.export(to: file)
            return file
        } catch {
            try? FileManager.default.removeItem(at: folder)
            message = error.localizedDescription
            return nil
        }
    }

    /// Ask iOS to wake byobot to sync while it's in the background.
    func scheduleBackgroundSync() {
        guard server != nil else { return }
        let request = BGAppRefreshTaskRequest(identifier: Self.backgroundSync)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 3600)
        try? BGTaskScheduler.shared.submit(request)
    }

    // MARK: Logging

    func start(_ planned: PlannedSession?, name: String? = nil) {
        write { core, book in
            guard book.activeSession == nil else { return }
            try await core.start(planned, name: name, in: book)
        }
    }

    func log(activityId: String, metrics: Metrics, planned: PlannedEffort? = nil, round: Int? = nil, side: Side? = nil,
             notes: String? = nil) {
        write { core, book in
            let answers = planned.flatMap { p in book.activeSession?.plannedSessionId.map { ($0, p.id) } }
            try await core.log(activityId: activityId, metrics: metrics, planned: answers, round: round,
                               side: side ?? planned?.side, warmup: planned?.warmup, notes: notes, in: book)
        }
    }

    func edit(_ effort: PerformedEffort, metrics: Metrics, side: Side?, notes: String?, activityId: String? = nil,
              performedAt: String? = nil) {
        write { core, _ in
            try await core.edit(effort, metrics: metrics, side: side, notes: notes, activityId: activityId,
                                performedAt: performedAt)
        }
    }

    func undo(_ effort: PerformedEffort) {
        write { core, _ in try await core.undo(effort) }
    }

    /// Finish the session you're in; the session as it ended.
    @discardableResult
    /// Changes that can't be kept, as when no session of the same name is coming, still let the workout finish.
    func finish(notes: String? = nil, keepChanges: Bool = false) async -> PerformedSession? {
        endRest()
        let id = Box()
        let unkept = Box()
        await write { core, book in
            if keepChanges {
                do {
                    try await core.keep()
                } catch {
                    unkept.value = error.localizedDescription
                }
            }
            id.value = try await core.finish(notes: notes, in: book)
        }.value
        guard let session = book.sessions.first(where: { $0.id == id.value }) else { return nil }
        clearWorkout()
        if let problem = unkept.value { message = problem }
        return session
    }

    private final class Box: @unchecked Sendable {
        var value: String?
    }

    // MARK: Working through a plan

    /// Log a planned set, timed from when it began to now, then start the rest that follows it: `rest` seconds if
    /// given, where 0 is none, else the slot's own. No rest follows a warm-up or the workout's last set.
    func log(_ slot: Slot, metrics: Metrics, notes: String? = nil, in planned: PlannedSession,
             rest seconds: TimeInterval? = nil) {
        endRest()
        let began = [setBegan, arrived].compactMap { $0 }.max()
        logSlot(slot, metrics: metrics, notes: notes, startedAt: began, in: planned)
        drafts[slot.id] = nil
        finishes += 1
        setBegan = Date()
        let more = book.workout(planned).slots.contains { $0.logged == nil && $0.id != slot.id }
        let seconds = seconds ?? (slot.isWarmUp ? nil : slot.restSeconds)
        if clock == nil, let seconds, seconds > 0, more {
            rest = Countdown(startedAt: Date(), seconds: seconds, after: slot.id)
        }
    }

    /// A slot already logged, as when Log was tapped twice, is left as it is.
    private func logSlot(_ slot: Slot, metrics: Metrics, notes: String? = nil, startedAt: Date? = nil,
                         in planned: PlannedSession) {
        write { core, book in
            guard let planned = book.plannedSession(planned.id) else { return }
            let workout = book.workout(planned)
            guard workout.slots.contains(where: { $0.id == slot.id && $0.logged == nil }) else { return }
            try await core.log(slot, metrics: metrics, notes: notes, startedAt: startedAt, in: workout, book: book)
        }
    }

    /// You came to a set's page: a set done here began no earlier.
    func arrive() {
        arrived = Date()
    }

    /// 30 more seconds on the rest's timer. Only rest actually taken is saved.
    func addRest() {
        rest = rest?.adding(30)
    }

    /// End the rest now, or where it ran out, and save the rest taken on the set it follows.
    func endRest(at now: Date = Date()) {
        guard let rest else { return }
        self.rest = nil
        let taken = rest.taken(at: now)
        setBegan = min(now, rest.endsAt)
        guard let slotId = rest.after else { return }
        write { core, book in
            guard let session = book.activeSession, let planned = book.plannedSession(session.plannedSessionId),
                  let effort = book.workout(planned).slots.first(where: { $0.id == slotId })?.logged else { return }
            try await core.setRest(taken, after: effort)
        }
    }

    /// The rest, drafts and timers of a workout, gone once it ends.
    private func clearWorkout() {
        rest = nil
        drafts = [:]
        undoable = nil
        setBegan = nil
        arrived = nil
        cardioClock = nil
        stopClock()
    }

    /// Add `activityId` to the workout in progress: a set in `block`, else an exercise of `rounds` sets.
    func add(_ activityId: String, to block: String? = nil, at position: Int? = nil, targets: Metrics? = nil,
             warmup: Bool = false, rounds: Int? = nil) {
        write { core, _ in
            try await core.add(activityId, to: block, at: position, targets: targets, warmup: warmup, rounds: rounds)
        }
    }

    /// Take out of the workout in progress what isn't done yet, with Undo.
    func remove(_ id: String, saying message: String) {
        write { [weak self] core, _ in
            let event = try await core.remove(id)
            await self?.offerUndo(message, event)
        }
    }

    /// Fewer or more sets of a block in the workout in progress, with Undo when fewer.
    func setRounds(_ rounds: Int, of block: String, saying message: String? = nil) {
        write { [weak self] core, _ in
            let event = try await core.setRounds(rounds, of: block)
            if let message { await self?.offerUndo(message, event) }
        }
    }

    /// Take a logged set back out, with Undo.
    func removeLogged(_ effort: PerformedEffort, saying message: String) {
        write { [weak self] core, _ in
            let event = try await core.remove(effort)
            await self?.offerUndo(message, event)
        }
    }

    private func offerUndo(_ message: String, _ event: String?) {
        guard let event else { return }
        undoable = Undoable(message: message, eventId: event)
    }

    func undoLast() {
        guard let item = undoable else { return }
        undoable = nil
        write { core, _ in try await core.undo(event: item.eventId) }
    }

    /// Several moves, one after another, as dragging an exercise over others makes.
    func move(_ moves: [(id: String, position: Int)]) {
        write { core, _ in
            for move in moves { try await core.move(move.id, to: move.position) }
        }
    }

    func swap(_ effortId: String, to activityId: String, reason: String? = nil) {
        write { core, _ in try await core.swap(effortId, to: activityId, reason: reason) }
    }

    func setEquipment(_ item: String, has: Bool) {
        guard let here = book.location(book.currentLocationId)?.id else { return }
        write { core, _ in try await core.setEquipment(item, has: has, at: here) }
    }

    func setLocation(_ id: String?) {
        write { core, book in try await core.setLocation(id, in: book) }
    }

    func addLocation(name: String) {
        write { core, book in try await core.addLocation(name: name, in: book) }
    }

    func resolve(_ conflict: Conflict, keeping version: Conflict.Version) {
        write { core, _ in try await core.resolve(conflict, keeping: version) }
    }

    /// Swaps for an activity, ranked by the equipment where you are.
    func alternatives(to activityId: String) async -> [Alternative] {
        let location = book.currentLocationId
        return (try? await core?.alternatives(to: activityId, at: location)) ?? []
    }

    /// A session's sets, read when you open it.
    func efforts(in session: PerformedSession) async -> [PerformedEffort] {
        (try? await core?.efforts(in: session)) ?? []
    }

    // MARK: Clocks

    func startClock(_ slots: [Slot], for planned: PlannedSession) {
        endRest()
        clock = RunningClock(plannedSessionId: planned.id, slotIds: slots.map(\.id), startedAt: Date())
        clockPhase = 0
        clockLogged = []
        Haptics.phase()
    }

    func stopClock() {
        clock = nil
        clockPhase = nil
    }

    /// Move the timers on: buzz when rest ends or a phase changes, and log clock work once it's done.
    func tick(now: Date = Date()) {
        if let rest, rest.isDone(at: now) {
            endRest(at: rest.endsAt)
            Haptics.restOver()
        }
        guard let running = clock, let planned = book.plannedSession(running.plannedSessionId) else { return }
        let workout = book.workout(planned)
        guard let timer = workout.clock(running.slotIds) else { return }
        let elapsed = now.timeIntervalSince(running.startedAt)
        for slot in timer.finishedSlots(elapsed: elapsed) where slot.logged == nil && !clockLogged.contains(slot.id) {
            clockLogged.insert(slot.id)
            logSlot(slot, metrics: book.asPlanned(slot, in: workout), in: planned)
        }
        let phase = timer.position(elapsed: elapsed)?.index
        guard phase != clockPhase else { return }
        clockPhase = phase
        if phase == nil {
            stopClock()
            Haptics.done()
        } else {
            Haptics.phase()
        }
    }

    /// The running clock's phases, from the slots it started with as they stand now.
    func intervalClock(_ running: RunningClock) -> IntervalClock? {
        book.plannedSession(running.plannedSessionId).flatMap { book.workout($0).clock(running.slotIds) }
    }
}

/// Something taken out of a workout, and the change that took it out, to take back.
struct Undoable: Equatable, Identifiable {
    var message: String
    var eventId: String
    var id: String { eventId }
}

enum Haptics {
    static func done() { UINotificationFeedbackGenerator().notificationOccurred(.success) }
    static func restOver() { UIImpactFeedbackGenerator(style: .rigid).impactOccurred(intensity: 1) }
    static func lift() { UIImpactFeedbackGenerator(style: .medium).impactOccurred() }
    static func phase() { UIImpactFeedbackGenerator(style: .heavy).impactOccurred() }
}
