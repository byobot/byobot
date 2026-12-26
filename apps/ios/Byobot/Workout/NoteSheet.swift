// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The button on an exercise's page that opens its note, or starts one.
struct NoteButton: View {
    @EnvironmentObject var model: AppModel
    let effort: PlannedEffort
    let name: String
    let plannedId: String
    @State private var open = false

    var body: some View {
        let differs = model.book.differingNotes(for: effort.id, in: plannedId) != nil
        let noted = effort.notes != nil
        Button { open = true } label: {
            Image(systemName: noted ? "note.text" : "note.text.badge.plus")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(differs ? Style.warning : noted ? Style.accent : Style.secondary)
                .frame(width: 42, height: 34)
                .background(Style.raised, in: Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(differs ? "Two notes" : noted ? "Note" : "Add a note")
        .identifier(.noteOpen)
        .noteSheet(isPresented: $open, effort: effort, name: name, plannedId: plannedId)
    }
}

/// An exercise's note on one line under its numbers in the overview, or the way to add one.
struct NoteLine: View {
    @EnvironmentObject var model: AppModel
    let effort: PlannedEffort
    let name: String
    let plannedId: String
    @State private var open = false

    var body: some View {
        let differs = model.book.differingNotes(for: effort.id, in: plannedId) != nil
        Button { open = true } label: {
            HStack(spacing: Space.m) {
                Image(systemName: effort.notes == nil && !differs ? "plus" : "note.text")
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(differs ? Style.warning : Style.accent)
                    .frame(width: 30)
                if differs {
                    Text("Two notes").font(.subheadline).foregroundStyle(Style.text)
                } else if let notes = effort.notes {
                    Text(notes).font(.subheadline).foregroundStyle(Style.text).lineLimit(1)
                } else {
                    Text("Note").font(.body.weight(.medium)).foregroundStyle(Style.accent)
                }
                Spacer(minLength: 0)
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.bottom, 6)
        .identifier(AccessibilityId.child(.noteLine, effort.id))
        .noteSheet(isPresented: $open, effort: effort, name: name, plannedId: plannedId)
    }
}

private extension View {
    func noteSheet(isPresented: Binding<Bool>, effort: PlannedEffort, name: String, plannedId: String) -> some View {
        sheet(isPresented: isPresented) { NoteSheet(effort: effort, name: name, plannedId: plannedId) }
    }
}

/// An exercise's note to read or write, or the two to pick from when you and your agent each wrote one at once.
private struct NoteSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let effort: PlannedEffort
    let name: String
    let plannedId: String
    /// What you're writing; nil while you read.
    @State private var draft: String?
    @FocusState private var writing: Bool

    /// As many characters as a note can hold.
    private static let longest = 4000

    init(effort: PlannedEffort, name: String, plannedId: String) {
        self.effort = effort
        self.name = name
        self.plannedId = plannedId
        _draft = State(initialValue: effort.notes == nil ? "" : nil)
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                Group {
                    if draft != nil {
                        editor
                    } else if let notes = model.book.differingNotes(for: effort.id, in: plannedId) {
                        VStack(spacing: Space.m) { ForEach(notes, id: \.notes, content: choice) }
                    } else {
                        Text(effort.notes ?? "")
                            .foregroundStyle(Style.text)
                            .textSelection(.enabled)
                            .identifier(.noteBody)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.s)
            }
            .navigationTitle(name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { actions }
        }
        .byobotStyle()
        .presentationDetents(draft == nil ? [.medium, .large] : [.large])
        .presentationDragIndicator(.visible)
        .presentationBackground(Style.surface)
    }

    private var editor: some View {
        TextField("Note", text: Binding(get: { draft ?? "" }, set: { draft = Self.fitting($0) }), axis: .vertical)
            .foregroundStyle(Style.text)
            .focused($writing)
            .onAppear { writing = true }
            .identifier(.noteField)
    }

    @ToolbarContentBuilder
    private var actions: some ToolbarContent {
        if let draft {
            SheetButton("Cancel", .cancellationAction, id: .noteCancel) { dismiss() }
            SheetButton("Save", .confirmationAction, id: .noteSave) {
                let typed = draft.trimmingCharacters(in: .whitespacesAndNewlines)
                if typed == effort.notes ?? "" { dismiss() } else { save(typed) }
            }
        } else if model.book.differingNotes(for: effort.id, in: plannedId) == nil {
            SheetButton("Edit", .primaryAction, id: .noteEdit) { draft = effort.notes ?? "" }
        }
    }

    private func choice(_ note: NoteChoice) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("\(ConflictView.author(note.by)) · \(Format.ago(note.at))").label().foregroundStyle(Style.tertiary)
            Text(note.notes).foregroundStyle(Style.text)
            Button("Keep this one") { save(note.notes) }
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Style.accent)
                .frame(minHeight: 44)
                .identifier(.noteKeep)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Space.l)
        .padding(.top, 14)
        .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
    }

    private func save(_ notes: String) {
        model.note(notes, on: effort.id, in: plannedId)
        dismiss()
    }

    private static func fitting(_ text: String) -> String {
        text.unicodeScalars.count > longest ? String(String.UnicodeScalarView(text.unicodeScalars.prefix(longest))) : text
    }
}
