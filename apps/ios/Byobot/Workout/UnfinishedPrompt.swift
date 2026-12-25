// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

extension View {
    /// Asks before ending a workout that still has working sets or cardio to do.
    func unfinishedPrompt(isPresented: Binding<Bool>, workout: Workout?, keepGoing: @escaping () -> Void,
                          finishAnyway: @escaping () -> Void) -> some View {
        sheet(isPresented: isPresented) {
            UnfinishedSheet(message: workout.map(UnfinishedCopy.line) ?? "", keepGoing: keepGoing,
                            finishAnyway: finishAnyway)
                .presentationBackground(Style.surface)
                .byobotStyle()
        }
    }
}

enum UnfinishedCopy {
    static func line(_ workout: Workout) -> String {
        var bits: [String] = []
        let sets = workout.remainingWorkingSets
        if sets == 1 { bits.append("1 set is still unfinished") }
        else if sets > 1 { bits.append("\(sets) sets are still unfinished") }
        let cardio = workout.unfinishedCardio
        if cardio.count == 1 { bits.append("\(cardio[0].name) is still unfinished") }
        else if cardio.count > 1 { bits.append("\(cardio.count) cardio blocks are still unfinished") }
        return bits.joined(separator: ". ") + (bits.isEmpty ? "" : ".")
    }
}

private struct UnfinishedSheet: View {
    let message: String
    let keepGoing: () -> Void
    let finishAnyway: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var height: CGFloat = 200

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text("Finish this workout?")
                .font(.title3.bold())
                .foregroundStyle(Style.text)
                .fixedSize(horizontal: false, vertical: true)
                .identifier(.finishQuestion)
            Text(message)
                .font(.body)
                .foregroundStyle(Style.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .identifier(.finishUnfinished)
            ActionBar(secondary: .init(title: "Keep going", id: .finishKeepGoing) {
                keepGoing()
                dismiss()
            }, primary: .init(title: "Finish anyway", id: .finishAnyway) {
                finishAnyway()
                dismiss()
            })
        }
        .padding(.horizontal, Space.page)
        .padding(.vertical, Space.xl)
        .frame(maxWidth: .infinity, alignment: .leading)
        .fixedSize(horizontal: false, vertical: true)
        .background {
            GeometryReader { proxy in
                Color.clear.preference(key: SheetHeight.self, value: proxy.size.height)
            }
        }
        .onPreferenceChange(SheetHeight.self) { next in
            if next > 0 { height = next }
        }
        .ignoresSafeArea(.container, edges: .bottom)
        .presentationDetents([.height(height)])
    }
}

private struct SheetHeight: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}
