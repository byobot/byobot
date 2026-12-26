// What your account is connected to: WHOOP, and the phones and apps signed in, each with a way to end it.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The connections in Settings, once your server has said what they are.
struct ConnectionsSection: View {
    @EnvironmentObject var model: AppModel
    @Binding var whoop: URL?
    @State private var disconnecting = false

    var body: some View {
        if let account = model.serverAccount {
            Section {
                switch account.whoop {
                case .notConnected:
                    Button("Connect WHOOP") { Task { whoop = await model.whoopLink() } }
                        .identifier(.settingsWhoop)
                case .connected:
                    Button("Disconnect WHOOP", role: .destructive) { disconnecting = true }
                        .tint(Style.danger)
                        .foregroundStyle(Style.danger)
                        .identifier(.settingsWhoopDisconnect)
                        .confirmationDialog("Disconnect WHOOP?", isPresented: $disconnecting, titleVisibility: .visible) {
                            Button("Disconnect", role: .destructive) { Task { await model.disconnectWhoop() } }
                                .identifier(.settingsWhoopDisconnectConfirm)
                        } message: {
                            Text("Nothing new comes in from WHOOP. What's in your logbook stays.")
                        }
                case .notOffered:
                    EmptyView()
                }
                NavigationLink("Phones and apps") { ConnectedAppsView() }
                    .identifier(.settingsApps)
            } header: {
                Text("Connections")
            }
        }
    }
}

/// Every phone and app signed in to your account.
private struct ConnectedAppsView: View {
    @EnvironmentObject var model: AppModel
    @State private var apps: [ConnectedApp]?
    @State private var problem: String?
    @State private var removing: ConnectedApp?

    var body: some View {
        List {
            if let problem {
                Text(problem).foregroundStyle(Style.danger).identifier(.appsProblem)
            }
            ForEach(apps ?? []) { app in
                HStack(alignment: .firstTextBaseline) {
                    ConnectedAppLabel(app: app)
                    Spacer()
                    if app.this {
                        Text("This iPhone").font(.subheadline).foregroundStyle(Style.secondary).identifier(.appsThis)
                    } else {
                        Button("Remove", role: .destructive) { removing = app }
                            .buttonStyle(.borderless)
                            .foregroundStyle(Style.danger)
                            .accessibilityLabel("Remove \(app.name)")
                            .identifier(AccessibilityId.child(.appsRemove, app.name))
                    }
                }
            }
        }
        .overlay {
            if apps == nil && problem == nil { ProgressView() }
        }
        .navigationTitle("Phones and apps")
        .navigationBarTitleDisplayMode(.inline)
        .scrollContentBackground(.hidden)
        .background(Style.background)
        .task { await read() }
        .refreshable { await read() }
        .confirmationDialog("Remove \(removing?.name ?? "")?",
                            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
                            titleVisibility: .visible, presenting: removing) { app in
            Button("Remove", role: .destructive) { Task { await remove(app) } }.identifier(.appsRemoveConfirm)
        } message: { app in
            Text(app.access == .sync
                 ? "It's signed out and gets nothing new. The copy of your logbook on it stays there."
                 : "It can't open your logbook until you sign it in again.")
        }
    }

    private func read() async {
        do {
            let listed = try await model.connectedApps()
            apps = listed.filter(\.this) + listed.filter { !$0.this }
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
    }

    private func remove(_ app: ConnectedApp) async {
        do {
            try await model.remove(app)
            await read()
        } catch {
            problem = error.localizedDescription
        }
    }
}

private struct ConnectedAppLabel: View {
    let app: ConnectedApp

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            Text(app.name)
            Group {
                Text(access)
                Text("Added \(Format.ago(app.approvedAt)) · \(app.usedAt == nil ? "not used yet" : "used \(Format.ago(app.usedAt))")")
            }
            .font(.footnote)
            .foregroundStyle(Style.secondary)
        }
        .accessibilityElement(children: .combine)
    }

    private var access: String {
        switch app.access {
        case .read: "Reads your logbook"
        case .write: "Reads and changes your logbook"
        case .sync: "Keeps a copy of your logbook"
        }
    }
}
