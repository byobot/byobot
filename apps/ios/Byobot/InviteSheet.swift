// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The server's admin makes an account for someone, and shares the link that gives them their sign-in key.
struct InviteSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var link: URL?
    @State private var problem: String?
    @State private var sending = false

    var body: some View {
        NavigationStack {
            Form {
                if let link {
                    Section {
                        Text(link.absoluteString).textSelection(.enabled).identifier(.inviteLink)
                        ShareLink("Share the link", item: link).identifier(.inviteShare)
                    } footer: {
                        Text("\(name) opens it within a week to get their sign-in key, then signs in to this server from the byobot app.")
                    }
                } else {
                    Section {
                        TextField("username", text: $name)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .identifier(.inviteName)
                        Button("Make the account") { Task { await send() } }
                            .disabled(name.isEmpty || sending)
                            .identifier(.inviteSend)
                        if let problem {
                            Text(problem).foregroundStyle(Style.danger).identifier(.inviteProblem)
                        }
                    } footer: {
                        Text("Their username, in lowercase letters, digits and underscores. You get a link to send them.")
                    }
                }
            }
            .navigationTitle("Invite someone")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                SheetButton("Done", .confirmationAction, id: .inviteDone) { dismiss() }
            }
        }
    }

    private func send() async {
        sending = true
        defer { sending = false }
        do {
            link = try await model.invite(name)
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
    }
}
