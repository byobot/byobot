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

    static func save(_ account: Account?) {
        guard let account, let data = try? JSONEncoder().encode(account) else {
            SecItemDelete(item as CFDictionary)
            return
        }
        let fields: [CFString: Any] = [kSecValueData: data, kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]
        if SecItemUpdate(item as CFDictionary, fields as CFDictionary) == errSecItemNotFound {
            SecItemAdd(item.merging(fields) { a, _ in a } as CFDictionary, nil)
        }
    }
}
