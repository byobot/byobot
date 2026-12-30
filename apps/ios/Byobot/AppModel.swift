// The app's state and the things it does. Views read `book` and call these; every write goes through the core,
// one at a time, and the book is read again when the store changed.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import BackgroundTasks
import ByobotGlance
import ByobotKit
import Foundation
import Observation
import SwiftUI
import UIKit

@MainActor @Observable
final class AppModel {
    /// One for the app and for the Lock Screen's buttons, which can run it with no window open.
    static let shared = AppModel()

    private(set) var book = Book()
    private(set) var ready = false
    /// Sample data in a store of its own, such as for App Review.
    private(set) var demo = false
    var message: String?
    /// The rest between sets, counting down. End it with `endRest`.
    private(set) var rest: Countdown?
    /// The timed warmup drill running down.
    private(set) var drill: Countdown?
    /// What you typed or nudged for each set not done yet, by slot id.
    var drafts: [String: Metrics] = [:]
    /// Counts each set and drill finished, so the page can cheer it.
    private(set) var finishes = 0
    /// Something just taken out, with the change to take back to bring it back.
    var undoable: Undoable?
    /// When the set you do next began: the end of the last rest or set, or when you came to its page if later.
    private var setBegan: Date?
    private var arrived: Date?
    /// An interval block or a hold running on the clock.
    var clock: RunningClock?
    /// The cardio step on the clock.
    private(set) var cardioClock: CardioClock?
    private var clockPhase: Int?
    /// Clock slots already sent to be logged, so a tick doesn't log one twice.
    private var clockLogged: Set<String> = []
    /// Apple Health has types byobot reads that you haven't been asked about yet.
    var healthNeedsAccess = false
    var healthEnabled: Bool { book.health.enabled }
    /// The server you're signed in to.
    private(set) var server: URL?
    /// The username you're signed in as.
    private(set) var username: String?
    /// The name your server was given.
    private(set) var givenServerName: String?
    /// What your server is called in a sentence. Its address is only where you need it, to connect an AI.
    var serverName: String { givenServerName ?? "your server" }
    /// This phone holds your server's logbook, so you can log: true from the first sync after signing in.
    private(set) var hasLogbook = false
    private(set) var syncedAt: String?
    /// Why this phone last couldn't sync.
    private var syncFailure: Error?
    var syncProblem: String? { syncFailure?.localizedDescription }
    /// Restoring your server's copy from this phone's logbook would let it sync again.
    var needsRestore: Bool { (syncFailure as? SyncError)?.mendsFromPhone == true }
    private(set) var restoring = false
    /// How far your server is ahead of this phone, waiting for your yes to drop what this phone doesn't have.
    var serverAhead: JSONValue?
    /// An invite that was opened, for the first screen to take.
    var opened: Invite?
    /// The same, while you're signed in: it waits for your yes to sign out first.
    var openedSignedIn: Invite?
    /// Someone joining from an invite, until they go on to Today.
    var joining: Joining?
    /// Your account as your server sees it, read after each sync.
    private(set) var serverAccount: AccountStatus?
    private var foundAssistant: Assistant?
    /// The AI that reaches your logbook, which never sees the sample.
    var assistant: Assistant? { demo ? nil : foundAssistant }
    var canConnectAssistant: Bool { !demo && server != nil }
    /// A plan being made, on top of the tabs.
    var maker: PlanMaker?
    var tab = AppTab.today
    var syncing: Bool { syncRun != nil }
    /// How much of what this phone holds your server erased, waiting for your yes.
    private(set) var erasing: UInt64?
    /// Ask about it now.
    var asksToErase = false
    /// How much you said yes to, for the next sync.
    private var mayErase: UInt64 = 0

    let health = HealthKitReader()
    let strap = Strap()
    private var heartRates = HeartRateTrace()
    private let lockScreen = LockScreen()
    private var store: Core?
    private var demoStore: Core?
    private var core: Core? { demoStore ?? store }
    private var writing: Task<Void, Never>?
    private var readingHealth = false
    private var opening: Task<Void, Never>?
    private let signedIn: SignedIn
    private var syncRun: Task<Void, Never>?
    private var syncAgain = false
    private var syncSoon: Task<Void, Never>?
    private let origin = Origin(app: "byobot_ios", version: AppModel.version, device: UIDevice.current.name)

    nonisolated private static let directory = "byobot"
    nonisolated private static let demoDirectory = "byobot-demo"

    static let backgroundSync = "io.github.byobot.sync"

    private init() {
        let account = Self.installedAccount()
        signedIn = SignedIn(account) { try Keychain.save($0) }
        server = account?.server
        opening = Task { await open() }
        strap.onBeat = { [weak self] in self?.beat($0) }
    }

    /// The account this phone is signed in with. The Keychain outlives a deleted app, so one from before this install
    /// is forgotten: its logbook went with the app.
    private static func installedAccount() -> Account? {
        guard let dir = url(directory), !FileManager.default.fileExists(atPath: dir.path) else { return Keychain.account() }
        try? Keychain.save(nil)
        return nil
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
            username = await store?.prefs.username
            givenServerName = await store?.prefs.serverName
            if Self.demoExists { demoStore = try await Self.open(Self.demoDirectory, origin: origin) }
            demo = demoStore != nil
            #if DEBUG
            if Launch.requested().contains(.sample), !Launch.requested().contains(.conflict) {
                await openDemo(planned: !Launch.requested().contains(.unplanned))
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
        syncFailure = nil
        serverAccount = nil
        username = nil
        foundAssistant = nil
        givenServerName = nil
        hasLogbook = false
        for key in ["serverAddress", Lookback.key] { UserDefaults.standard.removeObject(forKey: key) }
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
        strap.follow(book.activeSession != nil)
        if let planned = book.activeSession?.plannedSessionId { pickUpCardio(in: planned) }
        showOnLockScreen()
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

    private func openDemo(planned: Bool = true) async {
        do {
            let sample = try await Self.open(Self.demoDirectory, origin: origin)
            try await sample.run("log", ["kind": "batch", "payload": Demo.records(today: LocalDate.today(), planned: planned)])
            #if DEBUG
            if Launch.requested().contains(.started) {
                try await sample.run("log", ["kind": "batch", "payload": Demo.started()])
            }
            #endif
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
            await write { core, book in
                var read = book.health
                read.anchors = changes.anchors
                read.days = days.sent
                read.readAt = Timestamp.string(now)
                try await core.ingest(samples: samples, deleted: deleted, health: read)
            }.value
        } catch {
            message = error.localizedDescription
        }
    }

    /// Read nothing more. What was read stays in your logbook.
    func stopHealth() {
        write { core, book in
            var health = book.health
            health.enabled = false
            try await core.setHealth(health)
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

    static let spentInvite = "That invite was used or it ran out. Ask for a new one."

    /// Open the invite a link holds.
    func open(_ link: URL) {
        guard let invite = Invite(link.absoluteString), joining == nil else { return }
        if server != nil {
            openedSignedIn = invite
        } else {
            if demo { leaveDemo() }
            opened = invite
        }
    }

    /// What an invite is for, from its server. A link to a new sign-in key goes on in the browser.
    func look(at invite: Invite) async -> Joining? {
        do {
            let standing = try await invite.standing()
            if standing.isInvite { return Joining(invite, standing, model: self) }
            await UIApplication.shared.open(invite.link)
        } catch let refusal as Refusal where refusal.code == "not_found" {
            message = Self.spentInvite
        } catch {
            message = error.localizedDescription
        }
        return nil
    }

    /// Sign in with a username and its sign-in key, then sync: this phone takes your server's logbook.
    func signIn(_ address: String, as username: String, key: String, replaced: SignIn.Replaced? = nil) async throws {
        let account = try await SignIn.begin(address).finish(username, key: key, replaced: replaced)
        try await signedIn.signIn(account)
        server = account.server
        UserDefaults.standard.set(account.server.address == Hosted.server ? "" : account.server.address, forKey: "serverAddress")
        syncFailure = nil
        await sync()
    }

    /// Save what to call you. Without a name it's your username.
    func callMe(_ name: String) {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        write { core, _ in try await core.setDisplayName(name.isEmpty ? nil : String(name.prefix(40))) }
    }

    /// Sign out and remove this phone's copy of the logbook. Your server keeps its own, so anything still unsent
    /// is lost unless you export it first.
    func signOut() async {
        await writing?.value
        syncSoon?.cancel()
        clearWorkout()
        store = nil
        syncRun?.cancel()
        await syncRun?.value
        hasLogbook = false
        book = Book()
        await signedIn.signOut()
        server = nil
        syncedAt = nil
        syncFailure = nil
        serverAccount = nil
        username = nil
        foundAssistant = nil
        givenServerName = nil
        forgetErases()
        serverAhead = nil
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
        guard let store, let account = await signedIn.account else { return }
        if let home = await store.prefs.server, home != account.server {
            syncFailure = SyncError.otherServer(home.address)
            await signedIn.signOut()
            server = nil
            return
        }
        let agreed = mayErase
        do {
            try await withServer { try await store.sync(with: $0, erasing: agreed) }
            try await store.settle(on: account.server)
            forgetErases()
            syncedAt = Timestamp.string(Date())
            syncFailure = nil
            await readAccount()
        } catch let question as EraseQuestion {
            asksToErase = asksToErase || erasing != question.records
            erasing = question.records
            if mayErase == agreed { mayErase = 0 }
            syncFailure = nil
        } catch {
            if !Task.isCancelled { syncFailure = error }
        }
        hasLogbook = (try? await store.synced()) ?? false
        server = await signedIn.account?.server
        await refresh()
    }

    private func forgetErases() {
        erasing = nil
        asksToErase = false
        mayErase = 0
    }

    /// Take in the erases your server asked about.
    func eraseHere() {
        guard let erasing else { return }
        mayErase = erasing
        Task { await sync() }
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
        guard let serverAccount else { return }
        username = serverAccount.account
        givenServerName = serverAccount.serverName
        do {
            try await store?.keep(username: username, serverName: givenServerName)
        } catch {
            message = error.localizedDescription
        }
    }

    /// As your server's admin, name it. An empty name takes it away.
    func renameServer(_ name: String) async {
        do {
            try await withServer { try await $0.rename(name) }
            await readAccount()
        } catch {
            message = error.localizedDescription
        }
    }

    /// As your server's admin, make an invite to send someone.
    func invite() async throws -> NewInvite {
        try await withServer { try await $0.invite() }
    }

    func invites() async throws -> Invites {
        try await withServer { try await $0.invites() }
    }

    func cancelInvite(_ id: String) async throws {
        try await withServer { try await $0.cancelInvite(id) }
    }

    /// Have your server send a code to `address`, the account's or a new one.
    func sendCode(to address: String) async throws {
        let email = try await withServer { try await $0.sendCode(to: address) }
        serverAccount?.email = email
    }

    func confirmEmail(_ code: String) async throws {
        let email = try await withServer { try await $0.confirmEmail(code) }
        serverAccount?.email = email
    }

    /// A link that connects your WHOOP to your account on your server.
    func whoopLink() async -> URL? {
        do {
            return try await withServer { try await $0.connectWhoop() }
        } catch {
            syncFailure = error
            return nil
        }
    }

    /// A link to a new sign-in key, which can also sign out every phone and app.
    func newKeyLink(fresh: Bool) async -> URL? {
        do {
            return try await withServer { try await $0.newKey(fresh: fresh) }
        } catch {
            message = error.localizedDescription
            return nil
        }
    }

    /// Once it's surely you, have your server drop its copy of the logbook and take this phone's. When it has changes this
    /// phone doesn't, `serverAhead` asks about them first, to give as `leaving` once they may be dropped.
    func restoreServer(leaving: JSONValue? = nil) {
        guard !restoring else { return }
        restoring = true
        Task {
            defer { restoring = false }
            do {
                try await Owner.present(to: "Replace your server's copy of your logbook")
            } catch {
                message = Owner.problem(error)
                return
            }
            await writing?.value
            guard let store else { return }
            do {
                serverAhead = try await withServer { try await store.startOver(on: $0, leaving: leaving) }
                guard serverAhead == nil else { return }
                forgetErases()
                await sync()
            } catch {
                message = error.localizedDescription
            }
        }
    }

    /// End your server's access to your WHOOP.
    func disconnectWhoop() async {
        do {
            if try await !withServer({ try await $0.disconnectWhoop() }) {
                message = "Your server no longer has access to your WHOOP. WHOOP itself didn't answer, so it may still list byobot."
            }
        } catch {
            message = error.localizedDescription
        }
        await readAccount()
    }

    /// The phones and apps signed in to your account.
    func connectedApps() async throws -> [ConnectedApp] {
        try await withServer { try await $0.apps() }
    }

    /// See which AI reaches your logbook.
    func readAssistant() async {
        guard canConnectAssistant, let apps = try? await connectedApps() else { return }
        foundAssistant = Assistant(of: apps)
    }

    func remove(_ app: ConnectedApp) async throws {
        try await withServer { try await $0.remove(app: app.id) }
    }

    /// Delete your account `name` from your server for good, then this phone's copy.
    func deleteAccount(_ name: String) async throws {
        try await withServer { try await $0.deleteAccount(name) }
        await signOut()
    }

    /// Take in what your agent does every few seconds, as in the workout you're in, until cancelled. Each sync runs on its
    /// own, so cancelling this never cuts one short.
    func followAgent() async {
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

    @discardableResult
    func start(_ planned: PlannedSession) -> Task<Void, Never> {
        write { core, book in
            guard book.activeSession == nil else { return }
            try await core.start(planned, in: book)
        }
    }

    /// Everything you can start.
    func workouts() async -> Workouts? {
        try? await core?.workouts(in: book)
    }

    /// What Today offers with nothing planned.
    func cards() async -> [StartCard]? {
        try? await core?.cards(in: book)
    }

    /// What starting `workout` asks for.
    func session(for workout: KnownWorkout) async -> PlannedSession? {
        try? await core?.session(for: workout, in: book)
    }

    /// `activities` as a workout of your own.
    func workout(of activities: [String]) async -> PlannedSession? {
        try? await core?.workout(of: activities, in: book)
    }

    /// Save a workout in no plan, to change it before you start it. One that's saved stays as it is.
    func saveDraft(_ workout: PlannedSession) async -> PlannedSession? {
        guard workout.id.isEmpty else { return workout }
        guard let draft = try? await core?.saveDraft(workout, in: book) else { return nil }
        await refresh()
        return draft
    }

    /// Take back the workouts you changed but didn't start.
    func dropDrafts() {
        guard !book.drafts.isEmpty else { return }
        write { core, _ in try await core.dropDrafts() }
    }

    func edit(_ effort: PerformedEffort, metrics: Metrics, side: Side?, notes: String?, activityId: String? = nil,
              performedAt: String? = nil) {
        write { core, _ in
            try await core.edit(effort, metrics: metrics, side: side, notes: notes, activityId: activityId,
                                performedAt: performedAt)
        }
    }

    /// Finish the session you're in; the session as it ended. Changes that can't be kept, as when no session of the same
    /// name is coming, still let the workout finish.
    @discardableResult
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

    /// Log a planned set, timed from `began`, else from when it became the next one, to `ended`, then start the rest
    /// that follows it: `rest` seconds if given, where 0 is none, else the slot's own. No rest follows a warmup or the
    /// workout's last set. With a strap on, it takes the average heart rate.
    func log(_ slot: Slot, metrics: Metrics, notes: String? = nil, in planned: PlannedSession,
             rest seconds: TimeInterval? = nil, began: Date? = nil, ended: Date = Date()) {
        endRest(at: ended)
        let began = began ?? [setBegan, arrived].compactMap { $0 }.max()
        var metrics = metrics
        if let began, let average = heartRates.average(from: began, to: ended) {
            metrics["heart_rate"] = .exact(Double(average), unit: "/min")
        }
        logSlot(slot, metrics: metrics, notes: notes, startedAt: began, endedAt: ended, in: planned)
        drafts[slot.draftId] = nil
        finishes += 1
        setBegan = ended
        let more = book.workout(planned).slots.contains { $0.logged == nil && $0.id != slot.id }
        let seconds = seconds ?? (slot.isWarmup ? nil : slot.restSeconds)
        if clock == nil, let seconds, seconds > 0, more {
            rest = Countdown(startedAt: ended, seconds: seconds, after: slot.id)
        }
    }

    /// A slot already logged, as when Log was tapped twice, is left as it is.
    private func logSlot(_ slot: Slot, metrics: Metrics, notes: String? = nil, startedAt: Date? = nil,
                         endedAt: Date? = nil, in planned: PlannedSession) {
        write { core, book in
            guard let planned = book.plannedSession(planned.id) else { return }
            let workout = book.workout(planned)
            guard workout.slots.contains(where: { $0.id == slot.id && $0.logged == nil }) else { return }
            try await core.log(slot, metrics: metrics, notes: notes, startedAt: startedAt, endedAt: endedAt, in: workout,
                               book: book)
        }
    }

    /// You came to a set's page: a set done here began no earlier.
    func arrive() {
        arrived = Date()
    }

    /// 30 more seconds on the rest's timer. Only rest actually taken is saved. A cardio step waiting for it waits too.
    func addRest() {
        guard let now = rest else { return }
        let more = now.adding(30)
        if cardioClock?.startedAt == now.endsAt { cardioClock?.startedAt = more.endsAt }
        rest = more
    }

    /// End the rest now, or where it ran out, and save the rest taken on the set it follows. A cardio step waiting for
    /// it starts.
    func endRest(at now: Date = Date()) {
        guard let rest else { return }
        self.rest = nil
        if cardioClock?.startedAt == rest.endsAt { cardioClock?.startedAt = min(now, rest.endsAt) }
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
        drill = nil
        drafts = [:]
        undoable = nil
        setBegan = nil
        arrived = nil
        cardioClock = nil
        heartRates = HeartRateTrace()
        stopClock()
    }

    /// Change the workout `id` names, one of a plan's or one day's. One you haven't started or named is named for what's
    /// in it when that's `renames`.
    private func change(_ id: String, renames: Bool = false, _ work: @escaping @Sendable (Core, Workout) async throws -> Void) {
        write { core, book in
            guard let workout = book.workout(id) else { return }
            try await work(core, workout)
            if renames { try await core.rename(draft: workout.session, in: book) }
        }
    }

    /// Add `activityId` to `planned`: a set in `block`, else an exercise of `rounds` sets. With no targets it takes the
    /// reps of the last time you did it here.
    func add(_ activityId: String, to block: String? = nil, at position: Int? = nil, targets: Metrics? = nil,
             warmup: Bool = false, rounds: Int? = nil, in planned: String) {
        let location = book.currentLocationId
        change(planned, renames: true) { core, workout in
            var targets = targets
            if targets == nil {
                let last = try await core.lastTime(activityId, at: location, before: Timestamp.now())
                targets = last.sets.last?.filter { $0.key == "reps" }
            }
            try await core.add(activityId, to: block, at: position, targets: targets, warmup: warmup, rounds: rounds,
                               in: workout)
        }
    }

    /// Add `activityId` to the cardio of the page `station` in `planned`, as a part of `kind`.
    func addPart(_ kind: CardioPart.Kind, of activityId: String, to station: String, in planned: String) {
        let location = book.currentLocationId
        change(planned, renames: true) { core, workout in
            guard let plan = workout.cardio.first(where: { $0.station.id == station }) else { return }
            let last = kind == .intervals ? try await core.lastTime(activityId, at: location, before: Timestamp.now()).sets : []
            let part = workout.newPart(kind, of: activityId, in: plan, last: last)
            try await core.add(activityId, at: part.position, targets: part.targets, warmup: part.warmup,
                               rounds: part.rounds, in: workout)
        }
    }

    /// Make a part of the cardio in `planned` its warmup, steady, intervals or its cooldown, `shape` long if it was that
    /// before.
    func turn(_ part: String, into kind: CardioPart.Kind, shape: CardioShape?, in planned: String) {
        let location = book.currentLocationId
        change(planned, renames: true) { core, workout in
            guard let part = workout.cardio.flatMap(\.parts).first(where: { $0.id == part }) else { return }
            let last = kind == .intervals && shape == nil
                ? try await core.lastTime(part.activityId, at: location, before: Timestamp.now()).sets : []
            let edit = workout.turn(part, into: kind, shape: shape, last: last)
            for change in edit.changes { try await core.change(change, in: workout) }
            for move in edit.moves { try await core.move(move.id, to: move.position, in: workout) }
        }
    }

    /// Take blocks, exercises or sets not done yet out of `planned`, with Undo. A block keeps the rounds done before a
    /// swap.
    func remove(_ ids: [String], in planned: String, saying message: String) {
        change(planned) { [weak self] core, workout in
            var events: [String] = []
            for id in ids {
                let done = workout.roundsDone(in: id)
                let event = done > 0 ? try await core.change(TargetChange(id: id, rounds: done), in: workout)
                    : try await core.remove(id, in: workout)
                if let event { events.append(event) }
            }
            await self?.offerUndo(message, events)
        }
    }

    /// Fewer or more sets of a block in `planned`, with Undo when fewer.
    func setRounds(_ rounds: Int, of block: String, in planned: String, saying message: String? = nil) {
        change(planned) { [weak self] core, workout in
            let event = try await core.change(TargetChange(id: block, rounds: rounds), in: workout)
            if let message { await self?.offerUndo(message, [event].compactMap { $0 }) }
        }
    }

    /// Type new numbers into `planned`. What you had nudged for those sets gives way.
    func retarget(_ changes: [TargetChange], in planned: String) {
        for change in changes { drafts = drafts.filter { !$0.key.hasPrefix(change.id + ":") } }
        change(planned) { core, workout in
            for change in changes { try await core.change(change, in: workout) }
        }
    }

    /// Write the note of an exercise in `planned`, with Undo when it's taken out.
    func note(_ notes: String, on effortId: String, in planned: String) {
        change(planned) { [weak self] core, workout in
            let event = try await core.note(notes, on: effortId, in: workout)
            if notes.isEmpty { await self?.offerUndo("Note removed", [event].compactMap { $0 }) }
        }
    }

    /// Several moves, one after another, as dragging an exercise over others makes.
    func move(_ moves: [(id: String, position: Int)], in planned: String) {
        change(planned) { core, workout in
            for move in moves { try await core.move(move.id, to: move.position, in: workout) }
        }
    }

    /// A step on the clock keeps its time when it's swapped, unless it's now on another machine, which waits for you.
    func swap(_ effortIds: [String], to activityId: String, in planned: String) {
        if let step = cardioStep?.step, effortIds.contains(step.slot.effort.id),
           book.activity(activityId)?.payload.equipment != book.activity(step.slot.activityId)?.payload.equipment {
            endRest()
            cardioClock = nil
        }
        change(planned, renames: true) { core, workout in
            let already = workout.session.blocks.flatMap(\.efforts).filter { $0.activityId == activityId }.map(\.id)
            for id in effortIds where !already.contains(id) { try await core.swap(id, to: activityId, in: workout) }
        }
    }

    func makePlan() { maker = PlanMaker(self) }

    /// What a day of a new plan can have.
    func choices() async -> [PlanWorkout] {
        (try? await core?.choices(in: book)) ?? []
    }

    /// Keep a new plan, not followed yet; its id.
    func addPlan(_ plan: PlanPayload) async -> String? {
        let id = Box()
        await write { core, _ in id.value = try await core.addPlan(plan) }.value
        return id.value
    }

    /// Edit a plan, with Undo when there's a `message`.
    @discardableResult
    func change(_ plan: Plan, saying message: String? = nil,
                _ edit: @escaping @Sendable (inout PlanPayload) -> Void) -> Task<Void, Never> {
        write { [weak self] core, book in
            guard let now = book.plan(plan.id) else { return }
            let event = try await core.change(now, edit)
            if let message { await self?.offerUndo(message, [event].compactMap { $0 }) }
        }
    }

    func duplicate(_ plan: Plan, name: String) async -> String? {
        let id = Box()
        await write { core, _ in id.value = try await core.duplicate(plan, name: name) }.value
        return id.value
    }

    /// Stop following a plan and take it out, with Undo.
    func remove(_ plan: Plan, undoable: Bool = true) {
        write { [weak self] core, book in
            let events = try await core.remove(plan, in: book)
            if undoable { await self?.offerUndo("\(plan.payload.name) deleted", events) }
        }
    }

    func follow(_ plan: Plan, from: String, until: String? = nil) {
        write { core, _ in try await core.follow(plan.id, from: from, until: until) }
    }

    /// Do a planned day on another date, with Undo.
    func move(_ day: PlannedSession, to date: String) {
        write { [weak self] core, _ in
            let event = try await core.move(day: day.id, to: date)
            let weekday = LocalDate.date(date)?.formatted(.dateTime.weekday(.wide)) ?? date
            await self?.offerUndo("\(day.name) moved to \(weekday)", [event].compactMap { $0 })
        }
    }

    /// Leave a planned day out this week, with Undo.
    func skip(_ day: PlannedSession) {
        write { [weak self] core, _ in
            let event = try await core.skip(day: day.id)
            await self?.offerUndo("\(day.name) skipped", [event].compactMap { $0 })
        }
    }

    /// Put a planned day back as its plan has it, with Undo.
    func restore(_ day: PlannedSession) {
        write { [weak self] core, _ in
            let event = try await core.restore(day: day.id)
            await self?.offerUndo("\(day.name) back to your plan", [event].compactMap { $0 })
        }
    }

    /// Take a logged set back out, with Undo.
    func removeLogged(_ effort: PerformedEffort, saying message: String) {
        write { [weak self] core, _ in
            let event = try await core.remove(effort)
            await self?.offerUndo(message, [event].compactMap { $0 })
        }
    }

    /// Offer Undo for a few seconds, on whichever page you're on by then.
    private func offerUndo(_ message: String, _ events: [String]) {
        guard !events.isEmpty else { return }
        let item = Undoable(message: message, eventIds: events)
        undoable = item
        Task {
            try? await Task.sleep(for: .seconds(5))
            if undoable?.id == item.id { withAnimation(Motion.change) { undoable = nil } }
        }
    }

    func undoLast() {
        guard let item = undoable else { return }
        undoable = nil
        write { core, _ in
            for event in item.eventIds.reversed() { try await core.undo(event: event) }
        }
    }

    @discardableResult
    func setEquipment(_ items: Set<String>, has: Bool, at gym: String) -> Task<Void, Never> {
        write { core, _ in try await core.setEquipment(items, has: has, at: gym) }
    }

    func setLocation(_ id: String?) {
        write { core, book in try await core.setLocation(id, in: book) }
    }

    func addLocation(name: String, equipment: Set<String>) {
        write { core, book in try await core.addLocation(name: name, equipment: equipment, in: book) }
    }

    func renameLocation(_ id: String, to name: String) {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        write { core, _ in try await core.renameLocation(id, to: name) }
    }

    func removeLocation(_ id: String) {
        write { core, _ in try await core.removeLocation(id) }
    }

    func resolve(_ conflict: Conflict, keeping version: Conflict.Version) {
        write { core, _ in try await core.resolve(conflict, keeping: version) }
    }

    /// Swaps for an activity: for cardio every other kind, else ranked by the equipment where you are.
    func alternatives(to activityId: String) async -> [Alternative] {
        if book.activity(activityId)?.isCardio == true { return book.cardioSwaps(for: activityId) }
        let location = book.currentLocationId
        return (try? await core?.alternatives(to: activityId, at: location, limit: 1000)) ?? []
    }

    func strength(over lookback: Lookback) async -> StrengthProgress? {
        await reading { try await $0.strength(over: lookback) }
    }

    func strength(of activityId: String, over lookback: Lookback) async -> LiftHistory? {
        await reading { try await $0.strength(of: activityId, over: lookback) }
    }

    func cardio(over lookback: Lookback) async -> CardioProgress? {
        await reading { try await $0.cardio(over: lookback) }
    }

    private func reading<T>(_ read: (Core) async throws -> T) async -> T? {
        guard let core else { return nil }
        do {
            return try await read(core)
        } catch {
            message = error.localizedDescription
            return nil
        }
    }

    func setDistance(_ distance: Double, unit: String, of effortId: String) {
        write { core, _ in try await core.setDistance(distance, unit: unit, of: effortId) }
    }

    /// A session's sets, read when you open it.
    func efforts(in session: PerformedSession) async -> [PerformedEffort] {
        (try? await core?.efforts(in: session)) ?? []
    }

    /// What a session you finished came to.
    func recap(of session: PerformedSession) async -> Recap? {
        try? await core?.recap(of: session, library: book.activities)
    }

    /// All the weight you've ever lifted, in kilograms.
    func liftedInAll() async -> Double {
        (try? await core?.lifted()) ?? 0
    }

    /// The cardio under way and its step on the clock.
    var cardioStep: (plan: CardioPlan, step: CardioStep)? {
        guard let clock = cardioClock, let planned = book.plannedSession(book.activeSession?.plannedSessionId),
              let plan = book.workout(planned).cardio(holding: clock.slotId), let step = plan.step(clock.slotId)
        else { return nil }
        return (plan, step)
    }

    /// Start the clock on the next step of `station`.
    func startCardio(_ station: Station) {
        guard let next = station.next else { return }
        endRest()
        cardioClock = CardioClock(slotId: next.id, startedAt: Date())
        Haptics.phase()
    }

    /// Pick the clock up where the workout left it, as after the app closed.
    func pickUpCardio(in planned: String) {
        guard cardioClock == nil, let session = book.activeSession, session.plannedSessionId == planned,
              let start = Timestamp.date(session.startedAt), let planned = book.plannedSession(planned) else { return }
        cardioClock = book.workout(planned).cardioUnderWay(startedAt: start, now: Date())
    }

    func pauseCardio() {
        cardioClock = cardioClock?.pausing(at: Date())
    }

    func resumeCardio() {
        cardioClock = cardioClock?.resuming(at: Date())
    }

    /// End the step on the clock at `end`: log it, start the rest that follows it and put the next one on the clock.
    func endCardioStep(at end: Date = Date()) {
        guard let clock = cardioClock, let (plan, step) = cardioStep,
              let planned = book.plannedSession(book.activeSession?.plannedSessionId) else { return }
        log(step.slot, metrics: step.logged(after: clock.elapsed(at: end)), in: planned, rest: step.rest ?? 0,
            began: clock.startedAt, ended: end)
        cardioClock = plan.clock(after: step, at: end, rest: rest)
        Haptics.done()
    }

    /// End a timed step once its time is up. A step logged from elsewhere gives way to the next, and one taken out of
    /// the workout stops the clock.
    private func tickCardio(now: Date) {
        guard let clock = cardioClock, book.activeSession != nil else { return }
        guard let (plan, step) = cardioStep else { return cardioClock = nil }
        if step.slot.logged != nil {
            cardioClock = plan.clock(after: step, at: now, rest: nil)
        } else if let end = clock.ranOut(step, by: now) {
            endCardioStep(at: end)
        }
    }

    private func beat(_ bpm: Int) {
        if cardioClock?.isPaused != true { heartRates.add(bpm, at: Date()) }
        tick()
    }

    /// The average heart rate of the cardio step on the clock.
    func stepHeartRate(at now: Date) -> Int? {
        cardioClock.flatMap { heartRates.average(from: $0.startedAt, to: now) }
    }

    private func showOnLockScreen() {
        guard let session = book.activeSession, let start = Timestamp.date(session.startedAt),
              let planned = book.plannedSession(session.plannedSessionId) else { return lockScreen.show(nil) }
        lockScreen.show(glance(of: planned), name: planned.name, startedAt: start)
    }

    private func glance(of planned: PlannedSession) -> Glance {
        book.workout(planned).glance(rest: rest, clock: cardioClock, heartRate: strap.bpm)
    }

    /// Do what a Lock Screen button says, after whatever ran out while the phone slept, and show it before the logbook
    /// has it. A button the workout has moved past, pressed twice or late, does nothing.
    func control(_ control: Glance.Control) async {
        await opening?.value
        guard let planned = book.plannedSession(book.activeSession?.plannedSessionId) else { return }
        pickUpCardio(in: planned.id)
        var before: CardioClock?
        repeat {
            before = cardioClock
            tick()
        } while cardioClock != before
        guard glance(of: planned).now.controls.contains(control) else { return showOnLockScreen() }
        switch control.action {
        case .end: endCardioStep()
        case .pause: pauseCardio()
        case .resume: resumeCardio()
        case .addRest: addRest()
        case .skipRest: endRest()
        }
        showOnLockScreen()
        await writing?.value
        showOnLockScreen()
        await lockScreen.settle()
    }

    // MARK: Clocks

    func startDrill(_ slot: Slot, seconds: TimeInterval) {
        arrive()
        drill = Countdown(startedAt: Date(), seconds: seconds, after: slot.id)
        Haptics.lift()
    }

    /// Stop the drill on the clock without logging it.
    func dropDrill() { drill = nil }

    /// Log the warmup drill `slot` as done, with the seconds it ran when it was on the clock.
    func finishDrill(_ slot: Slot, in workout: Workout, at now: Date = Date()) {
        var metrics = drafts[slot.draftId] ?? book.asPlanned(slot, in: workout)
        if let drill, drill.after == slot.id {
            metrics["duration"] = .exact(drill.elapsed(at: now).rounded(), unit: "s")
        }
        drill = nil
        withAnimation(Motion.change) { log(slot, metrics: metrics, in: workout.session, ended: now) }
    }

    private func tickDrill(now: Date) {
        guard let drill, drill.isDone(at: now) else { return }
        guard let planned = book.plannedSession(book.activeSession?.plannedSessionId) else { return self.drill = nil }
        let workout = book.workout(planned)
        guard let slot = workout.slots.first(where: { $0.id == drill.after && $0.logged == nil }) else { return self.drill = nil }
        finishDrill(slot, in: workout, at: drill.endsAt)
        Haptics.restOver()
    }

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

    /// Move the timers on while a workout is under way, whatever screen shows.
    func keepTime() async {
        while !Task.isCancelled, book.activeSession != nil {
            tick()
            try? await Task.sleep(for: .milliseconds(250))
        }
    }

    /// Move the timers on: buzz when rest ends or a phase changes, and log a drill and clock work once done.
    func tick(now: Date = Date()) {
        if let rest, rest.isDone(at: now) {
            endRest(at: rest.endsAt)
            Haptics.restOver()
        }
        tickDrill(now: now)
        tickCardio(now: now)
        strap.tick(now: now)
        showOnLockScreen()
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

/// Something taken out of a workout, and the changes that took it out, to take back.
struct Undoable: Equatable, Identifiable {
    var message: String
    var eventIds: [String]
    var id: String { eventIds.joined(separator: ",") }
}

enum Haptics {
    static func done() { UINotificationFeedbackGenerator().notificationOccurred(.success) }
    static func restOver() { UIImpactFeedbackGenerator(style: .rigid).impactOccurred(intensity: 1) }
    static func lift() { UIImpactFeedbackGenerator(style: .medium).impactOccurred() }
    static func phase() { UIImpactFeedbackGenerator(style: .heavy).impactOccurred() }
}
