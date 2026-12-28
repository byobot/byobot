// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Your gyms in Settings. The circle picks the one you train at and the rest of the row opens the gym.
struct GymsSection: View {
    @Environment(AppModel.self) var model
    @State private var adding = false

    var body: some View {
        Section {
            ForEach(model.book.locations) { gym in row(gym) }
            Button { adding = true } label: {
                HStack(spacing: Space.m) {
                    Image(systemName: "plus").fontWeight(.semibold).frame(width: 28)
                    Text("Add a gym")
                }
            }
            .identifier(.gymsAdd)
            .sheet(isPresented: $adding) { AddGymSheet() }
            .sensoryFeedback(.selection, trigger: model.book.currentLocationId)
        } header: {
            CardLabel(text: "Gyms")
        }
    }

    private func row(_ gym: Location) -> some View {
        let here = model.book.currentLocationId == gym.id
        return HStack(spacing: Space.m) {
            Button { model.setLocation(gym.id) } label: {
                Image(systemName: here ? "checkmark.circle.fill" : "circle")
                    .font(.system(size: 26))
                    .foregroundStyle(here ? Style.accent : Style.tertiary)
                    .frame(width: 28, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Train at \(gym.name)")
            .accessibilityAddTraits(here ? .isSelected : [])
            .identifier(here ? AccessibilityId.gymsHere.rawValue : AccessibilityId.child(.gymsTrain, gym.id))
            NavigationLink { GymView(id: gym.id) } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(gym.name)
                    if here {
                        Text("Training here").font(.footnote.weight(.semibold)).foregroundStyle(Style.accent)
                    }
                }
            }
            .identifier(AccessibilityId.child(.gymsGym, gym.id))
        }
        .alignmentGuide(.listRowSeparatorLeading) { _ in 0 }
    }
}

/// Says you train at this gym, or takes you there.
private struct TrainHere: View {
    @Environment(AppModel.self) var model
    let gym: Location

    var body: some View {
        if model.book.currentLocationId == gym.id {
            Label("Training here", systemImage: "checkmark")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Style.accent)
                .identifier(.gymsHere)
        } else {
            Button {
                model.setLocation(gym.id)
            } label: {
                Text("Train here")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Style.text)
                    .padding(.horizontal, 14)
                    .frame(height: 36)
                    .background(Style.raised, in: Capsule())
            }
            .buttonStyle(.plain)
            .identifier(AccessibilityId.child(.gymsTrain, gym.id))
        }
    }
}

/// One gym: what it has, its name, and taking it out of the list.
private struct GymView: View {
    @Environment(AppModel.self) var model
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var renaming = false
    @State private var name = ""
    @State private var deleting = false
    /// Tapped and not in the logbook yet.
    @State private var added: Set<String> = []
    @State private var removed: Set<String> = []

    var body: some View {
        if let gym = model.book.location(id) {
            ScrollView {
                VStack(alignment: .leading, spacing: Space.m) {
                    TrainHere(gym: gym)
                    EquipmentList(has: model.book.equipment(at: gym).union(added).subtracting(removed), change: change)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.s)
            }
            .scrollDismissesKeyboard(.immediately)
            .background(Style.background)
            .navigationTitle(gym.name)
            .toolbar {
                Menu {
                    Button("Rename", systemImage: "pencil") {
                        name = gym.name
                        renaming = true
                    }
                    .identifier(.gymRename)
                    Button("Delete gym", systemImage: "trash", role: .destructive) { deleting = true }
                        .identifier(.gymDelete)
                } label: {
                    Label("More", systemImage: "ellipsis")
                }
                .tint(Style.text)
                .identifier(.gymMore)
            }
            .alert("Rename gym", isPresented: $renaming) {
                TextField("Name", text: $name).identifier(.gymNewName)
                Button("Save") { model.renameLocation(id, to: name) }.identifier(.gymRenameConfirm)
                Button("Cancel", role: .cancel) {}
            }
            .confirmationDialog("Delete \(gym.name)?", isPresented: $deleting, titleVisibility: .visible) {
                Button("Delete gym", role: .destructive) {
                    model.removeLocation(id)
                    dismiss()
                }
                .identifier(.gymDeleteConfirm)
            } message: {
                Text("What you logged there stays.")
            }
        }
    }

    private func change(_ item: String, has: Bool) {
        if has {
            added.insert(item)
            removed.remove(item)
        } else {
            removed.insert(item)
            added.remove(item)
        }
        let written = model.setEquipment([item], has: has, at: id)
        Task {
            await written.value
            if has { added.remove(item) } else { removed.remove(item) }
        }
    }
}

/// A new gym: its name, what to start from, and what it has.
struct AddGymSheet: View {
    @Environment(AppModel.self) var model
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var start = GymStart.full
    @State private var has: Set<String> = []
    @FocusState private var naming: Bool

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Space.m) {
                    TextField("Name", text: $name)
                        .font(.title2.bold())
                        .submitLabel(.done)
                        .focused($naming)
                        .padding(.horizontal, Space.l)
                        .frame(height: 56)
                        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.button, style: .continuous))
                        .identifier(.gymName)
                    Picker("Start from", selection: $start) {
                        ForEach(GymStart.allCases) { Text($0.title).tag($0) }
                    }
                    .pickerStyle(.segmented)
                    .identifier(.gymStart)
                    EquipmentList(has: has) { item, there in
                        if there { has.insert(item) } else { has.remove(item) }
                    }
                }
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.s)
            }
            .scrollDismissesKeyboard(.immediately)
            .background(Style.background)
            .safeAreaInset(edge: .bottom) {
                BottomAction {
                    Button("Add gym") {
                        model.addLocation(name: name, equipment: has)
                        dismiss()
                    }
                    .buttonStyle(.primary)
                    .disabled(unnamed)
                    .opacity(unnamed ? 0.4 : 1)
                    .identifier(.gymSave)
                }
            }
            .navigationTitle("New gym")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                SheetButton("Cancel", .cancellationAction, id: .gymCancel) { dismiss() }
            }
            .onChange(of: start, initial: true) {
                let typed = has.subtracting(model.book.everyEquipment)
                has = start.equipment(of: model.book.equipment).union(typed)
            }
            .onAppear { naming = true }
        }
        .byobotStyle()
    }

    private var unnamed: Bool { name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
}

extension GymStart {
    var title: String {
        switch self {
        case .full: "Full gym"
        case .hotel: "Hotel"
        case .home: "Home"
        }
    }
}

/// Everything a gym can have, checked where it's there, with a search over all and a way to add your own.
private struct EquipmentList: View {
    @Environment(AppModel.self) var model
    let has: Set<String>
    let change: (String, Bool) -> Void
    @State private var query = ""
    @State private var naming = false
    @State private var name = ""
    /// Changed here. Your own equipment stays listed after you uncheck it.
    @State private var changed: Set<String> = []

    var body: some View {
        let found = model.book.equipment(with: has.union(changed)).compactMap { $0.matching(query) }
        VStack(alignment: .leading, spacing: Space.xl) {
            search
            ForEach(found) { group in
                VStack(alignment: .leading, spacing: 0) {
                    Text(group.name).font(.title3.bold()).foregroundStyle(Style.text).padding(.bottom, Space.xs)
                        .accessibilityAddTraits(.isHeader)
                    ForEach(group.items) { row($0) }
                    if group.name == EquipmentGroup.yours, query.isEmpty {
                        adding("Add equipment") {
                            name = ""
                            naming = true
                        }
                        .identifier(.gymAddOwn)
                    }
                }
            }
            if found.isEmpty, model.book.equipmentId(query) != nil {
                adding("Add “\(query.trimmingCharacters(in: .whitespaces))”") { add(query) }.identifier(.gymAddFound)
            }
        }
        .sensoryFeedback(.selection, trigger: has)
        .alert("Add equipment", isPresented: $naming) {
            TextField("Name", text: $name).identifier(.gymOwnName)
            Button("Add") { add(name) }.identifier(.gymOwnConfirm)
            Button("Cancel", role: .cancel) {}
        }
    }

    private var search: some View {
        HStack(spacing: Space.s) {
            Image(systemName: "magnifyingglass").foregroundStyle(Style.tertiary)
            TextField("Find equipment", text: $query)
                .autocorrectionDisabled()
                .submitLabel(.done)
                .identifier(.gymFind)
            if !query.isEmpty {
                Button("Clear", systemImage: "xmark") { query = "" }
                    .labelStyle(.iconOnly)
                    .foregroundStyle(Style.secondary)
                    .buttonStyle(.plain)
                    .identifier(.gymFindClear)
            }
        }
        .padding(.horizontal, Space.m)
        .frame(height: 44)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
    }

    private func row(_ item: Equipment) -> some View {
        let there = has.contains(item.id)
        return Button { set(item.id, !there) } label: {
            HStack(spacing: Space.s) {
                Text(item.short).foregroundStyle(there ? Style.text : Style.tertiary)
                Spacer(minLength: Space.s)
                if there { RowCheck() }
            }
            .frame(minHeight: 44)
            .overlay(alignment: .bottom) { RowDivider() }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(item.name)
        .accessibilityAddTraits(there ? .isSelected : [])
        .identifier(AccessibilityId.child(.gymEquipment, item.id))
    }

    private func adding(_ title: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            Label(title, systemImage: "plus")
                .fontWeight(.semibold)
                .foregroundStyle(Style.accent)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func add(_ typed: String) {
        if let id = model.book.equipmentId(typed) { set(id, true) }
    }

    private func set(_ id: String, _ there: Bool) {
        changed.insert(id)
        change(id, there)
    }
}
