// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Correcting a logged set: any registry metric or a custom `x.` one can be added.
struct EditSetView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let effort: PerformedEffort
    @State private var activityText: String
    @State private var fields: [MetricField]
    @State private var side: Side?
    @State private var notes: String
    @State private var customName = ""
    @State private var error: String?
    @State private var performedAt: Date

    init(effort: PerformedEffort) {
        self.effort = effort
        _activityText = State(initialValue: effort.activityId)
        _fields = State(initialValue: EffortForm.fields(filledFrom: effort.metrics))
        _side = State(initialValue: effort.side)
        _notes = State(initialValue: effort.notes ?? "")
        _performedAt = State(initialValue: Timestamp.date(effort.performedAt) ?? Date())
    }

    var body: some View {
        Form {
            Section {
                TextField("Activity, e.g. pull_up", text: $activityText)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .identifier(.logActivityField)
            }
            Section("What you did") {
                ForEach($fields) { $field in
                    FieldRow(field: $field)
                }
                .onDelete { fields.remove(atOffsets: $0) }
                Menu("Add a measure") {
                    ForEach(MetricRegistry.all.filter { spec in !fields.contains { $0.name == spec.name } }, id: \.name) { spec in
                        Button(MetricSpec.label(for: spec.name)) {
                            fields.append(EffortForm.field(name: spec.name))
                        }
                    }
                }
                .identifier(.logAddMeasure)
                HStack {
                    TextField("Your own, e.g. x.grade", text: $customName)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .identifier(.logCustom)
                    Button("Add") {
                        fields.append(EffortForm.field(name: customName))
                        customName = ""
                    }
                    .disabled(!MetricRegistry.isCustom(customName) || fields.contains { $0.name == customName })
                    .identifier(.logCustomAdd)
                }
            }
            Section {
                Picker("Side", selection: $side) {
                    Text("Not one side").tag(Side?.none)
                    ForEach(Side.allCases, id: \.self) { Text($0.rawValue.capitalized).tag(Side?.some($0)) }
                }
                .identifier(.logSide)
                TextField("Notes", text: $notes, axis: .vertical).identifier(.logNotes)
                DatePicker("When", selection: $performedAt).identifier(.logWhen)
            }
            if let error {
                Section { Text(error).foregroundStyle(Style.danger).identifier(.logError) }
            }
        }
        .navigationTitle("Edit")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            SheetButton("Cancel", .cancellationAction, id: .logCancel) { dismiss() }
            SheetButton("Save", .confirmationAction, id: .logSave) { save() }
        }
    }

    private func save() {
        let activityId = ActivityId.make(activityText, known: model.book.activities)
        guard !activityId.isEmpty else {
            error = "Name the activity."
            return
        }
        do {
            let metrics = try EffortForm.metrics(from: fields)
            let moved = Timestamp.date(effort.performedAt).map { abs($0.timeIntervalSince(performedAt)) >= 1 } ?? true
            model.edit(effort, metrics: metrics, side: side, notes: notes.trimmingCharacters(in: .whitespacesAndNewlines),
                       activityId: activityId, performedAt: moved ? Timestamp.string(performedAt) : nil)
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}

private struct FieldRow: View {
    @Binding var field: MetricField

    var body: some View {
        HStack {
            Text(field.label)
            Spacer()
            TextField("", text: $field.text)
                .multilineTextAlignment(.trailing)
                .keyboardType(field.spec?.kind == .text || field.spec == nil ? .default : .decimalPad)
                .frame(maxWidth: 120)
                .identifier(AccessibilityId.child(.logField, field.name))
            if field.units.count > 1 {
                Picker("Unit", selection: $field.unit) {
                    ForEach(field.units, id: \.self) { Text(UnitLabel.text($0)).tag(String?.some($0)) }
                }
                .labelsHidden()
                .fixedSize()
            } else if let unit = field.unit {
                Text(UnitLabel.text(unit)).foregroundStyle(.secondary)
            }
        }
    }
}
