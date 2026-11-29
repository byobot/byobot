// The app's look, the CLI's: monospaced type, square edges, pink as the accent.
// Success, warning and error keep their own colors. Each pair clears WCAG AA.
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
    /// Pink fill behind a white label. The darker pink in both modes, so the label clears AA.
    static let accentFill = Color("AccentFill")
    /// Success, warning and error as text. Light hex, then dark.
    static let success = adaptive(0x23863C, 0x2CAA4C)
    static let warning = adaptive(0xAB6400, 0xD87F00)
    static let danger = adaptive(0xEA0C00, 0xFF5D53)
    /// Destructive fills, white label. The darker red in both modes.
    static let dangerFill = adaptive(0xEA0C00, 0xEA0C00)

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

    /// One sRGB color for light mode and one for dark, each meeting AA on that mode's background.
    private static func adaptive(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(uiColor: UIColor { traits in
            let hex = traits.userInterfaceStyle == .dark ? dark : light
            return UIColor(red: CGFloat((hex >> 16) & 0xFF) / 255,
                            green: CGFloat((hex >> 8) & 0xFF) / 255,
                            blue: CGFloat(hex & 0xFF) / 255,
                            alpha: 1)
        })
    }
}
