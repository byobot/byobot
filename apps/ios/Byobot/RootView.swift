// Four tabs: today's session first, then the week, history and settings, once this phone holds your logbook.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI
import UIKit

struct RootView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Group {
            if !model.ready {
                LoadingView()
            } else if !model.demo && !model.hasLogbook {
                WelcomeView()
            } else {
                TabView {
                    tab("today", "figure.strengthtraining.traditional", .tabToday) { TodayView() }
                    tab("week", "calendar", .tabWeek) { NavigationStack { PlanView() } }
                    tab("history", "clock.arrow.circlepath", .tabHistory) { NavigationStack { HistoryView() } }
                    tab("settings", "gearshape", .tabSettings) { NavigationStack { SettingsView() } }
                }
                .background(TabBarNames())
            }
        }
        .alert("byobot", isPresented: Binding(get: { model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK", role: .cancel) {}.identifier(.alertOk)
        } message: {
            Text(model.message ?? "").identifier(.alertMessage)
        }
    }

    /// The symbol is left out of accessibility, or the tab button takes the symbol's name instead of `id`.
    private func tab<V: View>(_ title: String, _ symbol: String, _ id: AccessibilityId,
                              @ViewBuilder _ content: () -> V) -> some View {
        content().tabItem {
            Label {
                Text(title)
            } icon: {
                Image(systemName: symbol).accessibilityHidden(true)
            }
            .identifier(id)
        }
    }
}

/// Names the four tab items, in order, on the bar itself. The button otherwise keeps the symbol's name.
private struct TabBarNames: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> Marker { Marker() }
    func updateUIViewController(_ marker: Marker, context: Context) { marker.apply() }

    final class Marker: UIViewController {
        private static let ids = [
            AccessibilityId.tabToday.rawValue, AccessibilityId.tabWeek.rawValue,
            AccessibilityId.tabHistory.rawValue, AccessibilityId.tabSettings.rawValue,
        ]

        override func viewDidLayoutSubviews() {
            super.viewDidLayoutSubviews()
            apply()
        }

        func apply() {
            guard let bar = Self.bar(in: Self.keyWindow()?.rootViewController?.view) else { return }
            for (item, id) in zip(bar.items ?? [], Self.ids) {
                item.accessibilityIdentifier = id
            }
        }

        private static func keyWindow() -> UIWindow? {
            UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
                .flatMap(\.windows).first { $0.isKeyWindow }
        }

        private static func bar(in view: UIView?) -> UITabBar? {
            if let bar = view as? UITabBar { return bar }
            for subview in view?.subviews ?? [] {
                if let bar = bar(in: subview) { return bar }
            }
            return nil
        }
    }
}
