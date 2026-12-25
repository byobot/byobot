// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// A big button for the bottom of a workout page: pink with a white label, or quiet on the raised gray.
struct BarButtonStyle: ButtonStyle {
    var prominent: Bool
    var height: CGFloat = 56
    var radius: CGFloat = Radius.button

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline)
            .foregroundStyle(prominent ? Color.white : Style.text)
            .buttonLabel()
            .frame(maxWidth: .infinity, minHeight: height)
            .background(prominent ? Style.accentFill : Style.raised,
                        in: RoundedRectangle(cornerRadius: radius, style: .continuous))
            .opacity(configuration.isPressed ? 0.88 : 1)
            .scaleEffect(configuration.isPressed ? 0.98 : 1)
            .animation(Motion.press, value: configuration.isPressed)
    }
}

extension View {
    /// A big button's label: one line, clear of the button's edges however long a name it holds.
    func buttonLabel() -> some View {
        lineLimit(1)
            .minimumScaleFactor(0.85)
            .padding(.horizontal, Space.l)
    }
}

/// One action, or two side by side: the quiet one first, so the pink one is always on the right.
struct ActionBar: View {
    struct Action {
        var title: String
        var icon: String?
        var id: AccessibilityId?
        var run: () -> Void
    }

    var secondary: Action?
    let primary: Action

    var body: some View {
        HStack(spacing: 10) {
            if let secondary { button(secondary, prominent: false) }
            button(primary, prominent: true)
        }
    }

    @ViewBuilder
    private func button(_ action: Action, prominent: Bool) -> some View {
        let button = Button(action: action.run) {
            if let icon = action.icon {
                Label(action.title, systemImage: icon)
            } else {
                Text(action.title)
            }
        }
        .buttonStyle(BarButtonStyle(prominent: prominent))
        if let id = action.id {
            button.identifier(id)
        } else {
            button
        }
    }
}
