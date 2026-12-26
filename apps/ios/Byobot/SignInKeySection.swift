// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import LocalAuthentication
import SwiftUI

struct SignInKeySection: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.openURL) private var openURL
    @State private var lockingOut = false
    @State private var startingOver = false
    @State private var serverAhead: JSONValue?
    @State private var working = false

    var body: some View {
        Section {
            if let replaced = model.serverAccount?.keyReplacedAt {
                Text("A new sign-in key was made \(Format.ago(replaced)). If that wasn't you, sign in with your old key and choose Keep this key.")
                    .foregroundStyle(Style.danger)
                    .identifier(.settingsKeyReplaced)
            }
            Button("New sign-in key") { openKeyPage(fresh: false) }
                .identifier(.settingsNewKey)
            Button("Lock everyone out and start fresh", role: .destructive) { lockingOut = true }
                .tint(Style.danger)
                .foregroundStyle(Style.danger)
                .identifier(.settingsLockOut)
                .confirmationDialog("Lock everyone out?", isPresented: $lockingOut, titleVisibility: .visible) {
                    Button("Lock everyone out", role: .destructive) { openKeyPage(fresh: true) }
                        .identifier(.settingsLockOutConfirm)
                } message: {
                    Text("Every phone and app is signed out, this one too, and WHOOP is disconnected. You need your sign-in key, and you get a new one.")
                }
            Button("Start my server copy again from this phone", role: .destructive) { startingOver = true }
                .tint(Style.danger)
                .foregroundStyle(Style.danger)
                .identifier(.settingsStartOver)
                .confirmationDialog("Start the server's copy again?", isPresented: $startingOver, titleVisibility: .visible) {
                    Button("Start again", role: .destructive) { onceOwnerIsPresent { serverAhead = await model.startServerOver() } }
                        .identifier(.settingsStartOverConfirm)
                } message: {
                    Text("Your server drops its copy of your logbook and takes this phone's.")
                }
                .alert("Your server has changes this phone doesn't",
                       isPresented: Binding(get: { serverAhead != nil }, set: { if !$0 { serverAhead = nil } }),
                       presenting: serverAhead) { ahead in
                    Button("Start again without them", role: .destructive) {
                        onceOwnerIsPresent { serverAhead = await model.startServerOver(leaving: ahead) }
                    }
                    .identifier(.settingsStartOverLeaving)
                    Button("Cancel", role: .cancel) {}
                } message: { _ in
                    Text("Sync first to keep them.")
                }
        } header: {
            Text("Sign-in key")
        }
        .disabled(working || model.syncing)
    }

    private func openKeyPage(fresh: Bool) {
        onceOwnerIsPresent {
            if let link = await model.newKeyLink(fresh: fresh) { openURL(link) }
        }
    }

    private func onceOwnerIsPresent(_ work: @escaping @MainActor () async -> Void) {
        working = true
        Task {
            do {
                try await Owner.present()
                await work()
            } catch {
                model.message = Owner.problem(error)
            }
            working = false
        }
    }
}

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
