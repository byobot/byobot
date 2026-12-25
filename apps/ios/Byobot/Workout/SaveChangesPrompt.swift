// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI
import UIKit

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
    @State private var height: CGFloat = 240
    @State private var bottomInset: CGFloat = 0

    private var inset: CGFloat { max(bottomInset, Self.windowBottomInset) }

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
        .padding(.top, Space.xl)
        .padding(.bottom, Space.xl)
        .frame(maxWidth: .infinity, alignment: .leading)
        .fixedSize(horizontal: false, vertical: true)
        .background {
            GeometryReader { box in
                Color.clear
                    .preference(key: SaveChangesHeight.self, value: box.size.height)
                    .preference(key: SaveChangesInset.self, value: box.safeAreaInsets.bottom)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background {
            GeometryReader { box in
                Color.clear.preference(key: SaveChangesInset.self, value: box.safeAreaInsets.bottom)
            }
        }
        .onPreferenceChange(SaveChangesHeight.self) { next in
            if next > 0 { height = next }
        }
        .onPreferenceChange(SaveChangesInset.self) { bottomInset = max(bottomInset, $0) }
        .ignoresSafeArea(edges: .bottom)
        .presentationDetents([.height(max(height - inset, 1))])
        .accessibilityElement(children: .contain)
        .identifier(.saveChangesSheet)
    }

    private static var windowBottomInset: CGFloat {
        UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .flatMap(\.windows)
            .first(where: \.isKeyWindow)?
            .safeAreaInsets.bottom ?? 0
    }
}

private struct SaveChangesHeight: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) {
        value = max(value, nextValue())
    }
}

private struct SaveChangesInset: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) {
        value = max(value, nextValue())
    }
}
