// The demo, conflicts to settle, your gym and equipment, and Apple Health.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct SettingsView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Form {
            Section {
                if model.demo {
                    Button("Leave the demo", role: .destructive) { model.leaveDemo() }
                        .tint(Style.danger)
                        .foregroundStyle(Style.danger)
                } else {
                    Button("Look around with sample data") { model.startDemo() }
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
                        if model.healthNeedsAccess {
                            Button("Allow the new Apple Health data") { Task { await model.enableHealth() } }
                        }
                    } else {
                        Button("Read from Apple Health") { Task { await model.enableHealth() } }
                            .disabled(!model.health.available)
                    }
                } header: {
                    Text("Apple Health")
                } footer: {
                    Text("byobot reads body measurements, heart, activity, mobility, vitals, sleep and workouts. It never reads nutrition or cycle tracking. Where byobot connects to a source like WHOOP directly, that source wins over its copy in Apple Health.")
                }
            }
        }
        .navigationTitle("settings")
    }
}

/// The equipment you have where you are, or by default, so swaps you can do come first.
private struct EquipmentSection: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        let all = model.book.allEquipment
        Section {
            if all.isEmpty {
                Text("Your activities don't list any equipment yet.").foregroundStyle(.secondary)
            }
            ForEach(all, id: \.self) { item in
                Toggle(Format.words(item), isOn: Binding(
                    get: { model.book.equipment?.contains(item) ?? true },
                    set: { on in
                        var have = model.book.equipment ?? Set(all)
                        if on { have.insert(item) } else { have.remove(item) }
                        model.setEquipment(have == Set(all) && model.book.location(model.book.currentLocationId) == nil ? nil : have)
                    }))
            }
        } header: {
            Text(model.book.location(model.book.currentLocationId).map { "Equipment at \($0.name)" } ?? "Your equipment")
        } footer: {
            Text("Swaps you have the equipment for come first. A location without its own list uses your default.")
        }
    }
}
