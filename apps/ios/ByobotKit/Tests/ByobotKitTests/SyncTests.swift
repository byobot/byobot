import Foundation
import XCTest
@testable import ByobotKit

/// The actor's sync loop against a server that answers from a script, and the HTTPS exchange.
final class SyncTests: XCTestCase {
    var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: dir)
    }

    static let storeId = "0193b2a0-0000-7000-8000-000000000001"
    static let home: [String: JSONValue] = ["kind": "location", "id": "home", "payload": .object(["name": "Home"])]

    static func ok(pushed: Int = 0) -> JSONValue {
        .object(["sync": .number(1), "status": "ok", "store_id": .string(storeId), "pulled": .number(0),
                 "pushed": .number(Double(pushed)), "events": .array([]), "refused": .array([])])
    }

    /// The answer to a phone that has never synced: the server's store, with its key.
    static var first: JSONValue {
        guard case .object(var answer) = ok() else { fatalError() }
        answer["store_key"] = .string(String(repeating: "ab", count: 32))
        return .object(answer)
    }

    /// Answers in order, keeping each request it was sent.
    final class Script: @unchecked Sendable {
        private let lock = NSLock()
        private var answers: [JSONValue]
        private(set) var requests: [JSONValue] = []

        init(_ answers: [JSONValue]) { self.answers = answers }

        func exchange(_ body: Data) throws -> Data {
            try lock.withLock {
                requests.append(try JSONValue.parse(body))
                return try JSONEncoder().encode(answers.removeFirst())
            }
        }
    }

    func testANewPhoneTakesItsServersStoreThenSendsWhatItLogs() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        let synced = try await core.synced()
        XCTAssertFalse(synced)
        let script = Script([Self.first, Self.ok(pushed: 1)])
        try await core.sync { try script.exchange($0) }
        XCTAssertNil(script.requests[0]["store_id"], "it names no store of its own")
        let now = try await core.synced()
        XCTAssertTrue(now)

        try await core.run("log", Self.home)
        let before = await core.generation
        try await core.sync { try script.exchange($0) }
        XCTAssertEqual(script.requests[1]["store_id"], .string(Self.storeId))
        XCTAssertEqual(script.requests[1]["events"]?.array.count, 1)
        XCTAssertEqual(script.requests.count, 2, "nothing more to send")
        let after = await core.generation
        XCTAssertEqual(after, before, "nothing came back")
    }

    func testAResetStartsOverOnce() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        let reset: JSONValue = .object(["sync": .number(1), "status": "reset", "store_id": .string(Self.storeId)])
        let script = Script([Self.first, reset, Self.ok()])
        try await core.sync { try script.exchange($0) }
        try await core.sync { try script.exchange($0) }
        XCTAssertEqual(script.requests.count, 3)

        let again = Script([reset, reset])
        await XCTAssertThrows(SyncError.resetAgain) { try await core.sync { try again.exchange($0) } }
    }

    func testAServerHoldingAnotherStoreLeavesEverythingHereUnsent() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        try await core.sync { try Script([Self.first]).exchange($0) }
        try await core.run("log", Self.home)
        let other: JSONValue = .object(["sync": .number(1), "status": "other_store",
                                        "store_id": "0193b2a0-0000-7000-8000-000000000002"])
        await XCTAssertThrows(SyncError.otherStore) { try await core.sync { try Script([other]).exchange($0) } }
        let unsent = try await core.unsent()
        XCTAssertEqual(unsent, 1)
    }

    func testTheFirstExchangeAfterAFailureSendsNothingUntilTheServerIsKnown() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        try await core.sync { try Script([Self.first]).exchange($0) }
        try await core.run("log", Self.home)
        await XCTAssertThrows(SyncError.signedOut) { try await core.sync { _ in throw SyncError.signedOut } }
        let script = Script([Self.ok(), Self.ok(pushed: 1)])
        try await core.sync { try script.exchange($0) }
        XCTAssertEqual(script.requests.map { $0["events"]?.array.count }, [0, 1])
        let unsent = try await core.unsent()
        XCTAssertEqual(unsent, 0)
    }

    func testAnEraseWaitsForAYes() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        try await core.sync { try Script([Self.first]).exchange($0) }
        try await core.run("log", Self.home)
        guard case .object(var answer) = Self.ok(pushed: 1) else { fatalError() }
        answer["events"] = .array([.object([
            "schema_version": .number(1), "op": "erase", "prev": .array([]), "payload": .object([:]),
            "id": "0193b2a0-0000-7000-8000-000000000101",
            "hlc": "1772400000000-000000", "ts": "2026-03-02T09:00:00Z",
            "device_id": "0193b2a0-0000-7000-8000-000000000009", "actor": .object(["kind": "human", "id": "me"]),
            "record": .object(["kind": "location", "id": "home"]),
        ])])
        let erase = JSONValue.object(answer)
        await XCTAssertThrows(EraseQuestion(records: 1)) { try await core.sync { try Script([erase]).exchange($0) } }
        var places = try await core.book().locations.count
        XCTAssertEqual(places, 1, "still here")
        try await core.sync(erasing: 1) { try Script([erase]).exchange($0) }
        places = try await core.book().locations.count
        XCTAssertEqual(places, 0)
    }

    func testALogbookRemembersItsServerAndWhoYouAreOnIt() async throws {
        let server = try XCTUnwrap(URL(string: "https://example.com"))
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        try await core.settle(on: server)
        try await core.keep(username: "sam", serverName: "Example home")
        let again = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        let kept = await again.prefs
        XCTAssertEqual(kept.server, server)
        XCTAssertEqual(kept.username, "sam")
        XCTAssertEqual(kept.serverName, "Example home")
    }

    func testACancelledSyncStopsBeforeItsNextExchange() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        let script = Script([Self.first])
        let run = Task {
            _ = withUnsafeCurrentTask { $0?.cancel() }
            try await core.sync { try script.exchange($0) }
        }
        do {
            try await run.value
            XCTFail("synced after it was cancelled")
        } catch {
            XCTAssertTrue(error is CancellationError, "\(error)")
        }
        XCTAssertTrue(script.requests.isEmpty)
    }

    func testTheLogbookExportsAsByobotExportWritesIt() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        try await core.run("log", Self.home)
        let file = dir.appendingPathComponent("logbook.jsonl")
        try await core.export(to: file)
        let lines = try String(contentsOf: file, encoding: .utf8).split(separator: "\n")
        let head = try JSONValue.parse(Data(lines[0].utf8))
        XCTAssertEqual(head["byobot_export"], .number(1))
        XCTAssertEqual(head["events"], .number(1))
        XCTAssertNotNil(head["store_key"])
        XCTAssertEqual(lines.count, 2)
        do {
            try await core.export(to: file)
            XCTFail("wrote over an export")
        } catch {}
    }

    func testTheSampleConflictsAreAGymsNamesAndAnExercisesNotes() async throws {
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        try await core.sampleConflict()
        var book = try await core.book()
        XCTAssertEqual(book.conflicts.count, 1, "two notes aren't one for Settings")
        let conflict = try XCTUnwrap(book.conflicts.first)
        XCTAssertEqual(conflict.kind, "location")
        XCTAssertEqual(conflict.recordId, "example_gym")
        let names = Set(conflict.versions.compactMap { $0.payload?["name"]?.string })
        XCTAssertEqual(names, ["Example Gym North", "Example Gym South"])

        let planned = try XCTUnwrap(book.upNext(today: LocalDate.today()))
        XCTAssertNotNil(book.differingNotes(for: "squat", in: planned.id), "to pick from before the start")
        try await core.start(planned, in: book)
        book = try await core.book()
        let notes = try XCTUnwrap(book.differingNotes(for: "squat", in: planned.id))
        XCTAssertEqual(Dictionary(uniqueKeysWithValues: notes.map { ($0.by.id, $0.notes) }),
                       ["me": "Knees out", "example_ai": "Take three seconds on the way down"])
        let workout = book.workout(try XCTUnwrap(book.plannedSession(planned.id)))
        _ = try await core.note("Knees out", on: "squat", in: workout)
        book = try await core.book()
        XCTAssertNil(book.differingNotes(for: "squat", in: planned.id))
        XCTAssertEqual(book.plannedSession(planned.id)?.blocks[0].efforts[0].notes, "Knees out")
    }

    func testTheExchangeIsAnAuthorizedPostToSync() async throws {
        XCTAssertThrowsError(try Server(url: URL(string: "http://example.com")!) { "t" })
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [Stub.self]
        let server = try Server(url: URL(string: "https://example.com/me")!, session: URLSession(configuration: config)) { "t0k" }

        (Stub.status, Stub.body) = (200, #"{"ok":true}"#)
        let answer = try await server.exchange(Data("{}".utf8))
        XCTAssertEqual(String(decoding: answer, as: UTF8.self), "{\"ok\":true}")
        let sent = try XCTUnwrap(Stub.last)
        XCTAssertEqual(sent.httpMethod, "POST")
        XCTAssertEqual(sent.url?.path, "/me/sync")
        XCTAssertEqual(sent.value(forHTTPHeaderField: "Authorization"), "Bearer t0k")

        Stub.status = 401
        await XCTAssertThrows(SyncError.signedOut) { _ = try await server.exchange(Data()) }
        Stub.status = 503
        await XCTAssertThrows(SyncError.server(status: 503)) { _ = try await server.exchange(Data()) }
        Stub.body = #"{"error":"busy","message":"the server is busy; try again"}"#
        await XCTAssertThrows(Refusal(code: "busy", message: "the server is busy; try again")) {
            _ = try await server.exchange(Data())
        }
        Stub.status = 500
        for code in ["store", "internal"] {
            Stub.body = #"{"error":"\#(code)","message":"something went wrong on the server; its log says what"}"#
            await XCTAssertThrows(SyncError.brokenCopy) { _ = try await server.exchange(Data()) }
        }
        XCTAssertTrue(SyncError.brokenCopy.mendsFromPhone)
        XCTAssertFalse(SyncError.server(status: 503).mendsFromPhone)
    }

    func testTheServerSaysWhoYouAreAndGivesLinks() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [Stub.self]
        let server = try Server(url: URL(string: "https://example.com")!, session: URLSession(configuration: config)) { "t0k" }

        (Stub.status, Stub.body) = (200, #"{"account":"alex","admin":true,"server_name":"Example home","whoop":"not_connected","sign_in_key_replaced_at":"2026-01-01T00:00:00.000Z"}"#)
        let account = try await server.account()
        XCTAssertEqual(account, AccountStatus(account: "alex", admin: true, whoop: .notConnected, serverName: "Example home", keyReplacedAt: "2026-01-01T00:00:00.000Z"))
        XCTAssertEqual(Stub.last?.httpMethod, "GET")
        XCTAssertEqual(Stub.last?.url?.path, "/account")

        Stub.body = #"{"id":"a1","link":"https://example.com/invite/c1","expires_at":"2026-01-08T00:00:00.000Z"}"#
        let invite = try await server.invite()
        XCTAssertEqual(invite, NewInvite(id: "a1", link: URL(string: "https://example.com/invite/c1")!))
        XCTAssertEqual(Stub.last?.httpMethod, "POST")
        XCTAssertEqual(Stub.last?.url?.path, "/account/invite")

        Stub.body = """
            {"open":[{"id":"a1","made_at":"2026-01-01T00:00:00.000Z","expires_at":"2026-01-08T00:00:00.000Z","username":null}],
            "joined":[{"username":"sam","joined_at":"2026-01-02T00:00:00.000Z"}]}
            """
        let invites = try await server.invites()
        XCTAssertEqual(invites.open.map(\.id), ["a1"])
        XCTAssertEqual(invites.joined.map(\.username), ["sam"])
        XCTAssertEqual(Stub.last?.url?.path, "/account/invites")
        try await server.cancelInvite("a1")
        XCTAssertEqual(Stub.last?.url?.path, "/account/invites/cancel")

        Stub.body = #"{"asked":true,"address":"sam@example.com","confirmed":false}"#
        let waiting = try await server.sendCode(to: "sam@example.com")
        XCTAssertEqual(waiting, AccountStatus.Email(asked: true, address: "sam@example.com", confirmed: false))
        XCTAssertEqual(Stub.last?.url?.path, "/account/email")
        Stub.body = #"{"asked":true,"address":"sam@example.com","confirmed":true}"#
        let confirmed = try await server.confirmEmail("407218")
        XCTAssertTrue(confirmed.confirmed)
        XCTAssertEqual(Stub.last?.url?.path, "/account/email/confirm")

        Stub.body = #"{"server_name":"Example gym"}"#
        try await server.rename("Example gym")
        XCTAssertEqual(Stub.last?.httpMethod, "POST")
        XCTAssertEqual(Stub.last?.url?.path, "/server/name")

        Stub.body = #"{"link":"https://example.com/whoop/connect/c2","expires_at":"2026-01-01T01:00:00.000Z","connected":false}"#
        let whoop = try await server.connectWhoop()
        XCTAssertEqual(whoop, URL(string: "https://example.com/whoop/connect/c2"))
        XCTAssertEqual(Stub.last?.url?.path, "/api/connect_whoop")
        XCTAssertEqual(Stub.last?.value(forHTTPHeaderField: "Authorization"), "Bearer t0k")

        Stub.body = """
            {"apps":[{"id":"a1b2c3d4","name":"byobot for iPhone","access":"sync","approved_at":"2026-01-01T00:00:00.000Z",
            "used_at":"2026-01-02T00:00:00.000Z","this":true},{"id":"e5f6a7b8","name":"Example coach","access":"write",
            "approved_at":"2026-01-01T00:00:00.000Z","used_at":null,"this":false}]}
            """
        let apps = try await server.apps()
        XCTAssertEqual(apps.map(\.access), [.sync, .write])
        XCTAssertEqual(apps.map(\.this), [true, false])
        XCTAssertNil(apps[1].usedAt)
        XCTAssertEqual(Stub.last?.url?.path, "/account/apps")

        Stub.body = #"{"removed":"e5f6a7b8"}"#
        try await server.remove(app: "e5f6a7b8")
        XCTAssertEqual(Stub.last?.httpMethod, "POST")
        XCTAssertEqual(Stub.last?.url?.path, "/account/apps/remove")

        Stub.body = #"{"disconnected":true,"revoked_at_whoop":false}"#
        let told = try await server.disconnectWhoop()
        XCTAssertFalse(told)
        XCTAssertEqual(Stub.last?.url?.path, "/account/whoop/disconnect")

        Stub.body = #"{"deleted":"alex","whoop":{"disconnected":false}}"#
        try await server.deleteAccount("alex")
        XCTAssertEqual(Stub.last?.httpMethod, "POST")
        XCTAssertEqual(Stub.last?.url?.path, "/account/delete")

        Stub.body = #"{"account":"alex","link":"https://example.com/invite/c3","expires_at":"2026-01-01T01:00:00.000Z"}"#
        let key = try await server.newKey(fresh: true)
        XCTAssertEqual(key, URL(string: "https://example.com/invite/c3"))
        XCTAssertEqual(Stub.last?.url?.path, "/account/key")
        for elsewhere in ["https://example.org/invite/c3", "http://example.com/invite/c3", "https://example.com:8443/invite/c3"] {
            Stub.body = #"{"link":"\#(elsewhere)"}"#
            await XCTAssertThrows(SyncError.linkElsewhere) { _ = try await server.newKey(fresh: false) }
        }

        Stub.body = #"{"started_over":true}"#
        let core = try Core(directory: dir, origin: Origin(app: "byobot_tests"))
        let started = try await core.startOver(on: server)
        XCTAssertNil(started)
        XCTAssertEqual(Stub.last?.httpMethod, "POST")
        XCTAssertEqual(Stub.last?.url?.path, "/account/logbook")
        Stub.body = #"{"started_over":false,"head":{"seq":4,"chain":"c4"}}"#
        let ahead = try await core.startOver(on: server)
        XCTAssertNotNil(ahead)
        let further = try await core.startOver(on: server, leaving: ahead)
        XCTAssertEqual(further, ahead)

        (Stub.status, Stub.body) = (409, #"{"error":"conflict","message":"cancel an invite first"}"#)
        await XCTAssertThrows(Refusal(code: "conflict", message: "cancel an invite first")) {
            _ = try await server.invite()
        }
    }

    final class Stub: URLProtocol {
        static var status = 200
        static var body = #"{"ok":true}"#
        static var last: URLRequest?

        override class func canInit(with request: URLRequest) -> Bool { true }
        override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
        override func stopLoading() {}

        override func startLoading() {
            Self.last = request
            let response = HTTPURLResponse(url: request.url!, statusCode: Self.status, httpVersion: nil, headerFields: nil)!
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: Data(Self.body.utf8))
            client?.urlProtocolDidFinishLoading(self)
        }
    }
}

func XCTAssertThrows<E: Error & Equatable>(_ expected: E, file: StaticString = #filePath, line: UInt = #line,
                                           _ body: () async throws -> Void) async {
    do {
        try await body()
        XCTFail("didn't throw \(expected)", file: file, line: line)
    } catch {
        XCTAssertEqual(error as? E, expected, file: file, line: line)
    }
}
