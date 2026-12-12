// Before anything is logged: sign in to a byobot server, whose logbook this phone then keeps a copy of.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import AuthenticationServices
import ByobotKit
import SwiftUI

struct WelcomeView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Turtle(face: .happy, cell: 3).frame(maxWidth: .infinity)
                }
                .listRowBackground(Color.clear)
                if let server = model.server {
                    Section {
                        LabeledContent("Signed in to", value: server.host() ?? server.absoluteString)
                            .identifier(.welcomeSignedIn)
                        Button("Try again") { Task { await model.sync() } }
                            .disabled(model.syncing)
                            .identifier(.welcomeTryAgain)
                        Button("Sign out", role: .destructive) { Task { await model.signOut() } }
                            .tint(Style.danger)
                            .foregroundStyle(Style.danger)
                            .identifier(.welcomeSignOut)
                        if let problem = model.syncProblem {
                            Text(problem).foregroundStyle(Style.danger).identifier(.welcomeProblem)
                        }
                    } footer: {
                        Text("Your logbook comes from your server once this phone reaches it.")
                    }
                } else {
                    Section {
                        SignInForm()
                    } header: {
                        Text("Your server")
                    } footer: {
                        Text("byobot keeps your logbook on a byobot server, your own or a hosted one, and this phone keeps a copy to log with, offline too. Sign in to start.")
                    }
                }
                Section {
                    Button("Look around with sample data") { model.startDemo() }
                        .identifier(.welcomeSample)
                } footer: {
                    Text("A sample plan and history, kept apart from your own.")
                }
            }
            .navigationTitle("byobot")
        }
    }
}

/// A server's address, and its sign-in page in a browser.
struct SignInForm: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.webAuthenticationSession) private var browser
    @AppStorage("serverAddress") private var address = ""
    @State private var signingIn = false

    var body: some View {
        TextField("byobot.example.com", text: $address)
            .keyboardType(.URL)
            .textContentType(.URL)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .identifier(.signInAddress)
        Button("Sign in") { signIn() }
            .disabled(address.isEmpty || signingIn)
            .identifier(.signInButton)
        if let problem = model.syncProblem {
            Text(problem).foregroundStyle(Style.danger).identifier(.signInProblem)
        }
    }

    private func signIn() {
        signingIn = true
        Task {
            await model.signIn(address) { page in
                try await browser.authenticate(using: page, callbackURLScheme: SignIn.scheme,
                                               preferredBrowserSession: .ephemeral)
            }
            signingIn = false
        }
    }
}
