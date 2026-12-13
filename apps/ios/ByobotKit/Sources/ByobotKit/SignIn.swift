// Signing in to a byobot server as any OAuth 2.1 app does: register, send the person to the server's page, trade
// what comes back for tokens, keep them fresh, and end them on signing out.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import CryptoKit
import Foundation

/// A server you're signed in to, and the tokens that reach it.
public struct Account: Codable, Equatable, Sendable {
    public var server: URL
    var tokenEndpoint: URL
    var revocationEndpoint: URL
    var clientId: String
    var accessToken: String
    var refreshToken: String
    var expiresAt: Date
}

public enum SignInError: LocalizedError, Equatable {
    case notAServer
    case refused(String)
    case lost

    public var errorDescription: String? {
        switch self {
        case .notAServer: "That address isn't a byobot server."
        case .refused(let why): "The server didn't sign you in: \(why)"
        case .lost: "The sign-in came back from somewhere else. Try again."
        }
    }
}

/// One sign-in, from the server's address to an account.
public struct SignIn: Sendable {
    /// The app's own scheme, which the server sends you back to.
    public static let scheme = "io.github.byobot"
    static let redirect = "\(scheme):/signin"

    /// The server's sign-in page, to open in a browser.
    public let page: URL
    let server: URL
    let tokenEndpoint: URL
    let revocationEndpoint: URL
    let clientId: String
    let state: String
    let verifier: String
    let session: URLSession

    /// Find the server at `address` and register the app with it.
    public static func begin(_ address: String, session: URLSession = .shared) async throws -> SignIn {
        let server = try serverURL(address)
        let found: Metadata
        do {
            found = try await send(session, URLRequest(url: server.appending(path: ".well-known/oauth-authorization-server")))
        } catch is DecodingError {
            throw SignInError.notAServer
        }
        let endpoints = [found.authorizationEndpoint, found.tokenEndpoint, found.registrationEndpoint, found.revocationEndpoint]
        guard found.issuer == server.absoluteString, endpoints.allSatisfy({ $0.scheme == "https" }) else {
            throw SignInError.notAServer
        }

        var request = URLRequest(url: found.registrationEndpoint)
        request.httpMethod = "POST"
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        request.httpBody = try encoder.encode(Registration())
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let client: Client = try await send(session, request)

        let (state, verifier) = (random(), random())
        let page = found.authorizationEndpoint.appending(queryItems: [
            URLQueryItem(name: "response_type", value: "code"), URLQueryItem(name: "client_id", value: client.clientId),
            URLQueryItem(name: "redirect_uri", value: redirect), URLQueryItem(name: "scope", value: "sync"),
            URLQueryItem(name: "state", value: state), URLQueryItem(name: "code_challenge", value: challenge(verifier)),
            URLQueryItem(name: "code_challenge_method", value: "S256"),
        ])
        return SignIn(page: page, server: server, tokenEndpoint: found.tokenEndpoint,
                      revocationEndpoint: found.revocationEndpoint, clientId: client.clientId, state: state,
                      verifier: verifier, session: session)
    }

    /// Trade the address the server sent you back to for an account.
    public func finish(_ callback: URL) async throws -> Account {
        let items = URLComponents(url: callback, resolvingAgainstBaseURL: false)?.queryItems ?? []
        let field = { (name: String) in items.first { $0.name == name }?.value }
        guard field("state") == state, field("iss") == server.absoluteString else { throw SignInError.lost }
        if let error = field("error") { throw SignInError.refused(field("error_description") ?? error) }
        guard let code = field("code") else { throw SignInError.lost }
        let tokens = try await Self.trade(session, tokenEndpoint, clientId, [
            "grant_type": "authorization_code", "code": code, "redirect_uri": Self.redirect, "code_verifier": verifier,
        ])
        return Account(server: server, tokenEndpoint: tokenEndpoint, revocationEndpoint: revocationEndpoint,
                       clientId: clientId, tokens)
    }

    /// `address` as a server's base URL: https, with no trailing slash.
    static func serverURL(_ address: String) throws -> URL {
        var text = address.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !text.contains("://") { text = "https://" + text }
        while text.hasSuffix("/") { text.removeLast() }
        guard let url = URL(string: text), url.host?.isEmpty == false else { throw SignInError.notAServer }
        guard url.scheme == "https" else { throw SyncError.notHTTPS }
        return url
    }

    /// Tokens for a code, or for a refresh token.
    static func trade(_ session: URLSession, _ endpoint: URL, _ clientId: String, _ fields: [String: String]) async throws -> Tokens {
        try await send(session, form(endpoint, clientId, fields))
    }

    /// Ask the server to end the account's approval (RFC 7009), waiting a few seconds at most.
    static func revoke(_ session: URLSession, _ account: Account) async throws {
        var request = form(account.revocationEndpoint, account.clientId,
                           ["token": account.refreshToken, "token_type_hint": "refresh_token"])
        request.timeoutInterval = 10
        _ = try await session.data(for: request)
    }

    /// A form posted to an OAuth endpoint as the app.
    static func form(_ endpoint: URL, _ clientId: String, _ fields: [String: String]) -> URLRequest {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.httpBody = Data(fields.merging(["client_id": clientId]) { a, _ in a }.sorted { $0.key < $1.key }
            .map { "\($0.key)=\($0.value.addingPercentEncoding(withAllowedCharacters: allowed) ?? "")" }
            .joined(separator: "&").utf8)
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        return request
    }

    /// One request; an OAuth error becomes a refusal, a spent grant or an app the server forgot a sign-out.
    static func send<T: Decodable>(_ session: URLSession, _ request: URLRequest) async throws -> T {
        let (data, response) = try await session.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        guard (200..<300).contains(status) else {
            let problem = try? decoder.decode(Problem.self, from: data)
            if let error = problem?.error, ["invalid_grant", "invalid_client"].contains(error) {
                throw SyncError.signedOut
            }
            if let problem { throw SignInError.refused(problem.errorDescription ?? problem.message ?? problem.error) }
            throw SyncError.server(status: status)
        }
        return try decoder.decode(T.self, from: data)
    }

    struct Metadata: Decodable {
        var issuer: String
        var authorizationEndpoint: URL
        var tokenEndpoint: URL
        var registrationEndpoint: URL
        var revocationEndpoint: URL
    }

    /// The app, as RFC 7591 registers a public client.
    struct Registration: Encodable {
        var clientName = "byobot for iPhone"
        var redirectUris = [SignIn.redirect]
        var tokenEndpointAuthMethod = "none"
        var grantTypes = ["authorization_code", "refresh_token"]
        var responseTypes = ["code"]
    }

    struct Client: Decodable { var clientId: String }

    struct Tokens: Decodable {
        var accessToken: String
        var refreshToken: String
        var expiresIn: Double
    }

    /// An OAuth error, or the server's own refusal, which says why in `message`.
    struct Problem: Decodable {
        var error: String
        var errorDescription: String?
        var message: String?
    }

    static func random() -> String {
        base64url(Data((0..<32).map { _ in UInt8.random(in: 0...255) }))
    }

    static func challenge(_ verifier: String) -> String {
        base64url(Data(SHA256.hash(data: Data(verifier.utf8))))
    }

    static func base64url(_ data: Data) -> String {
        data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }
}

extension Account {
    init(server: URL, tokenEndpoint: URL, revocationEndpoint: URL, clientId: String, _ tokens: SignIn.Tokens) {
        self.init(server: server, tokenEndpoint: tokenEndpoint, revocationEndpoint: revocationEndpoint, clientId: clientId,
                  accessToken: tokens.accessToken, refreshToken: tokens.refreshToken,
                  expiresAt: Date().addingTimeInterval(tokens.expiresIn))
    }
}

/// Keeps the account's access token fresh, one refresh at a time, and hands each change to `save`: the server
/// replaces the refresh token every time it's used, so a new one is used only once it's saved.
public actor SignedIn {
    public private(set) var account: Account?
    private let save: @Sendable (Account?) throws -> Void
    private let session: URLSession
    private var refreshing: Task<Account, Error>?

    public init(_ account: Account?, session: URLSession = .shared, save: @escaping @Sendable (Account?) throws -> Void) {
        self.account = account
        self.session = session
        self.save = save
    }

    public func signIn(_ account: Account) throws { try keep(account) }

    /// Ask the server to end this app's approval, if it can be reached, then forget the tokens.
    public func signOut() async {
        if let account { try? await SignIn.revoke(session, account) }
        clear()
    }

    #if DEBUG
    /// Forget the account on this phone. The server is not told, so its approval of this app stays until it ends.
    public func forget() { clear() }
    #endif

    /// The server turned the access token down: refresh it before its next use.
    public func expire() { account?.expiresAt = .distantPast }

    /// A current access token.
    public func token() async throws -> String {
        guard let account else { throw SyncError.signedOut }
        if account.expiresAt.timeIntervalSinceNow > 60 { return account.accessToken }
        let task = refreshing ?? Task { [session] in
            let tokens = try await SignIn.trade(session, account.tokenEndpoint, account.clientId,
                                                ["grant_type": "refresh_token", "refresh_token": account.refreshToken])
            return Account(server: account.server, tokenEndpoint: account.tokenEndpoint,
                           revocationEndpoint: account.revocationEndpoint, clientId: account.clientId, tokens)
        }
        refreshing = task
        do {
            let fresh = try await task.value
            if self.account?.refreshToken == account.refreshToken { try keep(fresh) }
            return fresh.accessToken
        } catch SyncError.signedOut {
            if self.account?.refreshToken == account.refreshToken { clear() }
            throw SyncError.signedOut
        } catch {
            if refreshing == task { refreshing = nil }
            throw error
        }
    }

    /// Use `account` once it's saved.
    private func keep(_ account: Account) throws {
        refreshing = nil
        try save(account)
        self.account = account
    }

    private func clear() {
        refreshing = nil
        account = nil
        try? save(nil)
    }
}
