// The account you're signed in with, kept in the Keychain on this phone only. It's readable once the phone has been
// unlocked after a restart, so syncs in the background can use it.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import Foundation
import Security

enum Keychain {
    private static let item: [CFString: Any] = [
        kSecClass: kSecClassGenericPassword, kSecAttrService: "io.github.byobot.account",
    ]

    static func account() -> Account? {
        var query = item
        query[kSecReturnData] = true
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else {
            return nil
        }
        return try? JSONDecoder().decode(Account.self, from: data)
    }

    static func save(_ account: Account?) throws {
        guard let account else {
            let status = SecItemDelete(item as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw Failed(status: status) }
            return
        }
        let data = try JSONEncoder().encode(account)
        let fields: [CFString: Any] = [kSecValueData: data, kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]
        var status = SecItemUpdate(item as CFDictionary, fields as CFDictionary)
        if status == errSecItemNotFound {
            status = SecItemAdd(item.merging(fields) { a, _ in a } as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw Failed(status: status) }
    }

    struct Failed: LocalizedError {
        let status: OSStatus
        var errorDescription: String? { "Couldn't keep your sign-in in this phone's Keychain (error \(status))." }
    }
}
