// What your account is connected to: the phones and apps signed in to it, and your WHOOP. How to end each, or the account itself.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// A phone or an app signed in to your account.
public struct ConnectedApp: Decodable, Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let access: Access
    public let approvedAt: String
    /// Nil until it first reaches your account.
    public let usedAt: String?
    /// This phone.
    public let this: Bool

    public enum Access: String, Decodable, Sendable {
        case read, write
        /// The byobot app, which keeps a copy of your logbook.
        case sync
    }

    private enum CodingKeys: String, CodingKey {
        case id, name, access, this
        case approvedAt = "approved_at"
        case usedAt = "used_at"
    }
}

extension Server {
    /// The phones and apps signed in to your account.
    public func apps() async throws -> [ConnectedApp] {
        try JSONDecoder().decode(Apps.self, from: try await send("account/apps", nil)).apps
    }

    /// Sign out the phone or app `id`. A phone keeps the copy it has.
    public func remove(app id: String) async throws {
        _ = try await send("account/apps/remove", try JSONEncoder().encode(["id": id]))
    }

    /// Delete your account `name`, its logbook with it, for good.
    public func deleteAccount(_ name: String) async throws {
        _ = try await send("account/delete", try JSONEncoder().encode(["account": name]))
    }

    /// End the server's access to your WHOOP. False if WHOOP didn't answer, so it may still list byobot.
    public func disconnectWhoop() async throws -> Bool {
        try JSONDecoder().decode(Disconnected.self, from: try await send("account/whoop/disconnect", Data("{}".utf8))).revoked ?? true
    }
}

private struct Apps: Decodable {
    let apps: [ConnectedApp]
}

private struct Disconnected: Decodable {
    /// Missing when there was no WHOOP to disconnect.
    let revoked: Bool?

    private enum CodingKeys: String, CodingKey {
        case revoked = "revoked_at_whoop"
    }
}
