// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

extension View {
    /// The big pink check, centered over this view, each time `trigger` changes.
    func finishCheck<T: Equatable>(on trigger: T) -> some View {
        overlay { FinishPop(trigger: trigger) }
    }
}

private struct FinishPop<T: Equatable>: View {
    let trigger: T
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private struct Pop {
        var scale = 0.3
        var opacity = 0.0
    }

    var body: some View {
        Circle()
            .fill(Style.accentFill)
            .frame(width: 96, height: 96)
            .overlay {
                Image(systemName: "checkmark").font(.system(size: 44, weight: .bold)).foregroundStyle(.white)
            }
            .keyframeAnimator(initialValue: Pop(), trigger: trigger) { [reduceMotion] content, pop in
                content.scaleEffect(reduceMotion ? 1 : pop.scale).opacity(pop.opacity)
            } keyframes: { _ in
                KeyframeTrack(\.scale) {
                    CubicKeyframe(1.12, duration: 0.28)
                    CubicKeyframe(1, duration: 0.28)
                    LinearKeyframe(1, duration: 0.24)
                }
                KeyframeTrack(\.opacity) {
                    LinearKeyframe(1, duration: 0.28)
                    LinearKeyframe(1, duration: 0.28)
                    LinearKeyframe(0, duration: 0.24)
                }
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// The small green check at the end of a finished row.
struct RowCheck: View {
    /// It ends a row that is on the page and not in a card.
    var atEdge = false

    var body: some View {
        Image(systemName: "checkmark")
            .font(.system(size: 15, weight: .bold))
            .foregroundStyle(Style.success)
            .frame(width: 24, alignment: atEdge ? .trailing : .center)
            .accessibilityLabel("Done")
    }
}
