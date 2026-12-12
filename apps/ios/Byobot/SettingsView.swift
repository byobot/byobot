// The demo, conflicts to settle, your gym and equipment, Apple Health and your server.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI
import UIKit

struct SettingsView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Form {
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
            Section {
                GymMenu()
            } header: {
                Text("Gym")
            } footer: {
                Text("Loads compare only with sets at the same gym.")
            }
            EquipmentSection()
            if !model.demo {
                Section {
                    if model.healthEnabled {
                        LabeledContent("Last read", value: Format.ago(model.book.health.readAt))
                            .identifier(.settingsHealthRead)
                        if model.healthNeedsAccess {
                            Button("Allow the new Apple Health data") { Task { await model.enableHealth() } }
                                .identifier(.settingsHealth)
                        }
                    } else {
                        Button("Read from Apple Health") { Task { await model.enableHealth() } }
                            .disabled(!model.health.available)
                            .identifier(.settingsHealth)
                    }
                } header: {
                    Text("Apple Health")
                } footer: {
                    Text("byobot reads body measurements, heart, activity, mobility, vitals, sleep and workouts. It never reads nutrition or cycle tracking. Where byobot connects to a source like WHOOP directly, that source wins over its copy in Apple Health.")
                }
                ServerSection()
            }
        }
        .navigationTitle("settings")
    }
}

/// Your byobot server: this phone keeps in step with it.
private struct ServerSection: View {
    @EnvironmentObject var model: AppModel
    @State private var export: URL?
    @State private var leaving: UInt64?

    var body: some View {
        Section {
            if let server = model.server {
                LabeledContent("Signed in to", value: server.host() ?? server.absoluteString)
                    .identifier(.settingsSignedIn)
                LabeledContent("Last synced", value: Format.ago(model.syncedAt))
                    .identifier(.settingsLastSynced)
                Button("Sync now") { Task { await model.sync() } }
                    .disabled(model.syncing)
                    .identifier(.settingsSync)
                if let problem = model.syncProblem {
                    Text(problem).foregroundStyle(Style.danger).identifier(.settingsProblem)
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
        } header: {
            Text("Server")
        } footer: {
            Text("Your byobot server, reached over HTTPS. This phone sends it what you log and takes in what your other devices and assistants added. An export holds everything here and the store's key, so keep it private.")
        }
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
    }

    /// The export leaves the phone only through the share sheet.
    private func done() {
        if let folder = export?.deletingLastPathComponent() { try? FileManager.default.removeItem(at: folder) }
        export = nil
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

/// The equipment you have where you are, or by default, so swaps you can do come first.
private struct EquipmentSection: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        let all = model.book.allEquipment
        Section {
            if all.isEmpty {
                Text("Your activities don't list any equipment yet.").foregroundStyle(.secondary)
                    .identifier(.settingsEquipmentEmpty)
            }
            ForEach(all, id: \.self) { item in
                Toggle(Format.words(item), isOn: Binding(
                    get: { model.book.equipment?.contains(item) ?? true },
                    set: { on in
                        var have = model.book.equipment ?? Set(all)
                        if on { have.insert(item) } else { have.remove(item) }
                        model.setEquipment(have == Set(all) && model.book.location(model.book.currentLocationId) == nil ? nil : have)
                    }))
                    .identifier(AccessibilityId.child(.settingsEquipment, item))
            }
        } header: {
            Text(model.book.location(model.book.currentLocationId).map { "Equipment at \($0.name)" } ?? "Your equipment")
        } footer: {
            Text("Swaps you have the equipment for come first. A location without its own list uses your default.")
        }
    }
}
