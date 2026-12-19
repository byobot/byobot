// Three tabs once this phone holds your logbook: today's training, this week from Monday, and your progress. Settings
// opens from the gear at the top right of each.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct RootView: View {
    @EnvironmentObject var model: AppModel
    @AppStorage(Appearance.key) private var appearance = Appearance.system
    @State private var settings = false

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
                    NavigationStack { WeekView() }
                        .tabItem { AppTab.week.label }
                    NavigationStack { ProgressScreen() }
                        .tabItem { AppTab.progress.label }
                }
                .environment(\.showSettings, { settings = true })
                .sheet(isPresented: $settings) {
                    NavigationStack { SettingsView() }
                        .byobotStyle()
                }
            }
        }
        .background(Style.background)
        .alert("byobot", isPresented: Binding(get: { model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK", role: .cancel) {}.identifier(.alertOk)
        } message: {
            Text(model.message ?? "").identifier(.alertMessage)
        }
        .preferredColorScheme(appearance.scheme)
    }
}

private enum AppTab: String {
    case today, week, progress

    var label: some View { Label(title, systemImage: symbol) }

    private var title: String {
        switch self {
        case .today: "Today"
        case .week: "This Week"
        case .progress: "Progress"
        }
    }

    private var symbol: String {
        switch self {
        case .today: "dumbbell"
        case .week: "calendar"
        case .progress: "chart.line.uptrend.xyaxis"
        }
    }
}
