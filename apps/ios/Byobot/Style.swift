// The app's look, Ink: cool neutrals on the turtle's ink, pink as the one accent, the system font with even-width
// digits, rounded cards. Every color has a light and a dark value, and each text pair clears WCAG AA.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI
import UIKit

extension View {
    /// Applied at the root and on each sheet.
    func byobotStyle() -> some View {
        tint(Style.accent)
            .buttonBorderShape(.roundedRectangle(radius: Radius.control))
    }
}

enum Style {
    /// The page behind everything: ink in dark mode, a cool off-white in light.
    static let background = Color(uiColor: Bars.background)
    /// Cards and grouped rows.
    static let surface = adaptive(0xFFFFFF, 0x212329)
    /// Inside a card: the selected day, a track behind a bar.
    static let raised = adaptive(0xE6E7ED, 0x2A2D35)
    /// What's left of a timer, on a card: the rest pill's bar and a timed drill's.
    static let drain = adaptive(0xEEF0F4, 0x33363F)
    /// The bar that offers Undo, white text on it in both modes.
    static let toast = adaptive(0x2A2D35, 0x3A3D46)
    /// Hairlines, between rows and around a picture as dark as the page.
    static let line = Color(uiColor: Bars.line)

    static let text = Color(uiColor: Bars.text)
    static let secondary = adaptive(0x565A66, 0xAAAEB9)
    static let tertiary = Color(uiColor: Bars.tertiary)

    /// Pink as text and icons.
    static let accent = Color(uiColor: Bars.accent)
    /// Pink fill behind a white label. The darker pink in both modes, so the label clears AA.
    static let accentFill = Color("AccentFill")
    /// A light wash of pink, behind a superset's numbers.
    static let tint = adaptive(0xC4126A, 0xF25FA4, lightAlpha: 0.12, darkAlpha: 0.18)

    /// Success, warning and error as text.
    static let success = adaptive(0x23863C, 0x2CAA4C)
    static let warning = adaptive(0xAB6400, 0xD87F00)
    static let danger = adaptive(0xD20B00, 0xFF5D53)
    /// Destructive fills, white label. The darker red in both modes.
    static let dangerFill = adaptive(0xEA0C00, 0xEA0C00)

    /// A chart's marks before the latest.
    static let past = adaptive(0xB4B8C4, 0x5A5E6B)
    /// The target behind a chart's marks.
    static let band = adaptive(0x23863C, 0x2CAA4C, lightAlpha: 0.13, darkAlpha: 0.16)

    /// The body map's figure where no muscle is drawn.
    static let bodyNeutral = adaptive(0xEEF0F4, 0x2D2F36)
    /// The body map's steps of sets per week, from none to ten or more.
    static let heat = [adaptive(0xD5D8DF, 0x41434C), adaptive(0xF4C2D9, 0x7A2A52), adaptive(0xEE8DB9, 0xA82766),
                       adaptive(0xF0509A, 0xD92A7B), adaptive(0xE0006F, 0xFF2E88)]

    /// Navigation and tab bars are UIKit's, so they take their colors here.
    static func setUpBars() {
        let bar = UITabBarAppearance()
        bar.configureWithOpaqueBackground()
        bar.backgroundColor = Bars.background
        bar.shadowColor = Bars.line
        let off = Bars.tertiary, on = Bars.accent
        for item in [bar.stackedLayoutAppearance, bar.inlineLayoutAppearance, bar.compactInlineLayoutAppearance] {
            item.normal.iconColor = off
            item.normal.titleTextAttributes = [.foregroundColor: off]
            item.selected.iconColor = on
            item.selected.titleTextAttributes = [.foregroundColor: on]
        }
        UITabBar.appearance().standardAppearance = bar
        UITabBar.appearance().scrollEdgeAppearance = bar

        let nav = UINavigationBarAppearance()
        nav.configureWithTransparentBackground()
        let title = Bars.text
        nav.titleTextAttributes = [.foregroundColor: title]
        nav.largeTitleTextAttributes = [.foregroundColor: title]
        UINavigationBar.appearance().standardAppearance = nav
        UINavigationBar.appearance().scrollEdgeAppearance = nav
    }

    private static func adaptive(_ light: UInt32, _ dark: UInt32, lightAlpha: CGFloat = 1, darkAlpha: CGFloat = 1) -> Color {
        Color(uiColor: ui(light, dark, lightAlpha: lightAlpha, darkAlpha: darkAlpha))
    }

    /// One sRGB color for light mode and one for dark.
    fileprivate static func ui(_ light: UInt32, _ dark: UInt32, lightAlpha: CGFloat = 1, darkAlpha: CGFloat = 1) -> UIColor {
        UIColor { traits in
            let isDark = traits.userInterfaceStyle == .dark
            let hex = isDark ? dark : light
            return UIColor(red: CGFloat((hex >> 16) & 0xFF) / 255,
                           green: CGFloat((hex >> 8) & 0xFF) / 255,
                           blue: CGFloat(hex & 0xFF) / 255,
                           alpha: isDark ? darkAlpha : lightAlpha)
        }
    }
}

/// The colors UIKit's bars need too, as UIKit colors.
private enum Bars {
    static let background = Style.ui(0xF2F3F7, 0x18191E)
    static let line = Style.ui(0xE3E5EA, 0x2E3038)
    static let text = Style.ui(0x18191E, 0xF2F3F6)
    static let tertiary = Style.ui(0x676B77, 0x868A96)
    static let accent = Style.ui(0xC4126A, 0xF25FA4)
}

/// Spacing, on a 4-point grid.
enum Space {
    static let xs: CGFloat = 4
    static let s: CGFloat = 8
    static let m: CGFloat = 12
    static let l: CGFloat = 16
    /// The page's side margin.
    static let page: CGFloat = 20
    static let xl: CGFloat = 24
    /// Above the tab bar, as far as iOS keeps the bar from the bottom of the screen.
    static let tabBar: CGFloat = 21
}

/// Corner radii, from a control to a card.
enum Radius {
    static let control: CGFloat = 13
    static let tile: CGFloat = 16
    static let button: CGFloat = 18
    static let card: CGFloat = 22
}

/// How things move: quick for a press, smooth for a change of state. Both follow Reduce Motion.
enum Motion {
    static let press = Animation.snappy(duration: 0.18)
    static let change = Animation.smooth(duration: 0.3)
}

extension Font {
    /// A screen's title: Today, This Week, Progress.
    static let screenTitle = Font.largeTitle.bold()
    /// A card's title: the session's name.
    static let cardTitle = Font.title2.bold()
    /// A big number in a tile.
    static let stat = Font.title2.weight(.bold).monospacedDigit()
}

extension Text {
    /// The small capitals above a card or a section.
    func label() -> some View {
        font(.caption.weight(.semibold)).textCase(.uppercase).tracking(0.7)
    }
}
