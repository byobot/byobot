// A byobot server, reached over HTTPS: the core makes each request and takes each answer, this carries them.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public enum SyncError: LocalizedError, Equatable {
    case notHTTPS
    case signedOut
    case otherStore
    case resetAgain
    case server(status: Int)

    public var errorDescription: String? {
        switch self {
        case .notHTTPS: "A server's address starts with https://."
        case .signedOut: "Sign in to your server again."
        case .otherStore:
            "The server holds another logbook than this phone's, so nothing synced and everything here stays on this phone. To bring it in, use Export logbook below, then byobot import logbook with that file on the server."
        case .resetAgain: "The server keeps starting the sync over."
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
        var request = URLRequest(url: url.appendingPathComponent("sync"))
        request.httpMethod = "POST"
        request.httpBody = body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(try await token())", forHTTPHeaderField: "Authorization")
        let (data, response) = try await session.data(for: request)
        switch (response as? HTTPURLResponse)?.statusCode ?? 0 {
        case 200: return data
        case 401: throw SyncError.signedOut
        case let status: throw SyncError.server(status: status)
        }
    }
}
