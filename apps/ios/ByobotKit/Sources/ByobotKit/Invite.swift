// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// An invite to a byobot server: a link someone sent, turned into an account whose sign-in key this phone shows once.
public struct Invite: Equatable, Sendable {
    /// The app's own scheme, which an invite's page opens the app with.
    static let scheme = "io.github.byobot"

    public let server: URL
    let code: String

    /// What the server says of an invite, to whoever holds it.
    public struct Standing: Decodable, Equatable, Sendable {
        /// `first` for a new account; a link to a new sign-in key gives something else.
        var gives: String
        public var username: String?
        /// The invite is for that username only.
        public var fixed: Bool
        public var serverName: String?
        public var asksEmail: Bool

        public var isInvite: Bool { gives == "first" }

        enum CodingKeys: String, CodingKey {
            case gives, username, fixed
            case serverName = "server_name"
            case asksEmail = "asks_email"
        }
    }

    /// A username you asked for: yours to keep if it's free, or else one like it that is.
    public struct Pick: Decodable, Equatable, Sendable {
        public var username: String
        public var free: Bool
        public var like: String?
    }

    /// A sign-in key to save, which opens the account once it's sent back.
    public struct Key: Decodable, Equatable, Sendable {
        public var signInKey: String
        var made: String

        enum CodingKeys: String, CodingKey {
            case signInKey = "sign_in_key"
            case made
        }
    }

    /// The invite in `text`: its link, alone or among other words, or the address its page opens the app with.
    public init?(_ text: String) {
        let found = text.split(whereSeparator: \.isWhitespace).lazy.compactMap { Self.read(String($0)) }.first
        guard let found else { return nil }
        self = found
    }

    private init(server: URL, code: String) {
        self.server = server
        self.code = code
    }

    private static func read(_ address: String) -> Invite? {
        guard var url = URLComponents(string: address) else { return nil }
        if url.scheme == scheme {
            guard url.path == "/invite", let link = url.queryItems?.first(where: { $0.name == "link" })?.value,
                  let inner = URLComponents(string: link) else { return nil }
            url = inner
        }
        let path = url.path.split(separator: "/")
        guard url.scheme == "https", url.host?.isEmpty == false, path.count == 2, path[0] == "invite", path[1].count >= 20,
              path[1].allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_") }) else { return nil }
        let code = String(path[1])
        (url.path, url.query, url.fragment, url.user, url.password) = ("", nil, nil, nil, nil)
        return url.url.map { Invite(server: $0, code: code) }
    }

    /// Its link, for a browser.
    public var link: URL { server.appending(path: "invite/\(code)") }

    public func standing(session: URLSession = .shared) async throws -> Standing {
        try await send(session, "key/\(code)", nil)
    }

    /// Ask for `username`. One that's free is held for this invite.
    public func pick(_ username: String, session: URLSession = .shared) async throws -> Pick {
        try await send(session, "key/\(code)/username", ["username": username])
    }

    /// A key for the username that was picked, with the email address where the server asks for one.
    public func makeKey(email: String?, session: URLSession = .shared) async throws -> Key {
        try await send(session, "key/\(code)/new", email.map { ["email": $0] } ?? [:])
    }

    /// Use the invite up: from now on `key` opens the account.
    public func join(with key: Key, session: URLSession = .shared) async throws {
        struct Joined: Decodable { var username: String }
        let _: Joined = try await send(session, "key/\(code)/finish", ["made": key.made, "sign_in_key": key.signInKey])
    }

    private func send<T: Decodable>(_ session: URLSession, _ path: String, _ body: [String: String]?) async throws -> T {
        var request = URLRequest(url: server.appending(path: path))
        if let body {
            request.httpMethod = "POST"
            request.httpBody = try JSONEncoder().encode(body)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let (data, response) = try await session.data(for: request)
        return try JSONDecoder().decode(T.self, from: try Server.answered(data, response))
    }
}
