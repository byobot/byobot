// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI
import UIKit

/// Who you are to byobot, keeping this phone in step, who can open your logbook, and taking it elsewhere.
struct AccountView: View {
    @Environment(AppModel.self) var model
    @Environment(\.openURL) private var openURL
    @State private var export: URL?
    @State private var leaving: UInt64?
    @State private var renaming = false
    @State private var name = ""
    @State private var naming = false
    @State private var called = ""
    @State private var lockingOut = false
    @State private var startingOver = false
    @State private var serverAhead: JSONValue?
    @State private var working = false

    var body: some View {
        SettingsPage(title: "Account") {
            if model.server != nil { you }
            sync
            if model.server != nil { signInKey }
            logbook
            if model.serverAccount?.admin == true {
                Section {
                    NavigationLink("Invite someone") { InviteView() }.identifier(.accountInvite)
                    Button {
                        name = model.givenServerName ?? ""
                        renaming = true
                    } label: {
                        LabeledContent("Server name", value: model.givenServerName ?? "Add one")
                    }
                    .identifier(.accountRenameServer)
                }
                .tint(Style.text)
            }
            leave
        }
        .sheet(isPresented: Binding(get: { export != nil }, set: { if !$0 { exported() } })) {
            if let export { ShareSheet(file: export, finished: exported) }
        }
        .alert("Rename server", isPresented: $renaming) {
            TextField("Name", text: $name).identifier(.accountServerName)
            Button("Save") { Task { await model.renameServer(name) } }.identifier(.accountRenameServerConfirm)
            Button("Cancel", role: .cancel) {}
        }
    }

    private var sync: some View {
        Section {
            if model.server != nil {
                Button { Task { await model.sync() } } label: {
                    LabeledContent("Sync now") {
                        Text(Format.synced(model.syncedAt)).foregroundStyle(Style.secondary)
                    }
                }
                .disabled(model.syncing)
                .identifier(.accountSync)
                if let problem = model.syncProblem {
                    Text(problem).foregroundStyle(Style.danger).identifier(.accountProblem)
                }
            } else {
                NavigationLink("Sign in") { SignInView(ownServer: SignInView.usesOwnServer) }.identifier(.accountSignIn)
                if let problem = model.syncProblem {
                    Text(problem).foregroundStyle(Style.danger).identifier(.accountProblem)
                }
            }
        }
    }

    private var you: some View {
        Section {
            if let username = model.username {
                LabeledContent("Username", value: username).identifier(.accountUsername)
            }
            Button {
                called = model.book.displayName ?? ""
                naming = true
            } label: {
                LabeledContent("What we call you", value: model.book.displayName ?? model.username ?? "")
            }
            .identifier(.accountCalled)
            .alert("What should we call you?", isPresented: $naming) {
                TextField("Your name", text: $called).identifier(.accountCalledName)
                Button("Save") { model.callMe(called) }.identifier(.accountCalledConfirm)
                Button("Cancel", role: .cancel) {}
            }
            if let email = model.serverAccount?.email, email.asked {
                NavigationLink { EmailView(sent: false) } label: {
                    LabeledContent("Email", value: email.address.map { email.confirmed ? $0 : "Confirm it" } ?? "Add one")
                }
                .identifier(.accountEmail)
            }
        } header: {
            CardLabel(text: "You")
        }
        .tint(Style.text)
    }

    private var signInKey: some View {
        Section {
            Button("New sign-in key") { openKeyPage(fresh: false) }
                .identifier(.accountNewKey)
            Button("Lock everyone out and start fresh") { lockingOut = true }
                .identifier(.accountLockOut)
                .confirmationDialog("Lock everyone out?", isPresented: $lockingOut, titleVisibility: .visible) {
                    Button("Lock everyone out", role: .destructive) { openKeyPage(fresh: true) }
                        .identifier(.accountLockOutConfirm)
                } message: {
                    Text("Every phone and app is signed out, this one too, and WHOOP is disconnected. You need your sign-in key, and you get a new one.")
                }
        } header: {
            CardLabel(text: "Sign-in key")
        }
        .tint(Style.text)
        .disabled(working || model.syncing)
    }

    private var logbook: some View {
        Section {
            Button("Export logbook") { Task { export = await model.exportLogbook() } }
                .identifier(.accountExport)
            if model.server != nil { restart.disabled(working || model.syncing) }
        } header: {
            CardLabel(text: "Your logbook")
        } footer: {
            Text("An export holds your logbook and its key, so keep it private.")
        }
        .tint(Style.text)
    }

    private var restart: some View {
        Button("Restart the server's copy") { startingOver = true }
            .identifier(.accountStartOver)
            .confirmationDialog("Restart the server's copy?", isPresented: $startingOver, titleVisibility: .visible) {
                Button("Restart", role: .destructive) { onceOwnerIsPresent { serverAhead = await model.startServerOver() } }
                    .identifier(.accountStartOverConfirm)
            } message: {
                Text("Your server drops its copy of your logbook and takes this phone's.")
            }
            .alert("Your server has changes this phone doesn't",
                   isPresented: Binding(get: { serverAhead != nil }, set: { if !$0 { serverAhead = nil } }),
                   presenting: serverAhead) { ahead in
                Button("Restart without them", role: .destructive) {
                    onceOwnerIsPresent { serverAhead = await model.startServerOver(leaving: ahead) }
                }
                .identifier(.accountStartOverLeaving)
                Button("Cancel", role: .cancel) {}
            } message: { _ in
                Text("Sync first to keep them.")
            }
    }

    private var leave: some View {
        Section {
            Button("Sign out", role: .destructive) { Task { leaving = await model.unsent() } }
                .foregroundStyle(Style.danger)
                .identifier(.accountSignOut)
                .confirmationDialog("Sign out?",
                                    isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } }),
                                    titleVisibility: .visible, presenting: leaving) { unsent in
                    if unsent > 0 {
                        Button("Export logbook") { Task { export = await model.exportLogbook() } }
                            .identifier(.accountExportUnsent)
                    }
                    Button("Sign out", role: .destructive) { Task { await model.signOut() } }
                        .identifier(.accountSignOutConfirm)
                } message: { unsent in
                    Text(unsent > 0
                         ? "\(unsent) changes haven't reached your server, and signing out removes them from this phone. Export the logbook first to keep them."
                         : "This phone's copy of your logbook goes. Your server keeps it.")
                }
            if let account = model.serverAccount {
                NavigationLink("Delete account") { DeleteAccountView(account: account) }
                    .foregroundStyle(Style.danger)
                    .identifier(.accountDelete)
            }
        }
    }

    /// The export leaves the phone only through the share sheet.
    private func exported() {
        if let folder = export?.deletingLastPathComponent() { try? FileManager.default.removeItem(at: folder) }
        export = nil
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

private struct ShareSheet: UIViewControllerRepresentable {
    let file: URL
    let finished: @MainActor () -> Void

    func makeUIViewController(context: Context) -> UIActivityViewController {
        let controller = UIActivityViewController(activityItems: [file], applicationActivities: nil)
        controller.completionWithItemsHandler = { _, _, _, _ in finished() }
        return controller
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
