// A byobot server, reached over HTTPS: the core makes each request and takes each answer, this carries them.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public enum SyncError: LocalizedError, Equatable {
    case notHTTPS
    case signedOut
    case resetAgain
    case otherStore
    case server(status: Int)

    public var errorDescription: String? {
        switch self {
        case .notHTTPS: "A server's address starts with https://."
        case .signedOut: "Sign in to your server again."
        case .resetAgain: "The server keeps starting the sync over."
        case .otherStore: "Your server holds another logbook than this phone's. Export this phone's logbook and restore it on your server, or sign out."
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

    /// The server's admin invites a person to a new account `name`: the link where they set its password.
    public func invite(_ name: String) async throws -> URL {
        try JSONDecoder().decode(Link.self, from: try await send("account/invite", try JSONEncoder().encode(["account": name]))).link
    }

    /// A link that connects your WHOOP to your account, once, within the hour.
    public func connectWhoop() async throws -> URL {
        try JSONDecoder().decode(Link.self, from: try await send("api/connect_whoop", Data("{}".utf8))).link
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

/// Your account on the server: its name, whether you're the server's admin, and whether WHOOP is connected.
public struct AccountStatus: Decodable, Equatable, Sendable {
    public let account: String
    public let admin: Bool
    public let whoop: Whoop

    public enum Whoop: String, Decodable, Sendable {
        /// The server has no WHOOP app set up.
        case notOffered = "not_offered"
        case connected
        case notConnected = "not_connected"
    }
}
