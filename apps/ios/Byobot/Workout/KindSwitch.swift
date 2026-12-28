// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// What a part of the cardio is: its warmup, steady, intervals or its cooldown.
struct KindSwitch: View {
    let kind: CardioPart.Kind
    var allowed: (CardioPart.Kind) -> Bool = { _ in true }
    let pick: (CardioPart.Kind) -> Void

    var body: some View {
        SegmentRow(options: CardioPart.Kind.allCases.map { ($0, $0.title) }, selection: kind, allowed: allowed, pick: pick)
            .accessibilityElement(children: .contain)
            .identifier(.cardioKind)
    }
}
