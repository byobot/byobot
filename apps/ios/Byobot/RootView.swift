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
                        .background(TabBarIdentifier(id: AccessibilityId.tabToday.rawValue))
                        .identifier(.tabToday)
                    NavigationStack { PlanView() }
                        .tabItem { Label("week", systemImage: "calendar") }
                        .background(TabBarIdentifier(id: AccessibilityId.tabWeek.rawValue))
                        .identifier(.tabWeek)
                    NavigationStack { HistoryView() }
                        .tabItem { Label("history", systemImage: "clock.arrow.circlepath") }
                        .background(TabBarIdentifier(id: AccessibilityId.tabHistory.rawValue))
                        .identifier(.tabHistory)
                    NavigationStack { SettingsView() }
                        .tabItem { Label("settings", systemImage: "gearshape") }
                        .background(TabBarIdentifier(id: AccessibilityId.tabSettings.rawValue))
                        .identifier(.tabSettings)
                }
            }
        }
        .alert("byobot", isPresented: Binding(get: { model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK", role: .cancel) {}.identifier(.alertOk)
        } message: {
            Text(model.message ?? "").identifier(.alertMessage)
        }
    }
}

/// Sets the tab bar item's identifier, which is the name the tab button shows.
private struct TabBarIdentifier: UIViewControllerRepresentable {
    var id: String

    func makeUIViewController(context: Context) -> Marker { Marker() }

    func updateUIViewController(_ marker: Marker, context: Context) {
        marker.id = id
        marker.apply()
    }

    final class Marker: UIViewController {
        var id = ""

        override func didMove(toParent parent: UIViewController?) {
            super.didMove(toParent: parent)
            apply()
        }

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            apply()
        }

        /// The tab button shows the item of the controller whose parent is the tab bar.
        func apply() {
            var current: UIViewController? = self
            while let controller = current {
                if controller.parent is UITabBarController {
                    controller.tabBarItem.accessibilityIdentifier = id
                    return
                }
                current = controller.parent
            }
        }
    }
}
