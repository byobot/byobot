// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// Adds an exercise, a warmup drill or a part of the cardio to a workout: grouped choices, the recent ones first, with a search over all.
struct AddSheet<Top: View>: View {
    let title: String
    let parts: [AddPart]
    /// The parts to show before you search, if not all.
    var unsearched: [AddPart]?
    /// Pick any number, then add them together.
    var several = false
    let onPick: ([AddItem]) -> Void
    /// What goes above the parts for what you search.
    @ViewBuilder let top: (String) -> Top
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var picked: [AddItem] = []

    var body: some View {
        NavigationStack {
            List {
                top(query.trimmingCharacters(in: .whitespaces))
                ForEach(shown) { part in
                    Section {
                        ForEach(part.items) { item in
                            Button {
                                if several { toggle(item) } else { add([item]) }
                            } label: {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(item.name).font(.body.weight(.semibold))
                                            .foregroundStyle(item.available ? Style.text : Style.tertiary)
                                        if !item.detail.isEmpty {
                                            Text(item.detail).font(.footnote).foregroundStyle(Style.secondary)
                                        }
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    if several && item.available {
                                        Image(systemName: picked.contains(item) ? "checkmark.circle.fill" : "plus")
                                            .font(.title3.weight(.semibold))
                                            .foregroundStyle(Style.accent)
                                            .frame(width: 28)
                                    }
                                }
                                .contentShape(Rectangle())
                            }
                            .accessibilityAddTraits(picked.contains(item) ? .isSelected : [])
                            .buttonStyle(.plain)
                            .disabled(!item.available)
                            .listRowBackground(Style.surface)
                            .identifier(AccessibilityId.child(.addItem, item.id))
                        }
                    } header: {
                        Text(part.title).label().foregroundStyle(Style.tertiary)
                    }
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Style.background)
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always))
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                SheetButton("Cancel", .cancellationAction, id: .addCancel) { dismiss() }
            }
            .safeAreaInset(edge: .bottom) {
                if !picked.isEmpty {
                    BottomAction {
                        Button(picked.count == 1 ? "Add \(picked[0].name)" : "Add \(picked.count) exercises") { add(picked) }
                            .buttonStyle(.primary)
                            .identifier(.addPicked)
                    }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
        }
        .byobotStyle()
    }

    private func toggle(_ item: AddItem) {
        withAnimation(Motion.change) {
            if let index = picked.firstIndex(of: item) { picked.remove(at: index) } else { picked.append(item) }
        }
    }

    private func add(_ items: [AddItem]) {
        onPick(items)
        dismiss()
    }

    /// The parts with only the items whose names hold the search, and none left empty.
    private var shown: [AddPart] {
        let words = query.trimmingCharacters(in: .whitespaces)
        guard !words.isEmpty else { return (unsearched ?? parts).filter { !$0.items.isEmpty } }
        return parts.compactMap { part in
            let items = part.items.filter { $0.name.localizedCaseInsensitiveContains(words) }
            return items.isEmpty ? nil : AddPart(title: part.title, items: items)
        }
    }
}

extension AddSheet where Top == EmptyView {
    init(title: String, parts: [AddPart], onPick: @escaping ([AddItem]) -> Void) {
        self.init(title: title, parts: parts, onPick: onPick) { _ in EmptyView() }
    }
}

struct AddItem: Identifiable, Equatable {
    var id: String
    var name: String
    var detail = ""
    /// Shown but not offered, such as an exercise that needs a machine this gym lacks.
    var available = true
}

struct AddPart: Identifiable, Equatable {
    var title: String
    var items: [AddItem]
    var id: String { title }
}
