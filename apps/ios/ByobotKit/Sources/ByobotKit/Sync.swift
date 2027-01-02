// A byobot server, reached over HTTPS: the core makes each request and takes each answer, this carries them.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public enum SyncError: LocalizedError, Equatable {
    case notHTTPS
    case signedOut
    case resetAgain
    /// The server can't use the copy of the logbook it holds, such as a damaged one.
    case brokenCopy
    case otherStore
    /// This phone's logbook syncs with the server at this address, not the one you signed in to.
    case otherServer(String)
    case linkElsewhere
    case server(status: Int)

    public var errorDescription: String? {
        switch self {
        case .notHTTPS: "A server's address starts with https://."
        case .signedOut: "Sign in to your server again."
        case .resetAgain: "The server keeps starting the sync over."
        case .brokenCopy: "Your server can't read its copy of your logbook."
        case .otherStore: "Your server holds another logbook than this phone's. Restore from this phone, or sign out."
        case .otherServer(let address): "This phone's logbook belongs to \(address). Sign in there, or sign out first."
        case .linkElsewhere: "Your server sent a link to somewhere else."
        case .server(let status): "The server answered \(status)."
        }
    }

    /// This phone's logbook in the place of the server's copy mends it.
    public var mendsFromPhone: Bool {
        switch self {
        case .resetAgain, .brokenCopy, .otherStore: true
        case .notHTTPS, .signedOut, .otherServer, .linkElsewhere, .server: false
        }
    }
}

public struct Server: Sendable {
    public let url: URL
    private let token: @Sendable () async throws -> String
    private let session: URLSession

    /// The server at `url`; `token` gives a current access token.
    public init(url: URL, session: URLSession = .shared, token: @escaping @Sendable () async throws -> String) throws {
        guard url.scheme?.lowercased() == "https" else { throw SyncError.notHTTPS }
        self.url = url
        self.session = session
        self.token = token
    }

    /// One exchange: the core's request in, the server's answer out.
    func exchange(_ body: Data) async throws -> Data {
        do {
            return try await send("sync", body)
        } catch let refusal as Refusal where ["store", "internal"].contains(refusal.code) {
            throw SyncError.brokenCopy
        }
    }

    /// Your account as the server sees it.
    public func account() async throws -> AccountStatus {
        try JSONDecoder().decode(AccountStatus.self, from: try await send("account", nil))
    }

    /// The server's admin invites someone: a link that lets them pick a username and join.
    public func invite() async throws -> NewInvite {
        let data = try await send("account/invite", Data("{}".utf8))
        return NewInvite(id: try JSONDecoder().decode(NewInvite.Named.self, from: data).id, link: try link(data))
    }

    /// The invites that wait to be used, and who joined from one.
    public func invites() async throws -> Invites {
        try JSONDecoder().decode(Invites.self, from: try await send("account/invites", nil))
    }

    public func cancelInvite(_ id: String) async throws {
        _ = try await send("account/invites/cancel", try JSONEncoder().encode(["id": id]))
    }

    /// Have a code sent to `address`: the account's, again, or a new one.
    public func sendCode(to address: String) async throws -> AccountStatus.Email {
        try JSONDecoder().decode(AccountStatus.Email.self,
                                 from: try await send("account/email", try JSONEncoder().encode(["address": address])))
    }

    /// The code that came by email, which confirms the address.
    public func confirmEmail(_ code: String) async throws -> AccountStatus.Email {
        try JSONDecoder().decode(AccountStatus.Email.self,
                                 from: try await send("account/email/confirm", try JSONEncoder().encode(["code": code])))
    }

    /// The server's admin names it. An empty name takes it away.
    public func rename(_ name: String) async throws {
        _ = try await send("server/name", try JSONEncoder().encode(["name": name]))
    }

    /// A link that connects your WHOOP to your account, once, within the hour.
    public func connectWhoop() async throws -> URL {
        try link(try await send("api/connect_whoop", Data("{}".utf8)))
    }

    /// A link to a new sign-in key, once, within the hour. A `fresh` one also signs out every phone and app.
    public func newKey(fresh: Bool) async throws -> URL {
        try link(try await send("account/key", try JSONEncoder().encode(["fresh": fresh])))
    }

    /// Nil once it has, or else how far the server's copy goes.
    func startOver(_ body: Data) async throws -> JSONValue? {
        struct Answer: Decodable { let head: JSONValue? }
        return try JSONDecoder().decode(Answer.self, from: try await send("account/logbook", body)).head
    }

    /// A link the server made to one of its own pages.
    private func link(_ data: Data) throws -> URL {
        let link = try JSONDecoder().decode(Link.self, from: data).link
        guard link.scheme == "https", link.host == url.host, link.port == url.port else { throw SyncError.linkElsewhere }
        return link
    }

    /// A POST of `body` to `path`, or a GET without one, signed in.
    func send(_ path: String, _ body: Data?) async throws -> Data {
        var request = URLRequest(url: url.appendingPathComponent(path))
        if let body {
            request.httpMethod = "POST"
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        request.setValue("Bearer \(try await token())", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.data(for: request)
        if (response as? HTTPURLResponse)?.statusCode == 401 { throw SyncError.signedOut }
        return try Self.answered(data, response)
    }

    /// What the server answered, or why it refused.
    static func answered(_ data: Data, _ response: URLResponse) throws -> Data {
        switch (response as? HTTPURLResponse)?.statusCode ?? 0 {
        case 200: return data
        case let status:
            guard let said = try? JSONDecoder().decode(SignIn.Problem.self, from: data) else {
                throw SyncError.server(status: status)
            }
            throw Refusal(code: said.error, message: said.message ?? said.error)
        }
    }

    private struct Link: Decodable {
        let link: URL
    }
}

/// Your account on the server: its name, whether you're the server's admin, what the server is called if it was given
/// a name, whether WHOOP is connected, and when your sign-in key was replaced if the one before it still works.
public struct AccountStatus: Decodable, Equatable, Sendable {
    public let account: String
    public let admin: Bool
    public let whoop: Whoop
    public var serverName: String?
    public var keyReplacedAt: String?
    /// Nil on a server from before it kept any.
    public var email: Email?

    enum CodingKeys: String, CodingKey {
        case account, admin, whoop, email
        case serverName = "server_name"
        case keyReplacedAt = "sign_in_key_replaced_at"
    }

    /// The address the server can write to you at. It never signs anyone in.
    public struct Email: Decodable, Equatable, Sendable {
        /// The server asks for one.
        public var asked: Bool
        public var address: String?
        public var confirmed: Bool
    }

    public enum Whoop: String, Decodable, Sendable {
        /// The server has no WHOOP app set up.
        case notOffered = "not_offered"
        case connected
        case notConnected = "not_connected"
    }
}

/// An invite the server just made.
public struct NewInvite: Equatable, Identifiable, Sendable {
    public let id: String
    public let link: URL

    struct Named: Decodable { let id: String }
}

public struct Invites: Decodable, Equatable, Sendable {
    public struct Open: Decodable, Equatable, Identifiable, Sendable {
        public let id: String
        public let madeAt: String
        /// The username it came with, if it's for one.
        public var username: String?

        enum CodingKeys: String, CodingKey {
            case id, username
            case madeAt = "made_at"
        }
    }

    public struct Joined: Decodable, Equatable, Identifiable, Sendable {
        public let username: String
        public let joinedAt: String
        public var id: String { username }

        enum CodingKeys: String, CodingKey {
            case username
            case joinedAt = "joined_at"
        }
    }

    public var open: [Open]
    public var joined: [Joined]
}
