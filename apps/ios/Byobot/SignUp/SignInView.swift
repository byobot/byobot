// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Your username and sign-in key, and the server's address when it's your own.
struct SignInView: View {
    /// You signed in to a server of your own before, or this build has no other.
    static var usesOwnServer: Bool {
        Hosted.server == nil || !(UserDefaults.standard.string(forKey: "serverAddress") ?? "").isEmpty
    }

    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @AppStorage("serverAddress") private var address = ""
    @State var ownServer: Bool
    @State private var username = ""
    @State private var key = ""
    @State private var replacedAt: String?
    @State private var problem: String?
    @State private var working = false

    var body: some View {
        SettingsPage(title: ownServer ? "Your own server" : "Sign in") {
            Section {
                if ownServer {
                    TextField("byobot.example.com", text: $address)
                        .keyboardType(.URL)
                        .textContentType(.URL)
                        .identifier(.signInAddress)
                }
                TextField("Username", text: $username).textContentType(.username).identifier(.signInUsername)
                SecureField("Sign-in key", text: $key).textContentType(.password).identifier(.signInKey)
                if let problem {
                    Text(problem).foregroundStyle(Style.danger).identifier(.signInProblem)
                }
            }
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            if !ownServer {
                Section {
                    Button("Use your own server") { ownServer = true }.tint(Style.text).identifier(.signInOwnServer)
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            Button("Sign in") { signIn() }
                .buttonStyle(.primary)
                .disabled(username.isEmpty || key.isEmpty || working || (ownServer && address.isEmpty))
                .identifier(.signInButton)
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.m)
        }
        .alert("Did you make a new sign-in key?", isPresented: Binding(get: { replacedAt != nil }, set: { if !$0 { replacedAt = nil } })) {
            Button("I made it") { signIn(replaced: .me) }.identifier(.signInReplacedMe)
            Button("Keep this key") { signIn(replaced: .notMe) }.identifier(.signInReplacedNotMe)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("One was made \(Format.ago(replacedAt)), and this one stops working 7 days after that. If it wasn’t you, keep this key: the new one stops working and every phone and app is signed out.")
        }
    }

    private func signIn(replaced: SignIn.Replaced? = nil) {
        working = true
        problem = nil
        Task {
            defer { working = false }
            do {
                try await model.signIn(ownServer ? address : Hosted.server ?? address, as: username, key: key, replaced: replaced)
                dismiss()
            } catch SignInError.keyReplaced(let at) {
                replacedAt = at
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
