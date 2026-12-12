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
                    TodayView()
                        .tabItem { Label("today", systemImage: "figure.strengthtraining.traditional") }
                    NavigationStack { PlanView() }
                        .tabItem { Label("week", systemImage: "calendar") }
                    NavigationStack { HistoryView() }
                        .tabItem { Label("history", systemImage: "clock.arrow.circlepath") }
                    NavigationStack { SettingsView() }
                        .tabItem { Label("settings", systemImage: "gearshape") }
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
}

/// The tab button's identifier. SwiftUI names the button after its symbol, so the item is named here by its title.
private struct TabBarNames: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> Marker { Marker() }
    func updateUIViewController(_ marker: Marker, context: Context) { marker.apply() }

    final class Marker: UIViewController {
        private static let names = [
            "today": AccessibilityId.tabToday.rawValue, "week": AccessibilityId.tabWeek.rawValue,
            "history": AccessibilityId.tabHistory.rawValue, "settings": AccessibilityId.tabSettings.rawValue,
        ]

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            apply()
        }

        override func viewDidLayoutSubviews() {
            super.viewDidLayoutSubviews()
            apply()
        }

        func apply() {
            for item in tabBar()?.items ?? [] {
                if let title = item.title, let id = Self.names[title] { item.accessibilityIdentifier = id }
            }
        }

        private func tabBar() -> UITabBar? {
            var current: UIViewController? = self
            while let controller = current {
                if let tab = controller as? UITabBarController { return tab.tabBar }
                if let tab = controller.tabBarController { return tab.tabBar }
                current = controller.parent
            }
            let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            for root in scenes.flatMap(\.windows).compactMap(\.rootViewController) {
                if let tab = Self.find(root) { return tab.tabBar }
            }
            return nil
        }

        private static func find(_ controller: UIViewController) -> UITabBarController? {
            if let tab = controller as? UITabBarController { return tab }
            for child in controller.children {
                if let tab = find(child) { return tab }
            }
            return controller.presentedViewController.flatMap(find)
        }
    }
}
