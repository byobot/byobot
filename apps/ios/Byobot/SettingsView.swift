// The look and body map, the demo, conflicts, your gym and equipment, Apple Health, your server and who's on it, and what's connected.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SafariServices
import SwiftUI
import UIKit

struct SettingsView: View {
    private static let privacy = URL(string: "https://docs.byobot.app/privacy.html")!

    @EnvironmentObject var model: AppModel
    @State private var export: URL?
    @State private var leaving: UInt64?
    @State private var inviting = false
    @State private var whoop: URL?

    var body: some View {
        Form {
            AppearanceSection()
            FigureSection()
            EffortScaleSection()
            Section {
                if model.demo {
                    Button("Leave the demo", role: .destructive) { model.leaveDemo() }
                        .tint(Style.danger)
                        .foregroundStyle(Style.danger)
                        .identifier(.settingsLeaveDemo)
                } else {
                    Button("Look around with sample data") { model.startDemo() }
                        .identifier(.settingsSample)
                }
            } header: {
                Text("Demo")
            } footer: {
                Text(model.demo
                     ? "You're looking at sample data. Leaving drops it and everything logged in the demo."
                     : "A sample plan and history, kept apart from your own.")
            }
            if !model.book.conflicts.isEmpty {
                Section {
                    ForEach(model.book.conflicts) { conflict in
                        NavigationLink(ConflictView.title(conflict)) { ConflictView(conflict: conflict) }
                            .identifier(.settingsConflict)
                    }
                } header: {
                    Text("Conflicts")
                } footer: {
                    Text("Two devices or your coach changed these at once. Pick the version to keep.")
                }
            }
            if model.book.unreadable > 0 {
                Section {
                    Text("\(Format.entries(model.book.unreadable)) can't be shown here.").identifier(.settingsUnreadable)
                }
            }
            GymSection()
            StrapSection()
            if !model.demo {
                HealthSection()
                ServerSection(export: $export, leaving: $leaving, inviting: $inviting)
                ConnectionsSection(whoop: $whoop)
                if model.server != nil { SignInKeySection() }
            }
            Section {
                Link("Privacy policy", destination: Self.privacy).identifier(.settingsPrivacy)
            }
        }
        .navigationTitle("Settings")
        .navigationBarTitleDisplayMode(.inline)
        .scrollContentBackground(.hidden)
        .background(Style.background)
        .confirmationDialog("Sign out?", isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } }),
                            titleVisibility: .visible) {
            if leaving ?? 0 > 0 {
                Button("Export logbook") { Task { export = await model.exportLogbook() } }
                    .identifier(.settingsExportUnsent)
            }
            Button("Sign out", role: .destructive) { Task { await model.signOut() } }
                .identifier(.settingsSignOutConfirm)
        } message: {
            Text(leaving ?? 0 > 0
                 ? "\(leaving ?? 0) changes haven't reached your server, and signing out removes them from this phone. Export the logbook first to keep them."
                 : "This phone's copy of your logbook goes. Your server keeps it.")
        }
        .sheet(isPresented: Binding(get: { export != nil }, set: { if !$0 { done() } })) {
            if let export { ShareSheet(file: export, finished: done) }
        }
        .sheet(isPresented: $inviting) { InviteSheet() }
        .sheet(isPresented: Binding(get: { whoop != nil }, set: { if !$0 { whoop = nil } }),
               onDismiss: { Task { await model.readAccount() } }) {
            if let whoop { WebPage(url: whoop) { self.whoop = nil } }
        }
    }

    /// The export leaves the phone only through the share sheet.
    private func done() {
        if let folder = export?.deletingLastPathComponent() { try? FileManager.default.removeItem(at: folder) }
        export = nil
    }
}

/// What byobot reads from Apple Health, and where it goes.
private struct HealthSection: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Section {
            Toggle("Read Apple Health", isOn: Binding(get: { model.healthEnabled }, set: { on in
                if on { Task { await model.enableHealth() } } else { model.stopHealth() }
            }))
            .disabled(!model.health.available)
            .identifier(.settingsHealth)
            if model.healthEnabled {
                LabeledContent("Last read", value: Format.ago(model.book.health.readAt))
                    .identifier(.settingsHealthRead)
                if model.healthNeedsAccess {
                    Button("Allow the new Apple Health data") { Task { await model.enableHealth() } }
                        .identifier(.settingsHealthAccess)
                }
            }
        } header: {
            Text("Apple Health")
        } footer: {
            Text("Body measurements, heart, activity, mobility, vitals, sleep and workouts go to \(model.server?.serverName ?? "your server"), locked with your sign-in key. byobot never reads nutrition or cycle tracking.")
                .identifier(.settingsHealthGoes)
        }
    }
}

/// Your byobot server: this phone keeps in step with it.
private struct ServerSection: View {
    @EnvironmentObject var model: AppModel
    @Binding var export: URL?
    @Binding var leaving: UInt64?
    @Binding var inviting: Bool

    var body: some View {
        Section {
            if let server = model.server {
                LabeledContent("Signed in to", value: server.serverName)
                    .identifier(.settingsSignedIn)
                LabeledContent("Last synced", value: Format.ago(model.syncedAt))
                    .identifier(.settingsLastSynced)
                Button("Sync now") { Task { await model.sync() } }
                    .disabled(model.syncing)
                    .identifier(.settingsSync)
                if let problem = model.syncProblem {
                    Text(problem).foregroundStyle(Style.danger).identifier(.settingsProblem)
                }
                if let erasing = model.erasing {
                    Button("Your server erased \(Format.entries(erasing))") { model.asksToErase = true }
                        .tint(Style.danger)
                        .foregroundStyle(Style.danger)
                        .identifier(.settingsErasing)
                }
                if model.serverAccount?.admin == true {
                    Button("Invite someone") { inviting = true }
                        .identifier(.settingsInvite)
                }
            } else {
                SignInForm()
            }
            Button("Export logbook") { Task { export = await model.exportLogbook() } }
                .identifier(.settingsExport)
            Button("Sign out", role: .destructive) { Task { leaving = await model.unsent() } }
                .tint(Style.danger)
                .foregroundStyle(Style.danger)
                .identifier(.settingsSignOut)
            if let account = model.serverAccount {
                NavigationLink("Delete account") { DeleteAccountView(account: account) }
                    .foregroundStyle(Style.danger)
                    .identifier(.settingsDeleteAccount)
            }
        } header: {
            Text("Server")
        } footer: {
            Text("Your byobot server, reached over HTTPS. This phone sends it what you log and takes in what your other devices and assistants added. An export holds everything here and the store's key, so keep it private.")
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

/// A page of your server's, such as its WHOOP sign-in, in a browser inside the app.
private struct WebPage: UIViewControllerRepresentable {
    let url: URL
    let finished: @MainActor () -> Void

    func makeUIViewController(context: Context) -> SFSafariViewController {
        let page = SFSafariViewController(url: url)
        page.delegate = context.coordinator
        return page
    }

    func updateUIViewController(_ page: SFSafariViewController, context: Context) {}

    func makeCoordinator() -> Done { Done(finished) }

    final class Done: NSObject, SFSafariViewControllerDelegate {
        let finished: @MainActor () -> Void

        init(_ finished: @escaping @MainActor () -> Void) { self.finished = finished }

        func safariViewControllerDidFinish(_ controller: SFSafariViewController) {
            MainActor.assumeIsolated { finished() }
        }
    }
}

/// The server's admin makes an account for someone, and shares the link that gives them their sign-in key.
private struct InviteSheet: View {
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
            .navigationTitle("invite someone")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.identifier(.inviteDone)
                }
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

/// Where you train and the equipment it has, so loads compare within a gym and swaps you can do come first.
private struct GymSection: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Section {
            GymMenu()
            if let gym = model.book.gym {
                let items = gym.items(model.book)
                if items.isEmpty {
                    Text("Your activities don't list any equipment yet.").foregroundStyle(.secondary)
                        .identifier(.settingsEquipmentEmpty)
                }
                ForEach(items, id: \.self) { item in
                    Toggle(isOn: Binding(get: { gym.has(item) }, set: { model.setEquipment(item, has: $0) })) {
                        HStack(spacing: Space.s) {
                            Text(Format.words(item))
                            if gym.has(item) && gym.inferred(item) {
                                Image(systemName: "sparkle").font(.caption2).foregroundStyle(Style.tertiary)
                                    .accessibilityLabel("From your exercises")
                            }
                        }
                    }
                    .identifier(AccessibilityId.child(.settingsEquipment, item))
                }
            }
        } header: {
            Text("Gym")
        }
    }
}
