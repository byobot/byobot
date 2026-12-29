// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

extension View {
    /// A sheet as tall as its content on a card's color, with the same space above it as below.
    func fittedSheet() -> some View { modifier(FittedSheet()) }
}

private struct FittedSheet: ViewModifier {
    @State private var height: CGFloat = 240

    /// The system adds its own space under a height detent, so the content sits in the middle of what it's given.
    func body(content: Content) -> some View {
        content
            .padding(.vertical, Space.m)
            .fixedSize(horizontal: false, vertical: true)
            .background {
                GeometryReader { Color.clear.preference(key: ContentHeight.self, value: $0.size.height) }
            }
            .frame(maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
            .onPreferenceChange(ContentHeight.self) { if $0 > 0 { height = $0 } }
            .ignoresSafeArea(.container, edges: .bottom)
            .presentationDetents([.height(height)])
            .presentationDragIndicator(.visible)
            .presentationBackground(Style.surface)
    }
}

private struct ContentHeight: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}
