// What byobot is connected to: Apple Health, WHOOP, a heart rate strap, and the phones and apps signed in.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SafariServices
import SwiftUI

struct ConnectionsSection: View {
    @Environment(AppModel.self) var model
    @EnvironmentObject var strap: Strap

    var body: some View {
        Section {
            NavigationLink { HealthView() } label: { LabeledContent("Apple Health", value: health) }
                .identifier(.settingsHealth)
            if let whoop = model.serverAccount?.whoop, whoop != .notOffered {
                NavigationLink { WhoopView() } label: {
                    LabeledContent("WHOOP", value: whoop == .connected ? "Connected" : "Off")
                }
                .identifier(.settingsWhoop)
            }
            if model.canConnectAssistant {
                NavigationLink { ConnectAIView() } label: { LabeledContent("Your AI", value: model.assistant?.name ?? "Off") }
                    .identifier(.settingsAi)
                    .readsAssistant()
            }
            NavigationLink { StrapView() } label: { LabeledContent("Heart rate strap", value: strap.device?.name ?? "Off") }
                .identifier(.settingsStrap)
            if model.serverAccount != nil {
                NavigationLink("Phones and apps") { ConnectedAppsView() }.identifier(.settingsApps)
            }
        } header: {
            CardLabel(text: "Connections")
        }
    }

    private var health: String {
        guard model.healthEnabled else { return "Off" }
        return model.healthNeedsAccess ? "More to allow" : "On"
    }
}

/// What byobot reads from Apple Health, and where it goes.
private struct HealthView: View {
    @Environment(AppModel.self) var model

    var body: some View {
        SettingsPage(title: "Apple Health") {
            Section {
                Toggle("Read Apple Health", isOn: Binding(get: { model.healthEnabled }, set: { on in
                    if on { Task { await model.enableHealth() } } else { model.stopHealth() }
                }))
                .disabled(!model.health.available)
                .identifier(.healthRead)
                if model.healthEnabled {
                    LabeledContent("Last read", value: Format.ago(model.book.health.readAt))
                        .identifier(.healthLastRead)
                    if model.healthNeedsAccess {
                        Button("Allow the new Apple Health data") { Task { await model.enableHealth() } }
                            .identifier(.healthAccess)
                    }
                }
            } footer: {
                Text("Body measurements, heart, activity, mobility, vitals, sleep and workouts go to \(model.serverName), locked with your sign-in key. byobot never reads nutrition or cycle tracking.")
                    .identifier(.healthGoes)
            }
        }
    }
}

private struct WhoopView: View {
    @Environment(AppModel.self) var model
    @State private var page: URL?
    @State private var disconnecting = false

    var body: some View {
        SettingsPage(title: "WHOOP") {
            Section {
                if model.serverAccount?.whoop == .connected {
                    Button("Disconnect WHOOP", role: .destructive) { disconnecting = true }
                        .foregroundStyle(Style.danger)
                        .identifier(.whoopDisconnect)
                        .confirmationDialog("Disconnect WHOOP?", isPresented: $disconnecting, titleVisibility: .visible) {
                            Button("Disconnect", role: .destructive) { Task { await model.disconnectWhoop() } }
                                .identifier(.whoopDisconnectConfirm)
                        } message: {
                            Text("Nothing new comes in from WHOOP. What's in your logbook stays.")
                        }
                } else {
                    Button("Connect WHOOP") { Task { page = await model.whoopLink() } }
                        .identifier(.whoopConnect)
                }
            }
        }
        .sheet(isPresented: Binding(get: { page != nil }, set: { if !$0 { page = nil } }),
               onDismiss: { Task { await model.readAccount() } }) {
            if let page { WebPage(url: page) { self.page = nil } }
        }
    }
}

/// A page of your server's, such as its WHOOP sign-in, in a browser inside the app.
struct WebPage: UIViewControllerRepresentable {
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

/// Every phone and app signed in to your account.
private struct ConnectedAppsView: View {
    @Environment(AppModel.self) var model
    @State private var apps: [ConnectedApp]?
    @State private var problem: String?
    @State private var removing: ConnectedApp?

    var body: some View {
        SettingsPage(title: "Phones and apps") {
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
