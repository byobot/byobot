// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

extension View {
    /// Shows what was just taken out over the bottom of a page.
    func undoToast() -> some View {
        overlay(alignment: .bottom) { UndoToast().padding(.bottom, Space.m) }
    }
}

/// The bar that says what was just taken out, with Undo, for a few seconds.
struct UndoToast: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        if let item = model.undoable {
            HStack {
                Text(item.message).font(.subheadline.weight(.medium)).foregroundStyle(.white).lineLimit(1)
                Spacer()
                Button("Undo") { model.undoLast() }
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(.white)
                    .identifier(.workoutUndo)
            }
            .padding(.horizontal, Space.l)
            .frame(height: 48)
            .background(Style.toast, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
            .padding(.horizontal, Space.page)
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .task(id: item.id) {
                try? await Task.sleep(for: .seconds(5))
                if model.undoable?.id == item.id { withAnimation(Motion.change) { model.undoable = nil } }
            }
        }
    }
}
