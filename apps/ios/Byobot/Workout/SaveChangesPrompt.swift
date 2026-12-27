// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

extension View {
    /// Asks whether the plan should take this workout's `changes` too.
    func saveChangesPrompt(isPresented: Binding<Bool>, name: String, changes: [PlanChange], justToday: @escaping () -> Void,
                          change: @escaping () -> Void) -> some View {
        sheet(isPresented: isPresented) {
            SaveChangesSheet(name: name, changes: changes, justToday: justToday, change: change)
                .presentationDragIndicator(.visible)
                .presentationBackground(Style.surface)
                .byobotStyle()
        }
    }
}

/// What you did differently, for the plan's coming weeks or only today.
private struct SaveChangesSheet: View {
    let name: String
    let changes: [PlanChange]
    let justToday: () -> Void
    let change: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text("Change \(name) in your plan too?")
                .font(.title3.bold())
                .foregroundStyle(Style.text)
                .fixedSize(horizontal: false, vertical: true)
                .identifier(.saveChangesQuestion)
            VStack(spacing: 0) {
                ForEach(changes) { item in
                    HStack(alignment: .firstTextBaseline, spacing: Space.m) {
                        Text(item.name).foregroundStyle(Style.text)
                        Spacer(minLength: 0)
                        Text(item.detail).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary)
                            .multilineTextAlignment(.trailing)
                    }
                    .padding(.vertical, Space.m)
                    .accessibilityElement(children: .combine)
                    .identifier(AccessibilityId.child(.saveChangesItem, item.name))
                    RowDivider()
                }
            }
            ActionBar(secondary: .init(title: "Just today", id: .saveChangesOnce) {
                dismiss()
                justToday()
            }, primary: .init(title: "Change plan", id: .saveChangesSave) {
                dismiss()
                change()
            })
        }
        .padding(.horizontal, Space.page)
        .padding(.vertical, Space.xl)
        .frame(maxWidth: .infinity, alignment: .leading)
        .fittedSheet()
        .accessibilityElement(children: .contain)
        .identifier(.saveChangesSheet)
    }
}
