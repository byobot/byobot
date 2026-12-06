// Four tabs: today's session first, then the week, history and settings, once this phone holds your logbook.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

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
            }
        }
        .alert("byobot", isPresented: Binding(get: { model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(model.message ?? "")
        }
    }
}
