// Today, This Week, Plan and Progress once this phone holds your logbook, with Settings behind each tab's gear.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct RootView: View {
    @Environment(AppModel.self) var model
    @AppStorage(Appearance.key) private var appearance = Appearance.system

    var body: some View {
        @Bindable var model = model
        Group {
            if !model.ready {
                LoadingView()
            } else if let joining = model.joining {
                JoinView(joining: joining)
            } else if !model.demo && !model.hasLogbook {
                if model.server == nil { FirstScreen() } else { WaitingForLogbook() }
            } else {
                TabView(selection: $model.tab) {
                    WorkoutStack { TodayView() }
                        .tabItem { AppTab.today.label }
                        .tag(AppTab.today)
                    WorkoutStack { WeekView() }
                        .tabItem { AppTab.week.label }
                        .tag(AppTab.week)
                    PlanTab()
                        .tabItem { AppTab.plan.label }
                        .tag(AppTab.plan)
                    NavigationStack { ProgressScreen() }
                        .tabItem { AppTab.progress.label }
                        .tag(AppTab.progress)
                }
                .fullScreenCover(item: $model.maker) { MakePlanView(maker: $0).byobotStyle() }
                .readsAssistant()
            }
        }
        .background(Style.background)
        .alert("byobot", isPresented: Binding(get: { model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK", role: .cancel) {}.identifier(.alertOk)
        } message: {
            Text(model.message ?? "")
        }
        .background(EraseAlert())
        .background(ServerAheadAlert())
        .background(InviteAlert())
        .background(WorkoutUnderWay())
        .onOpenURL { model.open($0) }
        .onContinueUserActivity(NSUserActivityTypeBrowsingWeb) { if let link = $0.webpageURL { model.open(link) } }
        .preferredColorScheme(appearance.scheme)
    }
}

/// Keeps a workout under way on time and in step with your server, whatever screen shows.
private struct WorkoutUnderWay: View {
    @Environment(AppModel.self) var model
    @Environment(\.scenePhase) private var phase

    var body: some View {
        let session = model.book.activeSession?.id
        Color.clear
            .task(id: session) { await model.keepTime() }
            .task(id: phase == .active && session != nil) {
                if phase == .active, session != nil { await model.followAgent() }
            }
    }
}

/// An invite opened while you're signed in: joining as someone new signs you out first.
private struct InviteAlert: View {
    @Environment(AppModel.self) var model
    @State private var unsent: UInt64 = 0

    var body: some View {
        Color.clear
            .task(id: model.openedSignedIn) { unsent = await model.unsent() }
            .alert("Join from this invite?", isPresented: Binding(get: { model.openedSignedIn != nil }, set: { if !$0 { model.openedSignedIn = nil } }),
                   presenting: model.openedSignedIn) { invite in
                Button("Sign out and join", role: .destructive) {
                    Task {
                        if model.demo { model.leaveDemo() }
                        await model.signOut()
                        model.opened = invite
                    }
                }
                .identifier(.invitedSignOut)
                Button("Cancel", role: .cancel) {}
            } message: { _ in
                Text("This signs \(model.username ?? "you") out of this phone. You need your sign-in key to come back."
                     + (unsent > 0 ? " \(unsent) changes haven’t reached your server and go with it." : ""))
            }
    }
}

/// Your server erased things this phone still holds: they go only once you say so.
private struct EraseAlert: View {
    @Environment(AppModel.self) var model

    var body: some View {
        @Bindable var model = model
        Color.clear.alert("Erase \(Format.entries(model.erasing ?? 0)) from this phone?", isPresented: $model.asksToErase) {
            Button("Erase", role: .destructive) { model.eraseHere() }.identifier(.eraseConfirm)
            Button("Restore from this phone") { model.restoreServer() }.identifier(.eraseRestore)
            Button("Not now", role: .cancel) {}.identifier(.eraseLater)
        } message: {
            Text("Your server erased \(them) for good. If that wasn't you, Restore from this phone puts \(them) back.")
        }
    }

    private var them: String { model.erasing == 1 ? "it" : "them" }
}

/// Restoring from this phone drops what your server has that this phone doesn't, once you say so.
private struct ServerAheadAlert: View {
    @Environment(AppModel.self) var model

    var body: some View {
        Color.clear.alert("Your server has changes this phone doesn't",
                          isPresented: Binding(get: { model.serverAhead != nil }, set: { if !$0 { model.serverAhead = nil } }),
                          presenting: model.serverAhead) { ahead in
            Button("Restore without them", role: .destructive) { model.restoreServer(leaving: ahead) }
                .identifier(.restoreLeaving)
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text(model.erasing == nil ? "Sync first to keep them." : "What was erased comes back. Anything else only your server has goes.")
        }
    }
}

enum AppTab: String {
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
