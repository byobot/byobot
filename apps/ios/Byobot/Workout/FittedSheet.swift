// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

extension View {
    /// A sheet as tall as its content, whatever the system adds under a height detent.
    func fittedSheet() -> some View { modifier(FittedSheet()) }
}

private struct FittedSheet: ViewModifier {
    @State private var height: CGFloat = 240
    @State private var laidOut: CGFloat = 0
    @State private var added: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .fixedSize(horizontal: false, vertical: true)
            .background {
                GeometryReader { Color.clear.preference(key: ContentHeight.self, value: $0.size.height) }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .background {
                GeometryReader { Color.clear.preference(key: LaidOutHeight.self, value: $0.size.height) }
            }
            .onPreferenceChange(ContentHeight.self) { if $0 > 0 { height = $0 } }
            .onPreferenceChange(LaidOutHeight.self) { if $0 > 0 { laidOut = $0 } }
            .onChange(of: height) { captureAdded() }
            .onChange(of: laidOut) { captureAdded() }
            .ignoresSafeArea(edges: .bottom)
            .presentationDetents([.height(max(height - added, 1))])
    }

    private func captureAdded() {
        if added == 0, laidOut > height + 1 { added = laidOut - height }
    }
}

private struct ContentHeight: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}

private struct LaidOutHeight: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}
