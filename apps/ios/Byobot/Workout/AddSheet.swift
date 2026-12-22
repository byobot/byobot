// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// Adds an exercise or a warm-up drill to a workout: grouped choices, the recent ones first, with a search over all.
struct AddSheet: View {
    struct Item: Identifiable, Equatable {
        var id: String
        var name: String
        var detail = ""
        /// Shown but not offered, such as an exercise that needs a machine this gym lacks.
        var available = true
    }

    struct Part: Identifiable, Equatable {
        var title: String
        var items: [Item]
        var id: String { title }
    }

    let title: String
    let parts: [Part]
    let onPick: (Item) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""

    var body: some View {
        NavigationStack {
            List {
                ForEach(shown) { part in
                    Section {
                        ForEach(part.items) { item in
                            Button {
                                onPick(item)
                                dismiss()
                            } label: {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(item.name).font(.body.weight(.semibold))
                                        .foregroundStyle(item.available ? Style.text : Style.tertiary)
                                    if !item.detail.isEmpty {
                                        Text(item.detail).font(.footnote).foregroundStyle(Style.secondary)
                                    }
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                            }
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
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.identifier(.addCancel)
                }
            }
        }
        .byobotStyle()
    }

    /// The parts with only the items whose names hold the search, and none left empty.
    private var shown: [Part] {
        let words = query.trimmingCharacters(in: .whitespaces)
        guard !words.isEmpty else { return parts.filter { !$0.items.isEmpty } }
        return parts.compactMap { part in
            let items = part.items.filter { $0.name.localizedCaseInsensitiveContains(words) }
            return items.isEmpty ? nil : Part(title: part.title, items: items)
        }
    }
}
