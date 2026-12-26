// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

extension View {
    /// Asks whether to save this workout's changes to `planName` for future workouts.
    func saveChangesPrompt(isPresented: Binding<Bool>, planName: String, justThisTime: @escaping () -> Void,
                           save: @escaping () -> Void) -> some View {
        sheet(isPresented: isPresented) {
            SaveChangesSheet(planName: planName, justThisTime: justThisTime, save: save)
                .presentationBackground(Style.surface)
                .byobotStyle()
        }
    }
}

/// Keep a changed workout for the plan's coming sessions, or only for today.
private struct SaveChangesSheet: View {
    let planName: String
    let justThisTime: () -> Void
    let save: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text("Save these changes to \(planName) for future workouts?")
                .font(.title3.bold())
                .foregroundStyle(Style.text)
                .fixedSize(horizontal: false, vertical: true)
                .identifier(.saveChangesQuestion)
            ActionBar(secondary: .init(title: "Just this time", id: .saveChangesOnce) {
                dismiss()
                justThisTime()
            }, primary: .init(title: "Save", id: .saveChangesSave) {
                dismiss()
                save()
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
