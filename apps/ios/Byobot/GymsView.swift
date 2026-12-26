// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Your gyms and which one you're at.
struct GymsView: View {
    @EnvironmentObject var model: AppModel
    @State private var adding = false

    var body: some View {
        ScrollView {
            VStack(spacing: Space.m) {
                ForEach(model.book.locations) { gym in
                    let count = model.book.equipment(at: gym).count
                    HStack(spacing: Space.s) {
                        NavigationLink {
                            GymView(id: gym.id)
                        } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(gym.name).font(.title3.bold()).foregroundStyle(Style.text)
                                Text(count == 1 ? "1 piece of equipment" : "\(count) pieces of equipment")
                                    .font(.subheadline).foregroundStyle(Style.secondary)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .identifier(AccessibilityId.child(.gymsGym, gym.id))
                        TrainHere(gym: gym)
                    }
                    .padding(Space.l)
                    .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
                }
                if model.book.locations.isEmpty {
                    Button("Add a gym") { adding = true }.buttonStyle(.secondary).identifier(.gymsAddFirst)
                }
            }
            .padding(.horizontal, Space.page)
            .padding(.vertical, Space.s)
        }
        .background(Style.background)
        .navigationTitle("Gyms")
        .toolbar {
            Button("Add a gym", systemImage: "plus") { adding = true }.tint(Style.text).identifier(.gymsAdd)
        }
        .sheet(isPresented: $adding) { AddGymSheet() }
    }
}

/// Says you train at this gym, or takes you there.
private struct TrainHere: View {
    @EnvironmentObject var model: AppModel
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
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var query = ""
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
                    EquipmentPicker(has: model.book.equipment(at: gym).union(added).subtracting(removed), query: $query,
                                    change: change)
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

    private func change(_ items: Set<String>, has: Bool) {
        added = has ? added.union(items) : added.subtracting(items)
        removed = has ? removed.subtracting(items) : removed.union(items)
        let written = model.setEquipment(items, has: has, at: id)
        Task {
            await written.value
            if has { added.subtract(items) } else { removed.subtract(items) }
        }
    }
}

/// A new gym: its name, what to start from, and what it has.
struct AddGymSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var start = GymStart.full
    @State private var has: Set<String> = []
    @State private var query = ""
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
                    EquipmentPicker(has: has, query: $query) { items, adds in
                        if adds { has.formUnion(items) } else { has.subtract(items) }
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
            .onChange(of: start, initial: true) { has = start.equipment(of: model.book.equipment) }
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

/// Everything a gym can have, in groups, with a search over all. A tap says it's there or crosses it out.
private struct EquipmentPicker: View {
    @EnvironmentObject var model: AppModel
    let has: Set<String>
    @Binding var query: String
    let change: (Set<String>, Bool) -> Void

    var body: some View {
        VStack(spacing: Space.m) {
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
            ForEach(model.book.equipment.compactMap { $0.matching(query) }) { group in
                Card(padding: 14) {
                    HStack {
                        Text(group.name).font(.headline).foregroundStyle(Style.text).accessibilityAddTraits(.isHeader)
                        Spacer(minLength: Space.s)
                        if query.isEmpty { all(group) }
                    }
                    .frame(minHeight: 32)
                    .padding(.bottom, Space.s)
                    Flow(spacing: Space.s) {
                        ForEach(group.items) { item in
                            let there = has.contains(item.id)
                            Button { change([item.id], !there) } label: { chip(item.short, there: there) }
                                .buttonStyle(.plain)
                                .accessibilityLabel(item.name)
                                .accessibilityAddTraits(there ? .isSelected : [])
                                .identifier(AccessibilityId.child(.gymEquipment, item.id))
                        }
                    }
                }
            }
        }
        .sensoryFeedback(.selection, trigger: has)
    }

    private func all(_ group: EquipmentGroup) -> some View {
        let items = Set(group.items.map(\.id))
        let none = has.isDisjoint(with: items)
        return Button(none ? "Check all" : "Uncheck all") { change(items, none) }
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Style.secondary)
            .buttonStyle(.plain)
            .accessibilityLabel("\(none ? "Check" : "Uncheck") all \(group.name)")
            .identifier(AccessibilityId.child(.gymGroup, group.name))
    }

    private func chip(_ name: String, there: Bool) -> some View {
        Text(name)
            .font(.subheadline.weight(.medium))
            .strikethrough(!there)
            .foregroundStyle(there ? Style.text : Style.tertiary)
            .padding(.horizontal, 13)
            .frame(minHeight: 38)
            .background(there ? Style.raised : .clear, in: RoundedRectangle(cornerRadius: Radius.chip, style: .continuous))
            .overlay {
                if !there {
                    RoundedRectangle(cornerRadius: Radius.chip, style: .continuous).strokeBorder(Style.raised, lineWidth: 1)
                }
            }
            .contentShape(Rectangle())
    }
}

private extension Equipment {
    /// Its name without the word its group already says.
    var short: String {
        let word = " machine"
        return name.hasSuffix(word) && !["cable", "smith_machine"].contains(id) ? String(name.dropLast(word.count)) : name
    }
}

/// Views side by side, on as many lines as they take.
private struct Flow: Layout {
    var spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let placed = place(subviews, in: width)
        return CGSize(width: proposal.width ?? placed.map(\.maxX).max() ?? 0, height: placed.map(\.maxY).max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, frame) in zip(subviews, place(subviews, in: bounds.width)) {
            view.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                       proposal: ProposedViewSize(frame.size))
        }
    }

    private func place(_ subviews: Subviews, in width: CGFloat) -> [CGRect] {
        var (x, y, line): (CGFloat, CGFloat, CGFloat) = (0, 0, 0)
        return subviews.map { view in
            let size = view.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x > 0 && x + size.width > width { (x, y, line) = (0, y + line + spacing, 0) }
            defer {
                x += size.width + spacing
                line = max(line, size.height)
            }
            return CGRect(origin: CGPoint(x: x, y: y), size: size)
        }
    }
}
