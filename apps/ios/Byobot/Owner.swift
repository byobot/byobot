// Copyright The byobot Authors. Licensed under Apache-2.0.

import LocalAuthentication

/// Check that it's this phone's owner holding it, by Face ID or Touch ID. Only a phone set up without either takes its
/// passcode, and one with neither can't tell.
enum Owner {
    static func present(to reason: String = "Change who can open your logbook") async throws {
        let context = LAContext()
        context.localizedFallbackTitle = ""
        var problem: NSError?
        var policy = LAPolicy.deviceOwnerAuthenticationWithBiometrics
        if !context.canEvaluatePolicy(policy, error: &problem) {
            if let problem, problem.code == LAError.biometryLockout.rawValue { throw problem }
            policy = .deviceOwnerAuthentication
            guard context.canEvaluatePolicy(policy, error: nil) else { return }
        }
        _ = try await context.evaluatePolicy(policy, localizedReason: reason)
    }

    static func problem(_ error: Error) -> String? {
        switch (error as? LAError)?.code {
        case .userCancel: nil
        case .biometryLockout: "Too many tries. Lock your phone, unlock it with your passcode and try again."
        default: "Your phone couldn't tell it was you, so nothing changed. Try again."
        }
    }
}
