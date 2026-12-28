// Settings: where you train, how the app looks, what's connected and your account, each with a page of its own.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct SettingsView: View {
    private static let privacy = URL(string: "https://docs.byobot.app/privacy.html")!

    @Environment(AppModel.self) var model

    var body: some View {
        SettingsPage(title: "Settings") {
            if model.demo { sample }
            NoticesSection()
            Section { gyms }
            PreferencesSection()
            if !model.demo {
                ConnectionsSection()
                account
            }
            Section {
                if !model.demo {
                    Button("Look around with sample data") { model.startDemo() }
                        .identifier(.settingsSample)
                }
                Link("Privacy policy", destination: Self.privacy).identifier(.settingsPrivacy)
            }
            .tint(Style.text)
        }
        .navigationBarTitleDisplayMode(.large)
    }

    private var sample: some View {
        Section {
            HStack {
                Text("Sample data").font(.headline)
                Spacer()
                Button("Leave", role: .destructive) { model.leaveDemo() }
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Style.danger)
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Leave the sample data")
                    .identifier(.settingsLeaveDemo)
            }
        }
    }

    private var gyms: some View {
        NavigationLink {
            GymsView()
        } label: {
            if let gym = model.book.location(model.book.currentLocationId) {
                VStack(alignment: .leading, spacing: Space.xs) {
                    Text("Training at").label().foregroundStyle(Style.accent)
                    Text(gym.name).font(.cardTitle).foregroundStyle(Style.text)
                }
                .padding(.vertical, Space.xs)
            } else {
                Text("Gyms")
            }
        }
        .identifier(.settingsGyms)
    }

    private var account: some View {
        Section {
            NavigationLink {
                AccountView()
            } label: {
                if model.server != nil {
                    LabeledContent(model.username ?? "Signed in") {
                        if model.syncProblem != nil {
                            Text("Can't sync").foregroundStyle(Style.danger)
                        } else {
                            Text(Format.synced(model.syncedAt))
                        }
                    }
                } else {
                    Text("Sign in")
                }
            }
            .identifier(.settingsAccount)
        } header: {
            CardLabel(text: "Account")
        }
    }
}

/// A page of rows on the app's cards.
struct SettingsPage<Content: View>: View {
    let title: String
    @ViewBuilder var content: Content

    var body: some View {
        Form {
            Group { content }.listRowBackground(Style.surface)
        }
        .scrollContentBackground(.hidden)
        .background(Style.background)
        .navigationTitle(title)
    }
}

/// What waits for you: two versions to pick from, an erase to allow, a sign-in key that someone replaced.
private struct NoticesSection: View {
    @Environment(AppModel.self) var model

    var body: some View {
        if let replaced = model.serverAccount?.keyReplacedAt {
            Section {
                Text("A new sign-in key was made \(Format.ago(replaced)). If that wasn't you, sign in with your old key and choose Keep this key.")
                    .foregroundStyle(Style.danger)
                    .identifier(.settingsKeyReplaced)
            }
        }
        if !model.demo, let erasing = model.erasing {
            Section {
                Button("Your server erased \(Format.entries(erasing))") { model.asksToErase = true }
                    .foregroundStyle(Style.danger)
                    .identifier(.settingsErasing)
            }
        }
        if !model.book.conflicts.isEmpty {
            Section {
                ForEach(model.book.conflicts) { conflict in
                    NavigationLink(ConflictView.title(conflict)) { ConflictView(conflict: conflict) }
                        .identifier(.settingsConflict)
                }
            } header: {
                CardLabel(text: "Conflicts")
            }
        }
        if model.book.unreadable > 0 {
            Section {
                Text("\(Format.entries(model.book.unreadable)) can't be shown here.").identifier(.settingsUnreadable)
            }
        }
    }
}

private struct PreferencesSection: View {
    @AppStorage(Appearance.key) private var appearance = Appearance.system
    @AppStorage(Figure.key) private var figure = Figure.man
    @AppStorage(EffortScale.storageKey) private var effort = EffortScale.feel

    var body: some View {
        Section {
            choice("Appearance", Appearance.allCases, $appearance, name: \.title).identifier(.settingsAppearance)
            choice("Body map", Figure.allCases, $figure, name: \.title).identifier(.settingsFigure)
            choice("Effort", EffortScale.allCases, $effort, name: \.title).identifier(.settingsEffortScale)
        } header: {
            CardLabel(text: "Preferences")
        }
    }

    private func choice<Value: Hashable>(_ title: String, _ values: [Value], _ selection: Binding<Value>,
                                         name: KeyPath<Value, String>) -> some View {
        HStack(spacing: Space.s) {
            Text(title)
            Spacer(minLength: 0)
            Picker(title, selection: selection) {
                ForEach(values, id: \.self) { Text($0[keyPath: name]).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(width: 208)
        }
    }
}
