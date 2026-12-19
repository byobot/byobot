// Four tabs: today's session first, then the week, history and settings, once this phone holds your logbook.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct RootView: View {
    @EnvironmentObject var model: AppModel
    @AppStorage(Appearance.key) private var appearance = Appearance.system

    var body: some View {
        Group {
            if !model.ready {
                LoadingView()
            } else if !model.demo && !model.hasLogbook {
                WelcomeView()
            } else {
                TabView {
                    TodayView()
                        .tabItem { AppTab.today.label }
                    NavigationStack { PlanView() }
                        .tabItem { AppTab.week.label }
                    NavigationStack { HistoryView() }
                        .tabItem { AppTab.history.label }
                    NavigationStack { SettingsView() }
                        .tabItem { AppTab.settings.label }
                }
            }
        }
        .alert("byobot", isPresented: Binding(get: { model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK", role: .cancel) {}.identifier(.alertOk)
        } message: {
            Text(model.message ?? "").identifier(.alertMessage)
        }
        .preferredColorScheme(appearance.scheme)
    }
}

private enum AppTab: String {
    case today, week, history, settings

    var label: some View { Label(rawValue, systemImage: symbol) }

    private var symbol: String {
        switch self {
        case .today: "figure.strengthtraining.traditional"
        case .week: "calendar"
        case .history: "clock.arrow.circlepath"
        case .settings: "gearshape"
        }
    }
}
