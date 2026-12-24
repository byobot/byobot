// A byobot server, reached over HTTPS: the core makes each request and takes each answer, this carries them.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public enum SyncError: LocalizedError, Equatable {
    case notHTTPS
    case signedOut
    case resetAgain
    case otherStore
    case linkElsewhere
    case server(status: Int)

    public var errorDescription: String? {
        switch self {
        case .notHTTPS: "A server's address starts with https://."
        case .signedOut: "Sign in to your server again."
        case .resetAgain: "The server keeps starting the sync over."
        case .otherStore: "Your server holds another logbook than this phone's. Start its copy again from this phone, or sign out."
        case .linkElsewhere: "Your server sent a link to somewhere else."
        case .server(let status): "The server answered \(status)."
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
        try await send("sync", body)
    }

    /// Your account as the server sees it.
    public func account() async throws -> AccountStatus {
        try JSONDecoder().decode(AccountStatus.self, from: try await send("account", nil))
    }

    /// The server's admin invites a person to a new account `name`: the link that gives them their sign-in key.
    public func invite(_ name: String) async throws -> URL {
        try link(try await send("account/invite", try JSONEncoder().encode(["account": name])))
    }

    /// A link that connects your WHOOP to your account, once, within the hour.
    public func connectWhoop() async throws -> URL {
        try link(try await send("api/connect_whoop", Data("{}".utf8)))
    }

    /// A link to a new sign-in key, once, within the hour. A `fresh` one also signs out every phone and app.
    public func newKey(fresh: Bool) async throws -> URL {
        try link(try await send("account/key", try JSONEncoder().encode(["fresh": fresh])))
    }

    /// Nil once it has, or else how far the server's copy goes. An open connection can drop just as this goes out, and
    /// starting over twice does no harm, so it's sent once more then.
    func startOver(_ body: Data) async throws -> JSONValue? {
        struct Answer: Decodable { let head: JSONValue? }
        let answer: Data
        do {
            answer = try await send("account/logbook", body)
        } catch let error as URLError where error.code == .networkConnectionLost {
            answer = try await send("account/logbook", body)
        }
        return try JSONDecoder().decode(Answer.self, from: answer).head
    }

    /// A link the server made to one of its own pages.
    private func link(_ data: Data) throws -> URL {
        let link = try JSONDecoder().decode(Link.self, from: data).link
        guard link.scheme == "https", link.host == url.host, link.port == url.port else { throw SyncError.linkElsewhere }
        return link
    }

    /// A POST of `body` to `path`, or a GET without one, signed in.
    private func send(_ path: String, _ body: Data?) async throws -> Data {
        var request = URLRequest(url: url.appendingPathComponent(path))
        if let body {
            request.httpMethod = "POST"
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        request.setValue("Bearer \(try await token())", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.data(for: request)
        switch (response as? HTTPURLResponse)?.statusCode ?? 0 {
        case 200: return data
        case 401: throw SyncError.signedOut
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

/// Your account on the server: its name, whether you're the server's admin, whether WHOOP is connected, and
/// when your sign-in key was replaced if the one before it still works.
public struct AccountStatus: Decodable, Equatable, Sendable {
    public let account: String
    public let admin: Bool
    public let whoop: Whoop
    public var keyReplacedAt: String?

    enum CodingKeys: String, CodingKey {
        case account, admin, whoop
        case keyReplacedAt = "sign_in_key_replaced_at"
    }

    public enum Whoop: String, Decodable, Sendable {
        /// The server has no WHOOP app set up.
        case notOffered = "not_offered"
        case connected
        case notConnected = "not_connected"
    }
}
