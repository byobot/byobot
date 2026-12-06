import Foundation
import XCTest
@testable import ByobotKit

/// Signing in against a server that answers as `byobot host` does.
final class SignInTests: XCTestCase {
    var session: URLSession!

    override func setUp() {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [Host.self]
        session = URLSession(configuration: config)
        Host.reset()
    }

    func testAnAddressIsAnHTTPSServer() throws {
        XCTAssertEqual(try SignIn.serverURL(" Example.com/ "), URL(string: "https://example.com"))
        XCTAssertEqual(try SignIn.serverURL("https://example.com:8443"), URL(string: "https://example.com:8443"))
        XCTAssertThrowsError(try SignIn.serverURL("http://example.com")) { XCTAssertEqual($0 as? SyncError, .notHTTPS) }
    }

    func testSigningInTradesTheCodeForTokens() async throws {
        let signIn = try await SignIn.begin("example.com", session: session)
        let page = try XCTUnwrap(URLComponents(url: signIn.page, resolvingAgainstBaseURL: false))
        let query = Dictionary(uniqueKeysWithValues: (page.queryItems ?? []).map { ($0.name, $0.value ?? "") })
        XCTAssertEqual(page.path, "/oauth/authorize")
        XCTAssertEqual(query["client_id"], "app1")
        XCTAssertEqual(query["redirect_uri"], "io.github.byobot:/signin")
        XCTAssertEqual(query["scope"], "sync")
        XCTAssertEqual(query["code_challenge_method"], "S256")
        XCTAssertEqual(Host.registered?["token_endpoint_auth_method"], .string("none"))

        let back = URL(string: "io.github.byobot:/signin?code=c1&state=\(query["state"]!)&iss=https%3A%2F%2Fexample.com")!
        let account = try await signIn.finish(back)
        XCTAssertEqual(account.server, URL(string: "https://example.com"))
        XCTAssertEqual(account.accessToken, "a2")
        XCTAssertEqual(account.revocationEndpoint, URL(string: "https://example.com/oauth/revoke"))
        let traded = try XCTUnwrap(Host.forms.last)
        XCTAssertEqual(traded["code"], "c1")
        XCTAssertEqual(traded["client_id"], "app1")
        XCTAssertEqual(SignIn.challenge(traded["code_verifier"] ?? ""), query["code_challenge"])
    }

    func testACallbackFromElsewhereOrARefusalSignsNobodyIn() async throws {
        let signIn = try await SignIn.begin("example.com", session: session)
        let state = signIn.state
        await XCTAssertThrows(SignInError.lost) {
            _ = try await signIn.finish(URL(string: "io.github.byobot:/signin?code=c1&state=other&iss=https%3A%2F%2Fexample.com")!)
        }
        await XCTAssertThrows(SignInError.lost) {
            _ = try await signIn.finish(URL(string: "io.github.byobot:/signin?code=c1&state=\(state)&iss=https%3A%2F%2Fevil.example")!)
        }
        await XCTAssertThrows(SignInError.refused("You said no.")) {
            _ = try await signIn.finish(URL(string: "io.github.byobot:/signin?error=access_denied&error_description=You%20said%20no.&state=\(state)&iss=https%3A%2F%2Fexample.com")!)
        }
        XCTAssertTrue(Host.forms.isEmpty)
    }

    func testAnotherKindOfServerIsNotOne() async throws {
        Host.issuer = "https://elsewhere.example"
        await XCTAssertThrows(SignInError.notAServer) { _ = try await SignIn.begin("example.com", session: session) }
    }

    func testAnExpiredTokenRefreshesOnceAndKeepsTheNewPair() async throws {
        let saved = Saved()
        let signedIn = SignedIn(Self.account(expired: true), session: session) { saved.add($0) }
        async let one = signedIn.token()
        async let two = signedIn.token()
        let tokens = try await [one, two]
        XCTAssertEqual(tokens, ["a2", "a2"])
        XCTAssertEqual(Host.forms.count, 1, "one refresh")
        XCTAssertEqual(Host.forms[0]["refresh_token"], "r1")
        XCTAssertEqual(saved.all.last??.refreshToken, "r2")
        let again = try await signedIn.token()
        XCTAssertEqual(again, "a2")
    }

    func testANewPairThatCantBeSavedIsntUsed() async throws {
        let keychain = Shelf()
        let signedIn = SignedIn(Self.account(expired: true), session: session) { try keychain.save($0) }
        await XCTAssertThrows(Shelf.Full()) { _ = try await signedIn.token() }
        let kept = await signedIn.account
        XCTAssertEqual(kept?.refreshToken, "r1")
        keychain.full = false
        let token = try await signedIn.token()
        XCTAssertEqual(token, "a3")
        XCTAssertEqual(Host.forms.map { $0["refresh_token"] }, ["r1", "r1"], "the spent token again, within the server's minute")
    }

    func testASpentRefreshTokenSignsOut() async throws {
        Host.grant = false
        let saved = Saved()
        let signedIn = SignedIn(Self.account(expired: true), session: session) { saved.add($0) }
        await XCTAssertThrows(SyncError.signedOut) { _ = try await signedIn.token() }
        let account = await signedIn.account
        XCTAssertNil(account)
        XCTAssertEqual(saved.all.count, 1)
        XCTAssertNil(saved.all[0])
    }

    func testAnAppTheServerForgotSignsOut() async throws {
        Host.known = false
        let signedIn = SignedIn(Self.account(expired: true), session: session) { _ in }
        await XCTAssertThrows(SyncError.signedOut) { _ = try await signedIn.token() }
        let account = await signedIn.account
        XCTAssertNil(account)
    }

    func testSigningOutEndsTheApprovalThenForgetsTheTokensEvenOffline() async throws {
        let saved = Saved()
        let signedIn = SignedIn(Self.account(expired: false), session: session) { saved.add($0) }
        await signedIn.signOut()
        XCTAssertEqual(Host.revoked, [["client_id": "app1", "token": "r1", "token_type_hint": "refresh_token"]])
        let account = await signedIn.account
        XCTAssertNil(account)
        XCTAssertEqual(saved.all.count, 1)

        Host.offline = true
        let offline = SignedIn(Self.account(expired: false), session: session) { _ in }
        await offline.signOut()
        let gone = await offline.account
        XCTAssertNil(gone)
    }

    static func account(expired: Bool) -> Account {
        Account(server: URL(string: "https://example.com")!, tokenEndpoint: URL(string: "https://example.com/oauth/token")!,
                revocationEndpoint: URL(string: "https://example.com/oauth/revoke")!, clientId: "app1",
                accessToken: "a1", refreshToken: "r1", expiresAt: expired ? .distantPast : .distantFuture)
    }

    /// A Keychain that's full until told otherwise.
    final class Shelf: @unchecked Sendable {
        struct Full: Error, Equatable {}
        var full = true
        func save(_ account: Account?) throws { if full { throw Full() } }
    }

    final class Saved: @unchecked Sendable {
        private let lock = NSLock()
        private(set) var all: [Account?] = []
        func add(_ account: Account?) { lock.withLock { all.append(account) } }
    }

    /// Discovery, registration and the token endpoint, as `byobot host` answers them.
    final class Host: URLProtocol {
        static var issuer = "https://example.com"
        static var grant = true
        static var known = true
        static var offline = false
        static var registered: [String: JSONValue]?
        static var forms: [[String: String]] = []
        static var revoked: [[String: String]] = []
        static var issued = 1

        static func reset() {
            (issuer, grant, known, offline, registered, forms, revoked, issued) =
                ("https://example.com", true, true, false, nil, [], [], 1)
        }

        override class func canInit(with request: URLRequest) -> Bool { true }
        override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
        override func stopLoading() {}

        override func startLoading() {
            if Self.offline {
                client?.urlProtocol(self, didFailWithError: URLError(.notConnectedToInternet))
                return
            }
            let (status, body) = answer()
            let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: try! JSONEncoder().encode(body))
            client?.urlProtocolDidFinishLoading(self)
        }

        func answer() -> (Int, JSONValue) {
            let sent = body()
            switch request.url?.path {
            case "/.well-known/oauth-authorization-server":
                return (200, .object([
                    "issuer": .string(Self.issuer), "authorization_endpoint": "https://example.com/oauth/authorize",
                    "token_endpoint": "https://example.com/oauth/token",
                    "registration_endpoint": "https://example.com/oauth/register",
                    "revocation_endpoint": "https://example.com/oauth/revoke",
                ]))
            case "/oauth/register":
                if case .object(let fields)? = try? JSONValue.parse(sent) { Self.registered = fields }
                return (201, .object(["client_id": "app1"]))
            case "/oauth/revoke":
                Self.revoked.append(form(sent))
                return (200, .object([:]))
            case "/oauth/token":
                Self.forms.append(form(sent))
                guard Self.known else {
                    return (401, .object(["error": "invalid_client", "error_description": "the app isn't known"]))
                }
                guard Self.grant else {
                    return (400, .object(["error": "invalid_grant", "error_description": "the grant is spent"]))
                }
                Self.issued += 1
                return (200, .object(["access_token": .string("a\(Self.issued)"), "refresh_token": .string("r\(Self.issued)"),
                                      "expires_in": .number(3600), "token_type": "Bearer"]))
            default:
                return (404, .object(["error": "not_found"]))
            }
        }

        func form(_ sent: Data) -> [String: String] {
            Dictionary(uniqueKeysWithValues: String(decoding: sent, as: UTF8.self).split(separator: "&").map {
                let pair = $0.split(separator: "=", maxSplits: 1).map { String($0).removingPercentEncoding ?? "" }
                return (pair[0], pair.count > 1 ? pair[1] : "")
            })
        }

        /// A data task's body arrives as a stream.
        func body() -> Data {
            if let data = request.httpBody { return data }
            guard let stream = request.httpBodyStream else { return Data() }
            stream.open()
            defer { stream.close() }
            var data = Data()
            var buffer = [UInt8](repeating: 0, count: 4096)
            while stream.hasBytesAvailable {
                let read = stream.read(&buffer, maxLength: buffer.count)
                if read <= 0 { break }
                data.append(buffer, count: read)
            }
            return data
        }
    }
}
