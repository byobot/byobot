// Today, This Week, Plan and Progress once this phone holds your logbook, with Settings behind each tab's gear.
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
                    WorkoutStack { TodayView() }
                        .tabItem { AppTab.today.label }
                    WorkoutStack { WeekView() }
                        .tabItem { AppTab.week.label }
                    PlanTab()
                        .tabItem { AppTab.plan.label }
                    NavigationStack { ProgressScreen() }
                        .tabItem { AppTab.progress.label }
                }
            }
        }
        .background(Style.background)
        .alert("byobot", isPresented: Binding(get: { model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK", role: .cancel) {}.identifier(.alertOk)
        } message: {
            Text(model.message ?? "")
        }
        .background(EraseAlert())
        .preferredColorScheme(appearance.scheme)
    }
}

/// Your server erased things this phone still holds: they go only once you say so.
private struct EraseAlert: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Color.clear.alert("Erase \(Format.entries(model.erasing ?? 0)) from this phone?", isPresented: $model.asksToErase) {
            Button("Erase", role: .destructive) { model.eraseHere() }.identifier(.eraseConfirm)
            Button("Not now", role: .cancel) {}.identifier(.eraseLater)
        } message: {
            Text("Your server erased \(model.erasing == 1 ? "it" : "them") for good. If that wasn't you, choose Not now, then Restart the server's copy on the Account page in Settings.")
        }
    }
}

private enum AppTab: String {
    case today, week, plan, progress

    var label: some View { Label(title, systemImage: symbol) }

    private var title: String {
        switch self {
        case .today: "Today"
        case .week: "This Week"
        case .plan: "Plan"
        case .progress: "Progress"
        }
    }

    private var symbol: String {
        switch self {
        case .today: "dumbbell"
        case .week: "calendar"
        case .plan: "list.bullet.rectangle"
        case .progress: "chart.line.uptrend.xyaxis"
        }
    }
}
