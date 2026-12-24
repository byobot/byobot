// Deleting your account: its logbook goes from your server and this phone for good, once you type its username.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import LocalAuthentication
import SwiftUI

struct DeleteAccountView: View {
    @EnvironmentObject var model: AppModel
    let account: AccountStatus
    @State private var typed = ""
    @State private var problem: String?
    @State private var deleting = false

    var body: some View {
        Form {
            Section {
                TextField(account.account, text: $typed)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .identifier(.deleteName)
                Button("Delete account", role: .destructive) { Task { await delete() } }
                    .disabled(typed != account.account || deleting)
                    .identifier(.deleteConfirm)
                if let problem {
                    Text(problem).foregroundStyle(Style.danger).identifier(.deleteProblem)
                }
            } header: {
                Text("Type \(account.account) to delete it").textCase(nil)
            } footer: {
                Text(footer)
            }
        }
        .navigationTitle("Delete account")
        .navigationBarTitleDisplayMode(.inline)
        .scrollContentBackground(.hidden)
        .background(Style.background)
    }

    private var footer: String {
        "Your logbook is deleted from \(model.server?.serverName ?? "your server") and this phone for good, and every phone and app is signed out. Export your logbook first if you want to keep it. The server's backups keep copies for a while."
            + (account.admin ? " Nobody can invite people until the server has a new admin." : "")
    }

    private func delete() async {
        deleting = true
        defer { deleting = false }
        do {
            try await Owner.present(to: "Delete your account")
            try await model.deleteAccount(account.account)
        } catch let error as LAError where error.code == .userCancel {
            return
        } catch {
            problem = error.localizedDescription
        }
    }
}
