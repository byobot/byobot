// The app's look, the CLI's: monospaced type, the turtle's pink as the one accent, square edges.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI
import UIKit

extension View {
    /// Applied at the root and on each sheet.
    func byobotStyle() -> some View {
        fontDesign(.monospaced)
            .buttonBorderShape(.roundedRectangle(radius: 0))
    }
}

enum Style {
    /// Navigation and tab bars are UIKit's, so they take the type here.
    static func setUpBars() {
        UINavigationBar.appearance().largeTitleTextAttributes = [.font: mono(.largeTitle, .bold)]
        UINavigationBar.appearance().titleTextAttributes = [.font: mono(.headline, .semibold)]
        UITabBarItem.appearance().setTitleTextAttributes([.font: mono(.caption2, .medium)], for: .normal)
    }

    /// SF Mono at a text style's size, scaled with Dynamic Type.
    private static func mono(_ style: UIFont.TextStyle, _ weight: UIFont.Weight) -> UIFont {
        let size = UIFont.preferredFont(forTextStyle: style,
                                        compatibleWith: UITraitCollection(preferredContentSizeCategory: .large)).pointSize
        return UIFontMetrics(forTextStyle: style).scaledFont(for: .monospacedSystemFont(ofSize: size, weight: weight))
    }
}
