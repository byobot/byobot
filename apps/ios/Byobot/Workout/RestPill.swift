// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// REST over the time left, on a bar that empties from the right as the rest runs down.
struct RestPill: View {
    let rest: Countdown
    /// As tall as the space it's given.
    var fills = false

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.25)) { context in
            let now = context.date
            let left = rest.seconds > 0 ? rest.remaining(at: now) / rest.seconds : 0
            VStack(spacing: 6) {
                Text("Rest").label().foregroundStyle(Style.tertiary)
                Text(Format.clock(rest.remaining(at: now)))
                    .font(.system(size: 36, weight: .bold).monospacedDigit())
                    .foregroundStyle(Style.text)
            }
            .padding(.top, 2)
            .frame(maxWidth: .infinity, minHeight: 84, maxHeight: fills ? .infinity : 84)
            .draining(left)
            .accessibilityElement(children: .combine)
            .accessibilityLabel("Rest, \(Format.clock(rest.remaining(at: now))) left")
            .identifier(.workoutRest)
        }
    }
}

extension View {
    /// On a pill whose `color` empties from the right as `left` goes from 1 to 0, in an outline that stays.
    func draining(_ left: Double, _ color: Color = Style.drain, radius: CGFloat = Radius.card) -> some View {
        background(alignment: .leading) {
            GeometryReader { box in
                Rectangle().fill(color).frame(width: box.size.width * left)
                    .animation(.linear(duration: 0.25), value: left)
            }
        }
        .background(Style.surface)
        .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
        .outlined(radius)
    }
}

/// +30s and Skip rest, side by side above the next label while a rest runs.
struct RestBar: View {
    let onAdd: () -> Void
    let onSkip: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Button(action: onAdd) { Text("+30s") }
                .buttonStyle(BarButtonStyle(prominent: false))
                .accessibilityLabel("30 more seconds")
                .identifier(.workoutRestAdd)
            Button(action: onSkip) {
                Label("Skip rest", systemImage: "forward.end.fill")
            }
            .buttonStyle(BarButtonStyle(prominent: true))
            .identifier(.workoutRestSkip)
        }
    }
}
