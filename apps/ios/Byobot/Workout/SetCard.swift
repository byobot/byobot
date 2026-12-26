// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

extension EffortScale {
    static let storageKey = "effort_scale"

    var title: String {
        switch self {
        case .feel: "Feel"
        case .rir: "RIR"
        case .rpe: "RPE"
        }
    }
}

/// The pinks an effort is drawn in: pale for an easy set, solid for failure.
enum EffortShade {
    static func fill(_ rir: Double) -> Color {
        rir >= 3 ? Style.tint : (rir >= 1 ? Style.accent.opacity(0.45) : Style.accentFill)
    }

    static func text(_ rir: Double) -> Color {
        rir >= 3 ? Style.accent : .white
    }
}

/// One set's numbers to type or nudge: weight and reps, or a hold's seconds.
struct SetCard: View {
    enum Trailing {
        case none
        case previous(String)
        case done(() -> Void)
        case info(() -> Void)
    }

    let label: String
    var side: Side?
    let trailing: Trailing
    let fields: [String]
    let values: Metrics
    /// The field the keypad is typing into.
    let typing: String?
    let onType: (String) -> Void
    let onNudge: (String, Int) -> Void
    var onHeader: (() -> Void)?

    var body: some View {
        VStack(spacing: 14) {
            header
            HStack(spacing: 8) {
                ForEach(Array(fields.enumerated()), id: \.element) { index, field in
                    if index > 0 { Text("×").font(.title2).foregroundStyle(Style.tertiary) }
                    box(field)
                }
            }
            .frame(maxWidth: .infinity)
            HStack(spacing: 8) {
                ForEach(Array(fields.enumerated()), id: \.element) { index, field in
                    if index > 0 { Spacer().frame(width: 8) }
                    stepper(field, -1)
                    stepper(field, 1)
                }
            }
        }
        .padding(18)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
    }

    private var header: some View {
        HStack {
            Text(label).label().foregroundStyle(Style.tertiary).identifier(.workoutSetLabel)
            if let side { Text("· \(side.rawValue) side").label().foregroundStyle(Style.accent) }
            Spacer(minLength: 8)
            switch trailing {
            case .none:
                EmptyView()
            case .previous(let text):
                Text(text).label().foregroundStyle(Style.tertiary).lineLimit(1).identifier(.workoutLastTime)
            case .done(let action):
                Button("Done", action: action)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Style.accent)
                    .buttonStyle(.borderless)
                    .identifier(.workoutDoneEditing)
            case .info(let action):
                Button(action: action) {
                    HStack(spacing: 6) {
                        Text("Effort").label()
                        Image(systemName: "info.circle").font(.caption.weight(.semibold))
                    }
                    .foregroundStyle(Style.secondary)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("About effort")
                .identifier(.workoutEffortInfo)
            }
        }
        .frame(height: 22)
        .contentShape(Rectangle())
        .onTapGesture { onHeader?() }
    }

    private func box(_ field: String) -> some View {
        let measure = values[field]
        let on = typing == field
        return Button {
            onType(field)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(Self.number(measure, field))
                    .font(.system(size: 44, weight: .bold).monospacedDigit())
                    .foregroundStyle(Style.text)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                if let unit = Self.unit(measure, field) {
                    Text(unit).font(.body).foregroundStyle(Style.secondary)
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: Radius.tile, style: .continuous)
                    .strokeBorder(on ? Style.accent : .clear, lineWidth: 2)
            }
        }
        .buttonStyle(.borderless)
        .accessibilityLabel("Type \(Self.name(field))")
        .accessibilityValue(Self.number(measure, field))
        .identifier(Self.id(field))
    }

    private func stepper(_ field: String, _ direction: Int) -> some View {
        let step = Nudge.step(field, unit: values[field]?.unit) ?? 1
        return Button {
            onNudge(field, direction)
        } label: {
            Text("\(direction < 0 ? "−" : "+") \(formatNumber(step))")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Style.text)
                .frame(maxWidth: .infinity, minHeight: 40)
                .background(Style.raised, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        }
        .buttonStyle(.borderless)
        .accessibilityLabel("\(direction < 0 ? "Less" : "More") \(Self.name(field))")
        .identifier(AccessibilityId.child(direction < 0 ? .nudgeMinus : .nudgePlus, field))
    }

    static func name(_ field: String) -> String {
        switch field {
        case "load": "weight"
        case "duration": "time"
        default: Format.words(field)
        }
    }

    static func id(_ field: String) -> AccessibilityId {
        switch field {
        case "load": .workoutWeight
        case "reps": .workoutReps
        default: .workoutTarget
        }
    }

    /// `60`, `BW` for no weight, or `–` when there's nothing yet.
    static func number(_ measure: Measure?, _ field: String) -> String {
        guard let n = measure?.value?.number ?? measure?.startingNumber else { return field == "load" ? "BW" : "–" }
        return formatNumber(n)
    }

    static func unit(_ measure: Measure?, _ field: String) -> String? {
        guard measure?.value != nil || measure?.startingNumber != nil else { return nil }
        if field == "reps" { return nil }
        return measure?.unit.map(UnitLabel.text)
    }
}

/// The choices of how a set felt, one press to log it.
struct EffortChips: View {
    let scale: EffortScale
    /// The effort already saved, for a set you're editing.
    var selected: Double?
    let pick: (Double) -> Void

    var body: some View {
        let choices = scale.choices
        let columns = scale == .feel ? 3 : choices.count
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: columns), spacing: 8) {
            ForEach(choices, id: \.title) { choice in
                let on = selected.map { scale.choice(for: $0) == choice } ?? false
                Button {
                    pick(choice.rir)
                } label: {
                    VStack(spacing: 2) {
                        Text(choice.title).font(.headline)
                        Text(choice.detail).font(.caption).opacity(0.85)
                    }
                    .foregroundStyle(EffortShade.text(choice.rir))
                    .frame(maxWidth: .infinity, minHeight: 56, maxHeight: 56)
                    .background(EffortShade.fill(choice.rir),
                                in: RoundedRectangle(cornerRadius: Radius.button, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: Radius.button, style: .continuous)
                            .strokeBorder(on ? Style.text : .clear, lineWidth: 2)
                    }
                }
                .buttonStyle(.borderless)
                .identifier(AccessibilityId.child(.workoutEffort, choice.title))
            }
        }
    }
}

/// What effort means, from the info button beside EFFORT.
struct EffortInfoSheet: View {
    private struct Feel {
        var title: String
        var text: String
        var rir: Double
        var detail: String
    }

    private static let feel = [
        Feel(title: "Easy", text: "Could do 3 or more", rir: 3, detail: "3+ RIR"),
        Feel(title: "Solid", text: "A rep or two left", rir: 1, detail: "1–2 RIR"),
        Feel(title: "Failure", text: "Couldn't do another", rir: 0, detail: "0 RIR"),
    ]
    private static let conversion = [("5+", "≤5"), ("4", "6"), ("3", "7"), ("2", "8"), ("1", "9"), ("0", "10")]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Effort").font(.cardTitle).foregroundStyle(Style.text)
                    Text("Reps in reserve (RIR) is how many more clean reps you could have done. It measures how close you came to failure.")
                        .foregroundStyle(Style.secondary)
                }
                VStack(spacing: 8) {
                    ForEach(Self.feel, id: \.title) { row in
                        HStack(spacing: 12) {
                            Text(row.title)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(EffortShade.text(row.rir))
                                .frame(minWidth: 72)
                                .padding(.vertical, 8)
                                .background(EffortShade.fill(row.rir), in: RoundedRectangle(cornerRadius: 12))
                            Text(row.text).foregroundStyle(Style.text)
                            Spacer()
                            Text(row.detail).font(.footnote).foregroundStyle(Style.tertiary)
                        }
                        .padding(10)
                        .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.tile))
                    }
                }
                HStack(alignment: .top, spacing: 10) {
                    Circle().fill(Style.accent).frame(width: 6, height: 6).padding(.top, 8)
                    Text("Sets taken close to failure build more muscle and strength.").foregroundStyle(Style.text)
                }
                Text("Some lifters use rate of perceived exertion (RPE) instead. RPE 10 means you took the set to failure.")
                    .foregroundStyle(Style.text)
                VStack(alignment: .leading, spacing: 8) {
                    Text("RIR to RPE conversion").label().foregroundStyle(Style.tertiary)
                    Grid(horizontalSpacing: 4, verticalSpacing: 6) {
                        GridRow {
                            Text("RIR").label().foregroundStyle(Style.tertiary).gridColumnAlignment(.leading)
                            ForEach(Self.conversion.map { $0.0 }, id: \.self) { Text($0).foregroundStyle(Style.text) }
                        }
                        GridRow {
                            Text("RPE").label().foregroundStyle(Style.tertiary)
                            ForEach(Self.conversion.map { $0.1 }, id: \.self) { Text($0).foregroundStyle(Style.secondary) }
                        }
                    }
                    .font(.subheadline.monospacedDigit())
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 10)
                    .padding(.horizontal, 14)
                    .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.tile))
                }
            }
            .padding(Space.page)
        }
        .background(Style.surface)
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
    }
}

/// How sets are rated when you log them, in Settings.
struct EffortScaleSection: View {
    @AppStorage(EffortScale.storageKey) private var scale = EffortScale.feel

    var body: some View {
        Section("Effort") {
            Picker("Effort", selection: $scale) {
                ForEach(EffortScale.allCases, id: \.self) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .listRowBackground(Color.clear)
            .listRowInsets(EdgeInsets())
            .identifier(.settingsEffortScale)
        }
    }
}
