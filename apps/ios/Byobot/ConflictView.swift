// A record two writers changed at once: each version side by side, and keeping one.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct ConflictView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let conflict: Conflict

    var body: some View {
        SettingsPage(title: Self.title(conflict)) {
            ForEach(Array(conflict.versions.enumerated()), id: \.offset) { _, version in
                Section {
                    if case .object(let fields)? = version.payload {
                        ForEach(conflict.fields, id: \.self) { name in
                            LabeledContent(Format.words(name),
                                           value: Self.text(fields[name]))
                                .identifier(AccessibilityId.child(.conflictField, name))
                        }
                    } else {
                        Text("Removed it").foregroundStyle(.secondary).identifier(.conflictRemoved)
                    }
                    Button("Keep this one") {
                        model.resolve(conflict, keeping: version)
                        dismiss()
                    }
                    .identifier(.conflictKeep)
                } header: {
                    Text("\(Self.author(version.actor)), \(Format.ago(version.ts))")
                }
            }
        }
    }

    static func title(_ conflict: Conflict) -> String {
        conflict.name ?? Format.words(conflict.kind)
    }

    static func author(_ actor: Actor) -> String {
        switch actor.kind {
        case .human: return "You"
        default: return actor.id
        }
    }

    /// A field's value as it reads in a line: text as is, anything else as compact JSON.
    static func text(_ value: JSONValue?) -> String {
        switch value {
        case nil, .null?: return "None"
        case .string(let s)?: return s
        case .number(let n)?: return formatNumber(n)
        case .bool(let b)?: return b ? "Yes" : "No"
        case .array(let items)?: return items.map(text).joined(separator: ", ")
        case let other?:
            let data = (try? JSONEncoder().encode(other)) ?? Data()
            return String(decoding: data, as: UTF8.self)
        }
    }
}
