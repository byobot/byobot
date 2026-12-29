// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A number or a time typed on big keys. The first key replaces what was there. A time fills in from the right, so 930
/// is 9:30.
struct NumberPad: View {
    private let title: String
    private let start: String
    private let unit: String?
    private let entry: TargetField.Entry
    /// What a length can be typed in, and what it's in now.
    private let lengths: [LengthUnit]
    private let startLength: LengthUnit?
    /// The number typed, in seconds for a time, and what a length was typed in.
    private let done: (Double, LengthUnit?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var length: LengthUnit?
    @State private var text = ""
    @State private var fresh = true

    init(title: String, start: String, unit: String? = nil, entry: TargetField.Entry = .decimal,
         done: @escaping (Double) -> Void) {
        self.title = title
        self.start = start
        self.unit = unit
        self.entry = entry
        self.done = { typed, _ in done(typed) }
        lengths = []
        startLength = nil
    }

    /// Types over a number of the plan.
    init(_ field: TargetField, done: @escaping (Double, LengthUnit?) -> Void) {
        title = field.label
        start = field.value
        unit = field.unit
        entry = field.entry
        self.done = done
        lengths = field.lengths
        startLength = field.lengths.isEmpty ? nil : field.length
        _length = State(initialValue: startLength)
    }

    private static let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "0", "⌫"]

    /// The length was changed to another unit, so what was there is no start.
    private var turned: LengthUnit? { length == startLength ? nil : length }
    private var isTime: Bool { turned?.isTime ?? (entry == .time) }
    private var decimals: Bool { turned.map { !$0.isTime } ?? (entry == .decimal) }
    private var shownTitle: String { turned.map { $0.isTime ? "Time" : "Distance" } ?? title }
    private var shownUnit: String? { turned.map(\.unit) ?? unit }

    /// What the keys typed, as it reads.
    private var typed: String {
        guard isTime else { return text.isEmpty ? "0" : text }
        return seconds.map(CardioFormat.clock) ?? "0:00"
    }

    /// 570 for `930`, and 45 for `45`.
    private var seconds: Double? {
        guard let digits = Int(text) else { return nil }
        return digits < 100 ? Double(digits) : Double(digits / 10_000 * 3600 + digits / 100 % 100 * 60 + digits % 100)
    }

    var body: some View {
        VStack(spacing: 14) {
            if !lengths.isEmpty, let length {
                SegmentRow(options: lengths.map { ($0, $0.label) }, selection: length) {
                    self.length = $0
                    text = ""
                    fresh = $0 == startLength
                }
                .padding(.top, Space.s)
                .identifier(.keypadLength)
            }
            HStack {
                Button("Cancel") { dismiss() }
                    .foregroundStyle(Style.secondary)
                    .identifier(.keypadCancel)
                Spacer()
                VStack(spacing: 4) {
                    Text(shownTitle).label().foregroundStyle(Style.tertiary)
                    HStack(alignment: .firstTextBaseline, spacing: 4) {
                        Text(fresh ? start : typed)
                            .font(.system(size: 30, weight: .bold).monospacedDigit())
                            .foregroundStyle(!fresh && text.isEmpty ? Style.tertiary : Style.text)
                            .padding(.horizontal, 4)
                            .background(fresh ? Style.accent.opacity(0.35) : .clear, in: RoundedRectangle(cornerRadius: 6))
                        if let shownUnit { Text(shownUnit).foregroundStyle(Style.secondary) }
                    }
                }
                Spacer()
                Button("Done") {
                    let value = isTime ? seconds : Double(text.hasSuffix(".") ? String(text.dropLast()) : text)
                    if !fresh, let value { done(value, length) }
                    dismiss()
                }
                .font(.body.weight(.semibold))
                .foregroundStyle(Style.accent)
                .identifier(.keypadDone)
            }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 3), spacing: 8) {
                ForEach(Self.keys, id: \.self) { key in
                    Button {
                        press(key)
                    } label: {
                        Group {
                            if key == "⌫" { Image(systemName: "delete.left") } else { Text(key) }
                        }
                        .font(.title2.weight(.medium))
                        .foregroundStyle(key == "." && !decimals ? Style.tertiary : Style.text)
                        .frame(maxWidth: .infinity, minHeight: 56)
                        .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .disabled(key == "." && !decimals)
                    .accessibilityLabel(key == "⌫" ? "Delete" : key)
                    .identifier(AccessibilityId.child(.keypadKey, key == "⌫" ? "delete" : key))
                }
            }
        }
        .padding(.horizontal, Space.l)
        .fittedSheet()
    }

    private func press(_ key: String) {
        var next = fresh ? "" : text
        fresh = false
        switch key {
        case "⌫": next = String(next.dropLast())
        case ".": if !next.contains(".") { next = (next.isEmpty ? "0" : next) + "." }
        default: if next.count < 6 { next = next == "0" ? key : next + key }
        }
        text = next
    }
}
